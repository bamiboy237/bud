"""SQLite session events, accepted runs, and idempotent workflow projections."""

import json
import sqlite3
import threading
from collections import OrderedDict
from collections.abc import Iterator
from contextlib import contextmanager, suppress
from datetime import UTC, datetime
from pathlib import Path
from typing import Any
from uuid import uuid4

from bud.core.events import RUN_END_EVENTS, Event, EventType
from bud.core.projection import (
    AUTO_PAUSES,
    PROMPTED,
    TERMINAL_SETUP_STATUSES,
    Attachment,
    Snapshot,
    decisions,
    message_batch,
    parked_approvals,
    pause_reason,
    pending_setups,
    queue_paused,
    queued_messages,
    runs,
    setup_status_version,
    since_last_prompt,
    snapshot,
    undecided_approvals,
    unreported_job_news,
    waiting_batch,
)
from bud.harness.writes import consequential_tools, is_protected
from bud.limits import MAX_QUEUED_MESSAGES


def _is_job_session(db, session_id: str) -> bool:
    for table in ("tasks", "routine_occurrences"):
        try:
            if (
                db.execute(f"SELECT 1 FROM {table} WHERE session_id = ?", (session_id,)).fetchone()
                is not None
            ):
                return True
        except sqlite3.OperationalError:  # table may not exist yet
            continue
    return False


class QueueFull(Exception):
    pass


class StopRequested(Exception):
    pass


SCHEMA = """
CREATE TABLE IF NOT EXISTS events (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    type TEXT NOT NULL,
    data TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE (session_id, seq)
);
CREATE UNIQUE INDEX IF NOT EXISTS one_decision_per_approval
    ON events (json_extract(data, '$.approval_id'))
    WHERE type IN ('approval.granted', 'approval.denied');
CREATE UNIQUE INDEX IF NOT EXISTS one_event_per_client_message
    ON events (session_id, json_extract(data, '$.message_id'))
    WHERE type = 'user.message';
-- The latest conversation snapshots, kept out of the append-only log so that each
-- turn does not store every earlier turn again.
CREATE TABLE IF NOT EXISTS conversations (
    run_id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    data TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS conversations_by_session ON conversations (session_id);
CREATE INDEX IF NOT EXISTS events_by_type_session ON events (type, session_id);
CREATE INDEX IF NOT EXISTS events_queued_by_run
    ON events (session_id, json_extract(data, '$.run_id'))
    WHERE type = 'run.queued';
CREATE TABLE IF NOT EXISTS setup_wakeups (
    wakeup_key TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    setup_id TEXT NOT NULL,
    capability TEXT NOT NULL,
    label TEXT NOT NULL,
    outcome TEXT NOT NULL,
    status_seq INTEGER NOT NULL,
    origin TEXT,
    run_id TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS setup_wakeups_pending
    ON setup_wakeups (session_id, run_id);
"""
# Recovery replays one run, which needs its predecessor's snapshot; keep a spare.
KEEP_CONVERSATIONS = 2
CACHED_SESSIONS = 32
FOLDED_SESSIONS = 128


def _active_setup_info(events: list[Event], capability: str) -> tuple[str | None, dict | None]:
    for event in reversed(events):
        if event.type == "capability.setup" and event.data.get("capability") == capability:
            setup_id = event.data.get("setup_id") or event.id
            origin = event.data.get("origin")
            return setup_id, origin if isinstance(origin, dict) else None
    return None, None


def _session_origin(events: list[Event]) -> dict | None:
    for event in reversed(events):
        if event.type in ("run.queued", "user.message", "message.queued"):
            origin = event.data.get("origin")
            if isinstance(origin, dict):
                return origin
    return None


class EventLog:
    def __init__(self, path: Path) -> None:
        self.path = path
        # Committed events per session. The log is append-only and seq is unique, so a
        # cached prefix plus a fetch of later rows equals a full read.
        self._cache: OrderedDict[str, list[Event]] = OrderedDict()
        self._cache_lock = threading.Lock()
        # The latest fold of each session, tagged with the last seq it covers.
        self._folded: OrderedDict[str, tuple[int, Snapshot]] = OrderedDict()
        self._local = threading.local()
        self._conns: list[sqlite3.Connection] = []
        path.parent.mkdir(parents=True, exist_ok=True)
        with self._connect() as db:
            db.executescript(SCHEMA)
            columns = {row[1] for row in db.execute("PRAGMA table_info(events)")}
            if "event_key" not in columns:
                db.execute("ALTER TABLE events ADD COLUMN event_key TEXT")
            db.execute("CREATE UNIQUE INDEX IF NOT EXISTS event_key_once ON events(event_key)")

    def _open_connection(self) -> sqlite3.Connection:
        db = sqlite3.connect(self.path, timeout=5, check_same_thread=False)
        db.execute("PRAGMA journal_mode=WAL")
        db.execute("PRAGMA synchronous=NORMAL")
        db.execute("PRAGMA busy_timeout=5000")
        db.execute("PRAGMA temp_store=MEMORY")
        with self._cache_lock:
            self._conns.append(db)
        return db

    def close(self) -> None:
        with self._cache_lock:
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

    def append(self, session_id: str, type: EventType, data: dict[str, Any] | None = None) -> Event:
        with self._connect() as db:
            event = self._insert(db, session_id, type, data or {})
        assert event is not None
        return event

    def append_once(
        self,
        session_id: str,
        type: EventType,
        data: dict[str, Any] | None = None,
        *,
        key: str | None = None,
    ) -> Event | None:
        with self._connect() as db:
            return self._insert(db, session_id, type, data or {}, once=True, key=key)

    def append_once_if_unchanged(
        self,
        session_id: str,
        type: EventType,
        data: dict,
        *,
        key: str,
        observed_session: str,
        observed_seq: int,
    ) -> Event | None:
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            current = db.execute(
                "SELECT COALESCE(MAX(seq), 0) FROM events WHERE session_id = ?",
                (observed_session,),
            ).fetchone()[0]
            if current != observed_seq:
                return None
            return self._insert(db, session_id, type, data, once=True, key=key)

    def update_setup_status(
        self,
        session_id: str,
        data: dict,
        expected_event: str | None,
        *,
        key: str,
        origin: dict | None = None,
    ) -> bool:
        """Publish a check only if the same pending setup state still exists."""
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            events = self._read(db, session_id)
            version = setup_status_version(events, data["capability"])
            current = next(
                (card for card in pending_setups(events) if card.capability == data["capability"]),
                None,
            )
            if version is None or version != expected_event or current is None:
                return False
            if (current.status, current.reason) != (data["status"], data.get("reason")):
                setup_id, setup_origin = _active_setup_info(events, data["capability"])
                payload = dict(data)
                if setup_id is not None and "setup_id" not in payload:
                    payload["setup_id"] = setup_id
                inserted = self._insert(
                    db, session_id, "capability.status", payload, once=True, key=key
                )
                if inserted is not None and payload.get("status") in TERMINAL_SETUP_STATUSES:
                    effective_setup_id = str(payload.get("setup_id") or inserted.id)
                    effective_origin = (
                        origin if origin is not None else (setup_origin or _session_origin(events))
                    )
                    self._record_setup_wakeup(
                        db,
                        session_id=session_id,
                        setup_id=effective_setup_id,
                        capability=payload["capability"],
                        label=str(payload.get("label") or current.label),
                        outcome=str(payload["status"]),
                        status_seq=inserted.seq,
                        origin=effective_origin,
                    )
            return True

    @staticmethod
    def _record_setup_wakeup(
        db: sqlite3.Connection,
        *,
        session_id: str,
        setup_id: str,
        capability: str,
        label: str,
        outcome: str,
        status_seq: int,
        origin: dict | None,
    ) -> None:
        wakeup_key = f"{session_id}:{setup_id}:{outcome}"
        db.execute(
            """INSERT OR IGNORE INTO setup_wakeups (
                wakeup_key, session_id, setup_id, capability, label, outcome,
                status_seq, origin, run_id, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, NULL, ?)""",
            (
                wakeup_key,
                session_id,
                setup_id,
                capability,
                label,
                outcome,
                status_seq,
                json.dumps(origin) if origin is not None else None,
                datetime.now(UTC).isoformat(),
            ),
        )

    def answer_question(
        self, session_id: str, approval_id: str, text: str, origin: dict | None = None
    ) -> Event | None:
        """Answer only a still-pending question, atomically with message supersession."""
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            events = self._read(db, session_id)
            if approval_id in decisions(events):
                return None
            request = next(
                (item for item in waiting_batch(events) if item["approval_id"] == approval_id),
                None,
            )
            if request is None or request["tool"] != "ask_user":
                return None
            return self._insert(
                db,
                session_id,
                "question.answered",
                {"approval_id": approval_id, "text": text, "origin": origin},
                once=True,
                key=f"{session_id}:answer:{approval_id}",
            )

    @staticmethod
    def _insert(
        db: sqlite3.Connection,
        session_id: str,
        type: EventType,
        data: dict,
        *,
        once: bool = False,
        key: str | None = None,
    ) -> Event | None:
        if (
            type
            in {
                "run.started",
                "run.recovered",
                "run.waiting",
                "run.completed",
                "run.failed",
                "run.cancelled",
                "run.stop_requested",
                "approval.requested",
            }
            and "origin" not in data
        ):
            row = db.execute(
                """SELECT json_extract(data, '$.origin'),
                          COALESCE(json_extract(data, '$.message_ids[#-1]'),
                                   json_extract(data, '$.message_id')),
                          json_extract(data, '$.quiet') FROM events
                   WHERE session_id=? AND type='run.queued'
                   AND json_extract(data, '$.run_id')=?""",
                (session_id, data.get("run_id")),
            ).fetchone()
            data = {
                **data,
                "origin": json.loads(row[0]) if row and row[0] else None,
                "source_message_id": row[1] if row else None,
                "quiet": bool(row[2]) if row else False,
            }
        event_id = uuid4().hex
        created_at = datetime.now(UTC)
        verb = "INSERT OR IGNORE" if once else "INSERT"
        row = db.execute(
            f"""
            {verb} INTO events (id, session_id, seq, type, data, created_at, event_key)
            SELECT ?, ?, COALESCE(MAX(seq), 0) + 1, ?, ?, ?, ?
            FROM events WHERE session_id = ?
            RETURNING seq
            """,
            (event_id, session_id, type, json.dumps(data), created_at.isoformat(), key, session_id),
        ).fetchone()
        if row is None:
            return None
        return Event(
            id=event_id,
            session_id=session_id,
            seq=row[0],
            type=type,
            data=data,
            created_at=created_at,
        )

    def read(self, session_id: str, after: int = 0) -> list[Event]:
        with self._connect() as db:
            return self._read(db, session_id, after, remember=True)

    def _read(
        self, db: sqlite3.Connection, session_id: str, after: int = 0, *, remember: bool = False
    ) -> list[Event]:
        """Read events after `after`. Only reads outside a write transaction may update the
        cache, so rows from a transaction that later rolls back are never remembered."""
        with self._cache_lock:
            cached = self._cache.get(session_id)
            if cached is not None:
                self._cache.move_to_end(session_id)
        last = cached[-1].seq if cached else 0
        if after > last or (not cached and after > 0):
            return self._fetch(db, session_id, after)
        fresh = self._fetch(db, session_id, last)
        if remember and fresh:
            with self._cache_lock:
                if self._cache.get(session_id) is cached:
                    self._cache[session_id] = (cached or []) + fresh
                    self._cache.move_to_end(session_id)
                    while len(self._cache) > CACHED_SESSIONS:
                        self._cache.popitem(last=False)
        return [event for event in cached or [] if event.seq > after] + fresh

    def snapshot(self, session_id: str, events: list[Event]) -> Snapshot:
        """Fold a session's events into its snapshot, reusing the last fold while no event has
        been appended since. The log is append-only, so the events up to a given seq never
        change and the fold is a pure function of them; the log stays the only source of truth.

        `events` must be the whole session, as `read` returns it. The copy's lists are its own
        to change; the turns and approvals inside are shared and must not be mutated.
        """
        last = events[-1].seq if events else 0
        with self._cache_lock:
            hit = self._folded.get(session_id)
            if hit is not None and hit[0] == last:
                self._folded.move_to_end(session_id)
                folded = hit[1]
            else:
                folded = None
        if folded is None:
            folded = snapshot(session_id, events)
            with self._cache_lock:
                self._folded[session_id] = (last, folded)
                self._folded.move_to_end(session_id)
                while len(self._folded) > FOLDED_SESSIONS:
                    self._folded.popitem(last=False)
        return folded.model_copy(
            update={
                "pending_approvals": list(folded.pending_approvals),
                "tasks": list(folded.tasks),
            }
        )

    def last_seq(self, session_id: str) -> int:
        """Capture a stored-event boundary without reading the event payloads."""
        with self._connect() as db:
            return db.execute(
                "SELECT COALESCE(MAX(seq), 0) FROM events WHERE session_id = ?", (session_id,)
            ).fetchone()[0]

    @staticmethod
    def _fetch(db: sqlite3.Connection, session_id: str, after: int) -> list[Event]:
        rows = db.execute(
            "SELECT id, session_id, seq, type, data, created_at FROM events "
            "WHERE session_id = ? AND seq > ? ORDER BY seq",
            (session_id, after),
        ).fetchall()
        return [
            Event(
                id=row[0],
                session_id=row[1],
                seq=row[2],
                type=row[3],
                data=json.loads(row[4]),
                created_at=row[5],
            )
            for row in rows
        ]

    def conversation(self, session_id: str, run_id: str) -> str | None:
        """The conversation snapshot saved when `run_id` ended, if it is still kept."""
        with self._connect() as db:
            row = db.execute(
                "SELECT data FROM conversations WHERE run_id = ? AND session_id = ?",
                (run_id, session_id),
            ).fetchone()
            if row is None:
                # Logs written before the conversations table kept snapshots inline.
                row = db.execute(
                    "SELECT json_extract(data, '$.conversation') FROM events "
                    "WHERE session_id = ? AND event_key = ?",
                    (session_id, f"{run_id}:terminal"),
                ).fetchone()
        return row[0] if row and row[0] else None

    def completed_turn_source(self, session_id: str, run_id: str) -> tuple[int, datetime] | None:
        """Locate the start of a recalled exchange, including the owner's original words."""
        with self._connect() as db:
            row = db.execute(
                """
                WITH completion AS (
                    SELECT seq, created_at FROM events
                    WHERE session_id = :session AND event_key = :terminal
                      AND type = 'run.completed'
                )
                SELECT seq, created_at FROM events
                WHERE session_id = :session AND type = 'user.message'
                  AND seq < (SELECT seq FROM completion)
                  AND seq > COALESCE((
                      SELECT MAX(seq) FROM events
                      WHERE session_id = :session AND type = 'run.completed'
                        AND seq < (SELECT seq FROM completion)
                  ), 0)
                UNION ALL
                SELECT seq, created_at FROM completion
                ORDER BY seq LIMIT 1
                """,
                {"session": session_id, "terminal": f"{run_id}:terminal"},
            ).fetchone()
        return (row[0], datetime.fromisoformat(row[1])) if row else None

    def exists(self, session_id: str) -> bool:
        with self._connect() as db:
            return (
                db.execute(
                    "SELECT 1 FROM events WHERE session_id = ? LIMIT 1", (session_id,)
                ).fetchone()
                is not None
            )

    def conversation_history(self, offset: int) -> list[dict[str, Any]]:
        with self._connect() as db:
            db.row_factory = sqlite3.Row
            return [
                dict(row)
                for row in db.execute(
                    """WITH chats AS (
                        SELECT session_id, MIN(seq) AS first_seq, MAX(created_at) AS updated
                        FROM events WHERE type='user.message' GROUP BY session_id
                    )
                    SELECT chats.session_id, chats.first_seq AS seq, chats.updated,
                        SUBSTR(json_extract(events.data, '$.text'), 1, 120) AS title
                    FROM chats JOIN events
                    ON events.session_id=chats.session_id AND events.seq=chats.first_seq
                    ORDER BY chats.updated DESC, chats.session_id LIMIT 50 OFFSET ?""",
                    (offset,),
                )
            ]

    def primary_session(self, preferred: str | None = None) -> str:
        """Choose once, transactionally; never guess which old thread to merge."""
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            row = db.execute(
                "SELECT session_id FROM events WHERE event_key='owner:primary-session'"
            ).fetchone()
            if row:
                if not db.execute(
                    "SELECT 1 FROM events WHERE session_id=? AND type='session.created'",
                    (row[0],),
                ).fetchone():
                    raise ValueError("Primary conversation is unavailable; it was not replaced.")
                if preferred is not None and preferred != row[0]:
                    raise ValueError(
                        "The primary conversation is already set. Explicit threads were not merged."
                    )
                return row[0]
            session_id = preferred or uuid4().hex
            exists = db.execute(
                "SELECT 1 FROM events WHERE session_id=? AND type='session.created'",
                (session_id,),
            ).fetchone()
            if preferred is not None and not exists:
                raise ValueError("The requested existing conversation is unavailable.")
            if not exists:
                self._insert(db, session_id, "session.created", {})
            self._insert(db, session_id, "session.primary", {}, key="owner:primary-session")
            return session_id

    def existing_primary_session(self) -> str | None:
        with self._connect() as db:
            row = db.execute(
                "SELECT session_id FROM events WHERE event_key='owner:primary-session'"
            ).fetchone()
        return row[0] if row is not None else None

    def accept_message(
        self,
        session_id: str,
        text: str,
        message_id: str,
        origin: dict | None = None,
        *,
        attachments: list[Attachment] | None = None,
        supersedes_message_id: str | None = None,
    ) -> Event | None:
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            event = self._accept_message(
                db,
                session_id,
                text,
                message_id,
                origin,
                attachments=attachments,
                supersedes_message_id=supersedes_message_id,
            )
            if event is not None:
                self._supersede(db, session_id, message_id, origin)
                reason = pause_reason(self._read(db, session_id))
                if reason in AUTO_PAUSES:
                    # A new message is the owner saying "carry on"; the failure note
                    # in model history tells the next run what went wrong.
                    self._insert(
                        db,
                        session_id,
                        "queue.resumed",
                        {"reason": "new_message", "after": reason, "message_id": message_id},
                    )
            return event

    def _supersede(self, db, session_id: str, message_id: str, origin: dict | None) -> None:
        """New input arrived while proposals wait for the owner.

        In the owner's own conversation an action stays open (parked): the waiting run
        moves on, and the action runs only if the owner approves it later. A question is
        retired, since the new message usually answers it. In a job's session, steering
        retires every pending proposal. Granted permissions never change.
        """
        park = not _is_job_session(db, session_id)
        for request in undecided_approvals(self._read(db, session_id)):
            keep = park and request["tool"] != "ask_user"
            self._insert(
                db,
                session_id,
                "approval.parked" if keep else "approval.denied",
                {
                    "approval_id": request["approval_id"],
                    "origin": origin,
                    "revision_message_id": message_id,
                },
            )

    def _supersede_updates(self, db, session_id: str, run_id: str) -> bool:
        events = self._read(db, session_id)
        started = next(
            event.seq
            for event in reversed(events)
            if event.type == "run.queued" and event.data["run_id"] == run_id
        )
        pending = {item.message_id for item in queued_messages(events)}
        update = next(
            (
                event
                for event in reversed(events)
                if event.seq > started
                and event.type == "message.queued"
                and event.data["message_id"] in pending
            ),
            None,
        )
        if update is None or not undecided_approvals(events):
            return False
        self._supersede(db, session_id, update.data["message_id"], update.data.get("origin"))
        return True

    def supersede_updates(self, session_id: str) -> bool:
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            pending = undecided_approvals(self._read(db, session_id))
            return bool(pending) and self._supersede_updates(db, session_id, pending[0]["run_id"])

    def _accept_message(
        self,
        db,
        session_id: str,
        text: str,
        message_id: str,
        origin: dict | None,
        *,
        source_run: str | None = None,
        attachments: list[Attachment] | None = None,
        supersedes_message_id: str | None = None,
    ) -> Event | None:
        if supersedes_message_id == message_id:
            raise ValueError("A message cannot supersede itself.")
        files = [attachment.model_dump() for attachment in attachments or []]
        previous = db.execute(
            """SELECT data FROM events WHERE session_id = ?
                   AND type IN ('message.queued', 'user.message')
                   AND json_extract(data, '$.message_id') = ? ORDER BY seq LIMIT 1""",
            (session_id, message_id),
        ).fetchone()
        if previous:
            data = json.loads(previous[0])
            if (
                data["text"] != text
                or data.get("origin") != origin
                or data.get("attachments", []) != files
                or data.get("supersedes_message_id") != supersedes_message_id
            ):
                raise ValueError("Message ID already used with different content or origin")
            return None
        if len(queued_messages(self._read(db, session_id))) >= MAX_QUEUED_MESSAGES:
            raise QueueFull(f"This conversation already has {MAX_QUEUED_MESSAGES} waiting messages")
        return self._insert(
            db,
            session_id,
            "message.queued",
            {
                "message_id": message_id,
                "text": text,
                "origin": origin,
                **({"source_run": source_run} if source_run else {}),
                **({"attachments": files} if files else {}),
                **(
                    {"supersedes_message_id": supersedes_message_id}
                    if supersedes_message_id
                    else {}
                ),
            },
        )

    def revise_approval(
        self, session_id: str, approval_id: str, text: str, message_id: str, origin: dict
    ) -> Event | None:
        """Retire one pending permission and accept its correction atomically.

        Other proposals waiting in the same step are handled as for any new message: parked
        in the owner's conversation, retired in a job's session.
        """
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            event = self._accept_message(db, session_id, text, message_id, origin)
            if event is None:
                # A repeated transport request cannot decline a later proposal.
                return None
            pending = undecided_approvals(self._read(db, session_id))
            if approval_id not in {request["approval_id"] for request in pending}:
                raise ValueError("That action is no longer waiting for approval.")
            self._insert(
                db,
                session_id,
                "approval.denied",
                {"approval_id": approval_id, "origin": origin, "revision_message_id": message_id},
            )
            self._supersede(db, session_id, message_id, origin)
            return event

    def edit_message(self, session_id: str, message_id: str, text: str) -> None:
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if not any(
                m.message_id == message_id for m in queued_messages(self._read(db, session_id))
            ):
                raise ValueError("Message is no longer queued")
            self._insert(db, session_id, "message.edited", {"message_id": message_id, "text": text})

    def cancel_message(self, session_id: str, message_id: str) -> bool:
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if not any(
                m.message_id == message_id for m in queued_messages(self._read(db, session_id))
            ):
                return False
            self._insert(db, session_id, "message.cancelled", {"message_id": message_id})
            return True

    def set_queue_paused(self, session_id: str, paused: bool) -> bool:
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            reason = pause_reason(self._read(db, session_id))
            if (reason is not None) == paused and not (paused and reason == "stopped"):
                return False
            self._insert(
                db,
                session_id,
                "queue.paused" if paused else "queue.resumed",
                {"reason": "owner"},
            )
            return True

    def pause_queue(self, session_id: str, reason: str) -> None:
        """Pause queued work for a reason bud found itself; the owner's next message lifts it."""
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if not queue_paused(self._read(db, session_id)):
                self._insert(db, session_id, "queue.paused", {"reason": reason})

    def dispatch_message(self, session_id: str, message_id: str, run: dict) -> bool:
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            events = self._read(db, session_id)
            pending = queued_messages(events)
            states = runs(events)
            if (
                queue_paused(events)
                or not pending
                or pending[0].message_id != message_id
                or (
                    states
                    and states[-1].status in ("queued", "running", "stopping", "awaiting_approval")
                )
            ):
                return False
            batch = message_batch(events)
            if run.get("message_ids", [message_id]) != [item.message_id for item in batch]:
                return False
            if run["text"] != "\n\n".join(item.text for item in batch):
                return False
            for item in batch:
                self._insert(db, session_id, "user.message", item.model_dump(), once=True)
                self._insert(
                    db,
                    session_id,
                    "message.dispatched",
                    {"message_id": item.message_id, "run_id": run["run_id"]},
                )
            self._insert(db, session_id, "run.queued", run, key=f"{run['run_id']}:queued")
            return True

    def dispatch_follow_up(self, session_id: str, run: dict, *, key: str) -> bool:
        """Release an idle Stop pause and queue the timer run in one transaction."""
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            events = self._read(db, session_id)
            reason = pause_reason(events)
            states = runs(events)
            if (
                reason not in (None, "stopped")
                or queued_messages(events)
                or (reason == "stopped" and parked_approvals(events))
                or (
                    states
                    and states[-1].status in ("queued", "running", "stopping", "awaiting_approval")
                )
            ):
                return False
            if self._insert(db, session_id, "run.queued", run, once=True, key=key) is None:
                return False
            if reason == "stopped":
                self._insert(db, session_id, "queue.resumed", {"reason": "follow_up"})
            return True

    def claim_steering_messages(self, session_id: str, run_id: str) -> list[dict[str, Any]]:
        """Atomically claim queued owner messages for injection into an active run."""
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if self._stopped(db, run_id):
                return []
            events = self._read(db, session_id)
            if queue_paused(events):
                return []
            states = runs(events)
            if (
                not states
                or states[-1].run_id != run_id
                or states[-1].status not in ("queued", "running")
            ):
                return []
            pending = queued_messages(events)
            if not pending:
                return []
            claimed: list[dict[str, Any]] = []
            for item in pending:
                # File messages start their own turn so the runner supplies the
                # attachment context. Keep later messages behind them in order.
                if item.attachments:
                    break
                payload = item.model_dump()
                inserted = self._insert(
                    db,
                    session_id,
                    "user.message",
                    {**payload, "run_id": run_id, "steered": True},
                    once=True,
                )
                if inserted is None:
                    continue
                self._insert(
                    db,
                    session_id,
                    "message.dispatched",
                    {"message_id": item.message_id, "run_id": run_id, "steered": True},
                )
                claimed.append(payload)
            return claimed

    def dispatch_job_report(self, session_id: str, run: dict) -> bool:
        """Queue a turn that reports ended jobs, if they are still unreported and nothing waits."""
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            events = self._read(db, session_id)
            states = runs(events)
            if (
                queue_paused(events)
                or queued_messages(events)
                or not unreported_job_news(events)
                or (
                    states
                    and states[-1].status in ("queued", "running", "stopping", "awaiting_approval")
                )
            ):
                return False
            self._insert(db, session_id, "run.queued", run, key=f"{run['run_id']}:queued")
            return True

    def pending_setup_wakeups(
        self, session_id: str, events: list[Event] | None = None
    ) -> list[dict[str, Any]]:
        """Durable terminal setup outcomes not yet covered by a completed prompted turn."""
        if events is None:
            events = self.read(session_id)
        lower, _ = since_last_prompt(events, {"run_id": None})
        with self._connect() as db:
            rows = db.execute(
                """SELECT wakeup_key, setup_id, capability, label, outcome, status_seq, origin
                   FROM setup_wakeups
                   WHERE session_id = ? AND run_id IS NULL AND status_seq > ?
                   ORDER BY status_seq""",
                (session_id, lower),
            ).fetchall()
        return [
            {
                "wakeup_key": row[0],
                "setup_id": row[1],
                "capability": row[2],
                "label": row[3],
                "outcome": row[4],
                "status_seq": row[5],
                "origin": json.loads(row[6]) if row[6] is not None else None,
            }
            for row in rows
        ]

    def dispatch_setup_wakeup(self, session_id: str, run: dict) -> bool:
        """Queue one wakeup turn for terminal setup outcomes if still pending and idle."""
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            events = self._read(db, session_id)
            states = runs(events)
            if (
                queue_paused(events)
                or queued_messages(events)
                or (
                    states
                    and states[-1].status in ("queued", "running", "stopping", "awaiting_approval")
                )
            ):
                return False
            lower, _ = since_last_prompt(events, {"run_id": None})
            rows = db.execute(
                """SELECT origin FROM setup_wakeups
                   WHERE session_id = ? AND run_id IS NULL AND status_seq > ?
                   ORDER BY status_seq""",
                (session_id, lower),
            ).fetchall()
            if not rows:
                return False
            if run.get("origin") is None:
                origin = next(
                    (json.loads(row[0]) for row in reversed(rows) if row[0] is not None),
                    None,
                )
                if origin is None:
                    origin = _session_origin(events)
                if origin is not None:
                    run = {**run, "origin": origin}
            db.execute(
                """UPDATE setup_wakeups SET run_id = ?
                   WHERE session_id = ? AND run_id IS NULL AND status_seq > ?""",
                (run["run_id"], session_id, lower),
            )
            self._insert(db, session_id, "run.queued", run, key=f"{run['run_id']}:queued")
            return True

    def setup_wakeup_sessions(self) -> list[str]:
        with self._connect() as db:
            rows = db.execute(
                "SELECT DISTINCT session_id FROM setup_wakeups WHERE run_id IS NULL"
            ).fetchall()
        return [row[0] for row in rows]

    def queue_sessions(self) -> list[str]:
        with self._connect() as db:
            return [
                row[0]
                for row in db.execute(
                    "SELECT DISTINCT session_id FROM events WHERE type = 'message.queued'"
                )
            ]

    def stop_requested(self, run_id: str) -> bool:
        with self._connect() as db:
            return self._stopped(db, run_id)

    @staticmethod
    def _stopped(db: sqlite3.Connection, run_id: str) -> bool:
        return (
            db.execute("SELECT 1 FROM events WHERE event_key = ?", (f"{run_id}:stop",)).fetchone()
            is not None
        )

    def request_stop(self, session_id: str, *, run_id: str | None = None) -> dict | None:
        active_statuses = ("queued", "running", "awaiting_approval", "stopping")
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            events = self._read(db, session_id)
            states = runs(events)
            if run_id is not None:
                current = next((state for state in states if state.run_id == run_id), None)
                if current is None or current.status not in active_statuses:
                    return None
                if not queue_paused(events):
                    self._insert(db, session_id, "queue.paused", {"reason": "stopped"})
            else:
                if not queue_paused(events):
                    self._insert(db, session_id, "queue.paused", {"reason": "stopped"})
                if not states or states[-1].status not in active_statuses:
                    return None
                current = states[-1]
            data = {"run_id": current.run_id, "reason": "Stopped by the user."}
            self._insert(
                db, session_id, "run.stop_requested", data, once=True, key=f"{current.run_id}:stop"
            )
            for request in undecided_approvals(events):
                if run_id is None or request.get("run_id") in (None, current.run_id):
                    self._insert(
                        db,
                        session_id,
                        "approval.denied",
                        {"approval_id": request["approval_id"], "reason": "Stopped by the user."},
                        once=True,
                    )
            if current.status == "awaiting_approval":
                self._ack_stop(db, session_id, current.run_id)
            return data

    def acknowledge_stop(self, session_id: str, run_id: str) -> None:
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if self._stopped(db, run_id):
                self._ack_stop(db, session_id, run_id)

    def _ack_stop(self, db: sqlite3.Connection, session_id: str, run_id: str) -> None:
        events = self._read(db, session_id)
        returned = {
            e.data["call_id"]
            for e in events
            if e.type == "tool.result" and e.data["run_id"] == run_id
        }
        consequential = consequential_tools()
        uncertain = [
            e.data["tool"]
            for e in events
            if e.type == "action.decided"
            and e.data["run_id"] == run_id
            and e.data["call_id"] not in returned
            and (
                e.data["outcome"] == "approved"
                or (
                    e.data["outcome"] in ("allowed", "auto-allow")
                    and (e.data["tool"] in consequential or is_protected(str(e.data["tool"])))
                )
            )
        ]
        cancelled = self._insert(
            db,
            session_id,
            "run.cancelled",
            {
                "run_id": run_id,
                "reason": (
                    f"Stopped. Check the outcome of {', '.join(uncertain)} before retrying."
                    if uncertain
                    else "Stopped by the user."
                ),
                "uncertain_tools": uncertain,
            },
            once=True,
            key=f"{run_id}:stopped",
        )
        if cancelled is not None and uncertain:
            # Stays paused even through new messages: the owner must check first.
            self._insert(
                db, session_id, "queue.paused", {"reason": "uncertain", "tools": uncertain}
            )

    def has_unreturned_decision(self, session_id: str, run_id: str, call_id: str) -> str | None:
        """Return the tool name if this call already recorded permission without a tool result."""
        with self._connect() as db:
            events = self._read(db, session_id)
        if any(
            e.type == "tool.result"
            and e.data.get("run_id") == run_id
            and e.data.get("call_id") == call_id
            for e in events
        ):
            return None
        for e in reversed(events):
            if (
                e.type == "action.decided"
                and e.data.get("run_id") == run_id
                and e.data.get("call_id") == call_id
                and e.data.get("outcome") in ("approved", "allowed", "auto-allow")
            ):
                return str(e.data.get("tool"))
        return None

    def expire_approval(
        self,
        session_id: str,
        approval_id: str,
        *,
        reason: str = "Approval expired.",
        origin: dict | None = None,
    ) -> bool:
        """Atomically expire and deny an open approval request."""
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            events = self._read(db, session_id)
            if approval_id in decisions(events):
                return False
            request = next(
                (
                    item
                    for item in [*waiting_batch(events), *parked_approvals(events)]
                    if item["approval_id"] == approval_id
                ),
                None,
            )
            if request is None:
                return False
            self._insert(
                db,
                session_id,
                "approval.expired",
                {
                    "approval_id": approval_id,
                    "tool": request.get("tool"),
                    "expires_at": request.get("expires_at"),
                },
                once=True,
                key=f"expired:{approval_id}",
            )
            denied = self._insert(
                db,
                session_id,
                "approval.denied",
                {
                    "approval_id": approval_id,
                    "reason": reason,
                    "expired": True,
                    "origin": origin,
                },
                once=True,
            )
            return denied is not None

    def record_action(self, session_id: str, run_id: str, decision: dict) -> None:
        # Permission and Stop serialize on the same database transaction.
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if self._stopped(db, run_id):
                raise StopRequested("This run was stopped before another tool received permission")
            self._insert(
                db,
                session_id,
                "action.decided",
                {"run_id": run_id, **decision},
                once=True,
                key=f"{run_id}:decision:{decision['call_id']}",
            )

    def finish_run(
        self, session_id: str, run_id: str, kind: EventType, data: dict, approvals: list[dict]
    ) -> None:
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if self._stopped(db, run_id):
                self._ack_stop(db, session_id, run_id)
                return
            for request in approvals:
                self._insert(
                    db,
                    session_id,
                    "approval.requested",
                    request,
                    once=True,
                    key=f"{run_id}:approval:{request['call_id']}",
                )
            conversation = data.get("conversation")
            if conversation is not None:
                data = {key: value for key, value in data.items() if key != "conversation"}
                data["conversation_saved"] = True
            terminal = self._insert(db, session_id, kind, data, once=True, key=f"{run_id}:terminal")
            if terminal is not None and conversation is not None:
                db.execute(
                    "INSERT OR REPLACE INTO conversations (run_id, session_id, data) "
                    "VALUES (?, ?, ?)",
                    (run_id, session_id, conversation),
                )
                db.execute(
                    """DELETE FROM conversations WHERE session_id = ? AND rowid NOT IN (
                        SELECT rowid FROM conversations WHERE session_id = ?
                        ORDER BY rowid DESC LIMIT ?)""",
                    (session_id, session_id, KEEP_CONVERSATIONS),
                )
            if terminal is not None and kind in ("run.completed", "run.waiting"):
                row = db.execute(
                    """SELECT json_extract(data, '$.trigger'), seq FROM events
                       WHERE session_id = ? AND type = 'run.started'
                       AND json_extract(data, '$.run_id') = ?""",
                    (session_id, run_id),
                ).fetchone()
                if row and row[0] in PROMPTED:
                    db.execute(
                        """UPDATE setup_wakeups SET run_id = ?
                           WHERE session_id = ? AND run_id IS NULL AND status_seq < ?""",
                        (run_id, session_id, row[1]),
                    )
            if terminal is not None and kind == "run.waiting":
                self._supersede_updates(db, session_id, run_id)
            if (
                terminal is not None
                and kind == "run.failed"
                and not queue_paused(self._read(db, session_id))
            ):
                self._insert(db, session_id, "queue.paused", {"reason": "failed"})

    def sessions_with_requests(self) -> list[str]:
        """Every session that ever asked for an approval, chats and jobs alike."""
        with self._connect() as db:
            rows = db.execute(
                "SELECT DISTINCT session_id FROM events WHERE type = 'approval.requested'"
            ).fetchall()
        return [row[0] for row in rows]

    def sessions_with_waiting_runs(self) -> list[str]:
        with self._connect() as db:
            return [
                row[0]
                for row in db.execute(
                    "SELECT DISTINCT session_id FROM events WHERE type='run.waiting'"
                )
            ]

    def sessions_with_decisions(self) -> list[str]:
        with self._connect() as db:
            rows = db.execute(
                "SELECT DISTINCT session_id FROM events "
                "WHERE type IN ('approval.granted', 'approval.denied', 'question.answered')"
            ).fetchall()
        return [row[0] for row in rows]

    def pending_runs(self) -> list[dict]:
        with self._connect() as db:
            rows = db.execute(
                """SELECT queued.data FROM events AS queued
                WHERE queued.type = 'run.queued' AND NOT EXISTS (
                    SELECT 1 FROM events AS ended
                    WHERE ended.session_id = queued.session_id
                    AND ended.type IN (
                        'run.waiting', 'run.completed', 'run.failed', 'run.cancelled'
                    )
                    AND json_extract(ended.data, '$.run_id') = json_extract(queued.data, '$.run_id')
                ) ORDER BY queued.created_at"""
            ).fetchall()
        return [json.loads(row[0]) for row in rows]

    def saved_runs(self) -> list[tuple[str, str, datetime]]:
        """Each run with saved messages: session, run id, and when its messages were first
        saved, oldest first."""
        with self._connect() as db:
            rows = db.execute(
                """SELECT session_id, json_extract(data, '$.run_id'), MIN(created_at)
                FROM events WHERE type IN ('run.waiting', 'run.completed')
                GROUP BY session_id, json_extract(data, '$.run_id')
                ORDER BY MIN(created_at), MIN(seq)"""
            ).fetchall()
        return [(row[0], row[1], datetime.fromisoformat(row[2])) for row in rows]

    def run_messages(self, run_id: str) -> list[dict]:
        """The messages a run saved, in order, across its approval pauses."""
        with self._connect() as db:
            rows = db.execute(
                """SELECT json_extract(data, '$.messages') FROM events
                WHERE type IN ('run.waiting', 'run.completed')
                AND json_extract(data, '$.run_id') = ? ORDER BY created_at, seq""",
                (run_id,),
            ).fetchall()
        return [message for row in rows for message in json.loads(row[0])]

    def unfinished_runs(self) -> list[tuple[str, str]]:
        placeholders = ", ".join("?" for _ in RUN_END_EVENTS)
        with self._connect() as db:
            rows = db.execute(
                f"""SELECT started.session_id, json_extract(started.data, '$.run_id')
                FROM events AS started WHERE started.type = 'run.started' AND NOT EXISTS (
                    SELECT 1 FROM events AS ended WHERE ended.session_id = started.session_id
                    AND ended.type IN ({placeholders})
                    AND json_extract(ended.data, '$.run_id')
                        = json_extract(started.data, '$.run_id')
                )""",
                RUN_END_EVENTS,
            ).fetchall()
        return [(row[0], row[1]) for row in rows]
