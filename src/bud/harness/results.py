"""Saved tool results.

A result expires `retention` after its last read, or later when Bud chose to keep it longer.
Keeping never shortens that. Nothing expires while its session is running or awaiting
approval.
"""

from __future__ import annotations

import asyncio
import json
import sqlite3
import threading
import time
from collections.abc import Iterator
from contextlib import contextmanager, suppress
from dataclasses import replace
from datetime import UTC, datetime, timedelta
from hashlib import sha256
from pathlib import Path
from typing import Annotated, Any

from pydantic import Field
from pydantic_ai import RunContext
from pydantic_ai.messages import ModelMessage, ModelRequest, ToolReturnPart
from pydantic_ai.tools import ToolDefinition
from pydantic_ai_harness import ToolOutputLimits
from pydantic_ai_harness.tool_output_limits import Band, Spill, Truncate

from bud.harness.code import inside_code_mode

SPILL_CHARS = 10_000
PREVIEW_CHARS = 1_000


async def spill_old_results(
    store: SqliteResultStore,
    messages: list[ModelMessage],
    run_id: str,
    *,
    spill_chars: int = SPILL_CHARS,
) -> list[ModelMessage]:
    projected: list[ModelMessage] = []
    for message in messages:
        if not isinstance(message, ModelRequest) or message.run_id == run_id:
            projected.append(message)
            continue
        parts = list(message.parts)
        for i, part in enumerate(parts):
            if not isinstance(part, ToolReturnPart) or part.tool_name == "ask_user":
                continue
            text = part.model_response_str(wrap_if_error=False)
            if len(text) <= spill_chars:
                continue
            data = text.encode()
            # Keyed by the run that produced it, so later turns resend identical text and
            # the prompt cache survives. Stored once; later steps only check that it is there.
            handle = f"{message.run_id or run_id}/history-{sha256(data).hexdigest()}"
            if not await store.exists(handle):
                await store.write(handle, data)
            parts[i] = replace(
                part,
                content=(
                    f"Earlier {part.tool_name} result ({len(text):,} characters) saved as "
                    f"{handle}. Use read_tool_result_chars or load_tool_result to read it, "
                    "and keep_tool_result to keep it past its expiry."
                ),
            )
        projected.append(message if parts == message.parts else replace(message, parts=parts))
    return projected


class SqliteResultStore:
    def __init__(self, path: Path, *, retention: timedelta) -> None:
        if retention.total_seconds() <= 0:
            raise ValueError("Tool-result retention must be positive")
        self.path = path
        self.retention = retention
        self._local = threading.local()
        self._conns: list[sqlite3.Connection] = []
        self._conns_lock = threading.Lock()
        path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
        with self._connect() as db:
            db.execute(
                """CREATE TABLE IF NOT EXISTS tool_results (
                    handle TEXT PRIMARY KEY,
                    run_id TEXT NOT NULL,
                    session_id TEXT NOT NULL,
                    payload BLOB NOT NULL,
                    last_used REAL NOT NULL
                )"""
            )
            db.execute("CREATE INDEX IF NOT EXISTS result_last_used ON tool_results(last_used)")
            columns = {row[1] for row in db.execute("PRAGMA table_info(tool_results)")}
            if "keep_until" not in columns:
                # Unix time Bud chose to keep the result until; NULL means the default retention.
                db.execute("ALTER TABLE tool_results ADD COLUMN keep_until REAL")

    def _open_connection(self) -> sqlite3.Connection:
        db = sqlite3.connect(self.path, timeout=5, check_same_thread=False)
        db.execute("PRAGMA journal_mode=WAL")
        db.execute("PRAGMA synchronous=NORMAL")
        db.execute("PRAGMA busy_timeout=5000")
        db.execute("PRAGMA temp_store=MEMORY")
        with self._conns_lock:
            self._conns.append(db)
        return db

    def close(self) -> None:
        with self._conns_lock:
            conns, self._conns = self._conns, []
        self._local = threading.local()
        for db in conns:
            with suppress(sqlite3.Error):
                db.close()

    def __del__(self) -> None:
        self.close()

    @contextmanager
    def _connect(self) -> Iterator[sqlite3.Connection]:
        db: sqlite3.Connection | None = getattr(self._local, "db", None)
        if db is None:
            db = self._open_connection()
            self._local.db = db
        try:
            yield db
            if db.in_transaction:
                db.commit()
        except BaseException:
            if db.in_transaction:
                db.rollback()
            raise

    async def write(self, key: str, data: bytes) -> str:
        return await asyncio.to_thread(self._write, key, data)

    def _write(self, key: str, data: bytes) -> str:
        run_id, separator, _ = key.partition("/")
        if not separator:
            raise ValueError("Tool-result handles must identify their run")
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            owner = db.execute(
                "SELECT session_id FROM events WHERE event_key = ? AND type = 'run.queued'",
                (f"{run_id}:queued",),
            ).fetchone()
            if owner is None:
                raise ValueError("Cannot store a tool result without an accepted run")
            db.execute(
                """INSERT INTO tool_results (handle, run_id, session_id, payload, last_used)
                VALUES (?, ?, ?, ?, ?)
                ON CONFLICT(handle) DO UPDATE SET
                    payload = excluded.payload, last_used = excluded.last_used""",
                (key, run_id, owner[0], data, time.time()),
            )
        return key

    async def exists(self, handle: str) -> bool:
        return await asyncio.to_thread(self._exists, handle)

    def _exists(self, handle: str) -> bool:
        with self._connect() as db:
            return (
                db.execute("SELECT 1 FROM tool_results WHERE handle = ?", (handle,)).fetchone()
                is not None
            )

    async def read(self, handle: str) -> bytes:
        return await asyncio.to_thread(self._read, handle)

    def _read(self, handle: str, max_bytes: int | None = None) -> bytes:
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            row = db.execute(
                """SELECT CASE WHEN ? IS NULL OR length(payload) <= ? THEN payload END
                   FROM tool_results WHERE handle = ?""",
                (max_bytes, max_bytes, handle),
            ).fetchone()
            if row is None:
                raise FileNotFoundError("Tool result expired or is unavailable")
            if row[0] is None:
                raise ValueError("Stored result exceeds 8 MB. Read source data in smaller batches.")
            db.execute(
                "UPDATE tool_results SET last_used = ? WHERE handle = ?", (time.time(), handle)
            )
            return row[0]

    async def read_tool_result_chars(
        self,
        handle: str,
        offset: Annotated[int, Field(ge=0)] = 0,
        limit: Annotated[int, Field(ge=1, le=4_000)] = 4_000,
        from_end: bool = False,
    ) -> str:
        """Read a stored result by character offset, including oversized single-line JSON.

        Args:
            handle: Exact handle from a saved tool result.
            offset: Characters to skip from the start, or the end when from_end is true.
            limit: Characters to return, from 1 to 4,000.
            from_end: Read a slice near the end instead of the start.
        """
        try:
            text = (await self.read(handle)).decode("utf-8", errors="replace")
        except FileNotFoundError:
            return "Stored result expired or is unavailable. Repeat the original read-only lookup."
        if from_end:
            end = max(0, len(text) - offset)
            start = max(0, end - limit)
        else:
            start = min(offset, len(text))
            end = min(start + limit, len(text))
        return f"[Characters {start}:{end} of {len(text)}]\n{text[start:end]}"

    async def load_tool_result(self, handle: str) -> Any:
        """Load a full stored result for sandbox processing, decoding JSON when possible.

        Args:
            handle: Exact handle from a saved read or Code Mode result.
        """
        payload = await asyncio.to_thread(self._read, handle, 8_000_000)
        text = payload.decode("utf-8", errors="replace")
        try:
            return json.loads(text)
        except json.JSONDecodeError:
            return text

    async def keep_tool_result(
        self, handle: str, days: Annotated[int, Field(ge=1, le=3650)] | None = 1
    ) -> str:
        """Keep a saved result longer than its default expiry, so it can be read later.

        Use it for research or data the person may want again in a later conversation.
        Calling it again replaces the earlier choice.

        Args:
            handle: Exact handle from a saved tool result.
            days: Days to keep it from now, from 1 to 3,650. None keeps it until you call
                this again.
        """
        until = float("inf") if days is None else time.time() + timedelta(days=days).total_seconds()
        kept = await asyncio.to_thread(self._keep, handle, until)
        if not kept:
            return "Stored result expired or is unavailable. Repeat the original lookup."
        if days is None:
            return f"Kept {handle} until you choose another expiry."
        return f"Kept {handle} until {datetime.fromtimestamp(until, UTC):%Y-%m-%d}."

    def _keep(self, handle: str, until: float) -> bool:
        with self._connect() as db:
            changed = db.execute(
                "UPDATE tool_results SET keep_until = ? WHERE handle = ?", (until, handle)
            )
            return changed.rowcount == 1

    async def prune(self) -> int:
        return await asyncio.to_thread(self._prune)

    def _prune(self) -> int:
        # The same SQLite transaction excludes a newly accepted run from expiry.
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            deleted = db.execute(
                """WITH latest AS (
                    SELECT session_id, type,
                        ROW_NUMBER() OVER (PARTITION BY session_id ORDER BY seq DESC) AS rank
                    FROM events WHERE type IN (
                        'run.queued', 'run.started', 'run.waiting', 'run.completed', 'run.failed',
                        'run.stop_requested', 'run.cancelled'
                    )
                )
                DELETE FROM tool_results WHERE last_used < ?
                AND (keep_until IS NULL OR keep_until < ?) AND NOT EXISTS (
                    SELECT 1 FROM latest WHERE latest.session_id = tool_results.session_id
                    AND latest.rank = 1
                    AND latest.type IN (
                        'run.queued', 'run.started', 'run.waiting', 'run.stop_requested'
                    )
                ) RETURNING handle""",
                (time.time() - self.retention.total_seconds(), time.time()),
            ).fetchall()
        return len(deleted)


def build_output_limits(
    store: SqliteResultStore,
    *,
    spill_chars: int = SPILL_CHARS,
    preview_chars: int = PREVIEW_CHARS,
    truncate_max_chars: int = 4_000,
) -> ToolOutputLimits[None]:
    def model_visible_result(ctx: RunContext[None], tool: ToolDefinition) -> bool:
        # Inner data stays whole; only the sandbox's public answer enters model context.
        return tool.name == "run_code" or (tool.name != "ask_user" and not inside_code_mode.get())

    return ToolOutputLimits(
        store=store,
        tool_filter=model_visible_result,
        bands=[
            Band(
                over=spill_chars,
                action=Spill(
                    preview_chars=preview_chars,
                    then=Truncate(max_chars=truncate_max_chars),
                ),
            )
        ],
    )
