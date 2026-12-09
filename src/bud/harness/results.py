"""Saved tool results backed by `pydantic_ai_harness.tool_output_limits.LocalFileStore`."""

from __future__ import annotations

import asyncio
import json
import os
import time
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
from pydantic_ai_harness.tool_output_limits import Band, LocalFileStore, Spill, Truncate

from bud.harness.code import inside_code_mode

SPILL_CHARS = 10_000
PREVIEW_CHARS = 1_000
_FOREVER_DAYS = 365 * 100


class ResultStore(LocalFileStore):
    """Thin Bud wrapper over `LocalFileStore` adding offset slicing, JSON load, and retention."""

    def __init__(self, base_dir: Path, *, retention: timedelta) -> None:
        if retention.total_seconds() <= 0:
            raise ValueError("Tool-result retention must be positive")
        super().__init__(base_dir=base_dir, cleanup_after=retention)
        self.retention = retention

    def _safe_target(self, handle: str) -> Path | None:
        if not self._root.exists():
            return None
        self._check_root()
        target = self._path(handle).resolve()
        root = self._root.resolve()
        if not target.is_relative_to(root):
            return None
        return target

    async def exists(self, handle: str) -> bool:
        target = await asyncio.to_thread(self._safe_target, handle)
        return target is not None and target.is_file()

    async def read_tool_result_chars(
        self,
        handle: str,
        offset: Annotated[int, Field(ge=0)] = 0,
        limit: Annotated[int, Field(ge=1, le=4_000)] = 4_000,
        from_end: bool = False,
    ) -> str:
        """Read a stored result by character offset, including oversized single-line JSON."""
        try:
            text = (await self.read(handle)).decode("utf-8", errors="replace")
        except (FileNotFoundError, PermissionError, ValueError):
            return "Stored result expired or is unavailable. Repeat the original read-only lookup."
        if from_end:
            end = max(0, len(text) - offset)
            start = max(0, end - limit)
        else:
            start = min(offset, len(text))
            end = min(start + limit, len(text))
        return f"[Characters {start}:{end} of {len(text)}]\n{text[start:end]}"

    async def load_tool_result(self, handle: str) -> Any:
        """Load a full stored result for sandbox processing, decoding JSON when possible."""
        try:
            payload = await self.read(handle)
        except (FileNotFoundError, PermissionError, ValueError):
            raise FileNotFoundError("Tool result expired or is unavailable") from None
        if len(payload) > 8_000_000:
            raise ValueError("Stored result exceeds 8 MB. Read source data in smaller batches.")
        text = payload.decode("utf-8", errors="replace")
        try:
            return json.loads(text)
        except json.JSONDecodeError:
            return text

    async def keep_tool_result(
        self, handle: str, days: Annotated[int, Field(ge=1, le=3650)] | None = 1
    ) -> str:
        """Extend the expiry mtime of a saved result so pruning retains it longer."""
        until = await asyncio.to_thread(self._keep, handle, days)
        if until is None:
            return "Stored result expired or is unavailable. Repeat the original lookup."
        if days is None:
            return f"Kept {handle} until you choose another expiry."
        return f"Kept {handle} until {datetime.fromtimestamp(until, UTC):%Y-%m-%d}."

    def _keep(self, handle: str, days: int | None) -> float | None:
        target = self._safe_target(handle)
        if target is None or not target.is_file():
            return None
        horizon_days = days if days is not None else _FOREVER_DAYS
        until = time.time() + timedelta(days=horizon_days).total_seconds()
        retained_mtime = until - self.retention.total_seconds()
        os.utime(target, (retained_mtime, retained_mtime))
        return until

    async def prune(self) -> int:
        return await asyncio.to_thread(self._prune_expired)

    def _prune_expired(self) -> int:
        if not self._root.exists():
            return 0
        self._check_root()
        cutoff = time.time() - self.retention.total_seconds()
        removed = 0
        for path in list(self._root.rglob("*")):
            if not path.is_file():
                continue
            try:
                if path.stat().st_mtime < cutoff:
                    path.unlink()
                    removed += 1
            except OSError:
                continue
        return removed


async def spill_old_results(
    store: ResultStore,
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


def build_output_limits(
    store: ResultStore,
    *,
    spill_chars: int = SPILL_CHARS,
    preview_chars: int = PREVIEW_CHARS,
    truncate_max_chars: int = 4_000,
) -> ToolOutputLimits[None]:
    def model_visible_result(ctx: RunContext[None], tool: ToolDefinition) -> bool:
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
