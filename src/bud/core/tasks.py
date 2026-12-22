"""Jobs reuse ordinary sessions; the feed receives their approvals and results."""

import json
import logging
import os
import re
import stat
from collections.abc import Awaitable, Callable
from contextlib import suppress
from dataclasses import dataclass
from datetime import datetime, timedelta
from pathlib import Path
from typing import Annotated
from uuid import NAMESPACE_URL, uuid4, uuid5

from pydantic import BaseModel, Field
from pydantic_ai import DeferredToolRequests, ModelRetry, RunContext, ToolOutput
from pydantic_ai.capabilities import AbstractCapability
from pydantic_ai.messages import ToolCallPart
from pydantic_ai.models import ModelRequestContext
from pydantic_ai.tools import ToolDefinition
from pydantic_ai.toolsets import FunctionToolset

from bud.core.events import Event, EventType
from bud.core.hub import Hub
from bud.core.log import QueueFull
from bud.core.projection import (
    JobReport,
    TaskView,
    pause_reason,
    queue_paused,
    queued_messages,
    reply_text,
    report_text,
    runs,
)
from bud.harness.actions import Policy
from bud.harness.spiral import work_tools_off
from bud.harness.verify import JobVerifier
from bud.limits import MAX_MESSAGE_CHARS, MAX_OPEN_TASKS
from bud.workspace import PRIVATE_WORDS

# A job reads its queue between steps; more waiting updates than this is a flood.
MAX_PENDING_UPDATES = 3

CONTROL_TOOLS = {"start_task", "update_task", "inspect_task", "stop_task", "withdraw_request"}
FINISHED = {"completed", "failed", "cancelled"}
# Statuses where the job itself should be making progress, not waiting on the owner.
WORKING = {"queued", "running"}


def job_output(verifier: JobVerifier | None) -> list:
    """The ways a job run may end: finish_job, or waiting on an approval.

    The job never picks its own label. finish_job runs two gates and code counts the result:
    every expected item present is delivered, some is partly delivered, none is not delivered.
    A gap the job reports itself makes an otherwise complete result partly delivered.
    """

    async def finish_job(
        ctx: RunContext[None], summary: str, missing: list[str] | None = None
    ) -> JobReport:
        """End this job with a report for the owner. This is the only way a job finishes.

        The system checks what you delivered against the brief's expected items and sets the
        outcome itself.

        Args:
            summary: What the job produced or found, in a few plain sentences for the owner.
                For a job without a saved file, put the answer itself here.
            missing: Each requested item you could not deliver, and why.
        """
        brief = TaskBrief.model_validate((ctx.metadata or {})["bud_brief"])
        notes = [note for note in (missing or []) if note.strip()]
        files = saved_files(ctx)
        written = {path: text for path, text in files.items() if text.strip()}
        report = {"summary": summary, "notes": notes, "saved": list(files)}
        # Gate 1, code: a requested file must exist and have content.
        if brief.deliver_file and not written:
            if not notes:
                raise ModelRetry(
                    "The brief asks for a saved file, but this job saved none with content. "
                    "Save it, or call finish_job with missing saying why it could not be saved."
                )
            return JobReport(outcome="not_delivered", missing=brief.items(), checked=True, **report)
        # Gate 2: a separate checker sees only the expected items and the delivered text.
        deliverable = "\n\n".join(f"File {path}:\n{text}" for path, text in written.items())
        if not brief.deliver_file:
            deliverable = f"{summary}\n\n{deliverable}".strip()
        answers = (
            await verifier.check(brief.items(), deliverable, list(written)) if verifier else None
        )
        if answers is None:
            # Unchecked: keep the job's own account, and say so in the report.
            outcome = "partly_delivered" if notes else "delivered"
            return JobReport(outcome=outcome, missing=[], checked=False, **report)
        absent = [item for item, present in answers.items() if not present]
        outcome = (
            # The job's own account of a gap stands even when the checker found every item.
            ("partly_delivered" if notes else "delivered")
            if not absent
            else "not_delivered"
            if len(absent) == len(answers)
            else "partly_delivered"
        )
        return JobReport(outcome=outcome, missing=absent, checked=True, **report)

    # Gate 1 can send the job back; allow a few tries before the run fails.
    return [ToolOutput(finish_job, name="finish_job", max_retries=3), DeferredToolRequests]


def saved_files(ctx: RunContext[None]) -> dict[str, str]:
    """Each workspace file this job saved, with the text it last wrote there.

    A save is known from tool return metadata the model never sees; its text comes from
    the call that produced that return.
    """
    calls: dict[str, dict] = {}
    files: dict[str, str] = {}
    for message in ctx.messages:
        for part in getattr(message, "parts", []):
            if isinstance(part, ToolCallPart):
                calls[part.tool_call_id] = part.args_as_dict()
                continue
            metadata = getattr(part, "metadata", None)
            artifact = metadata.get("artifact") if isinstance(metadata, dict) else None
            if isinstance(artifact, dict) and isinstance(artifact.get("path"), str):
                args = calls.get(getattr(part, "tool_call_id", ""), {})
                content = args.get("content")
                files[artifact["path"]] = content if isinstance(content, str) else ""
    return files


class TaskBrief(BaseModel):
    goal: str = Field(
        min_length=1,
        max_length=20_000,
        description="The person's requested outcome, exact content and constraints.",
    )
    inputs: list[Annotated[str, Field(max_length=2000)]] = Field(
        max_length=20,
        description="Relevant source IDs, file paths and supplied facts.",
    )
    expected_result: str = Field(
        min_length=1,
        max_length=4000,
        description="The requested answer or deliverable.",
    )
    # Older briefs have neither field; items() falls back to expected_result.
    expected_items: list[Annotated[str, Field(min_length=1, max_length=300)]] = Field(
        default_factory=list,
        max_length=12,
        description="Each separate piece of content the person asked to receive, as a short "
        "checkable item, for example 'renewal date' or 'booking links'. Put execution "
        "constraints like waiting for approval before writing in goal. List only content the "
        "finished deliverable should contain. A requested saved file is checked separately "
        "using deliver_file. When the person asked to hear once something happens, the "
        "item is that it happened, for example 'report R-2291 is ready', not its status.",
    )
    deliver_file: bool = Field(
        default=False,
        description="True when the person asked for a saved document or file.",
    )

    def items(self) -> list[str]:
        return self.expected_items or [self.expected_result]

    def text(self) -> str:
        return (
            f"Goal: {self.goal}\nInputs:\n"
            + "\n".join(f"- {value}" for value in self.inputs)
            + f"\nExpected result: {self.expected_result}\nChecklist:\n"
            + "\n".join(f"- {item}" for item in self.items())
            + ("\nSave the result as a workspace file." if self.deliver_file else "")
        )


class WorkItem(BaseModel):
    task_id: int
    feed_id: str
    session_id: str
    title: str
    brief: TaskBrief
    origin: dict | None
    skills: dict[str, str] | None
    owner_request: str | None = None
    parent_task_id: int | None = None


PROGRESS_NOTES = """<progress_notes>
Your notes are this job's live status. The person and the main assistant read them to see
how the job is going without interrupting you.

- Before each group of related tool calls, write one short note (8 to 15 words) in the same
  message as the calls. Say what you just learned and what you will do next.
- Connect each note to the previous one, so the notes read as a running story.
- When something fails or surprises you, say so and say what you will try instead.
- One note covers a group of related steps. Skip notes for single quick reads.
- Report only what you have seen. Say "found" only for things you have read.

Examples of the style, not the content:
- "Inbox searched; two threads mention the contract. Reading both now."
- "Supplier page shows no price. Checking their PDF price list instead."
</progress_notes>"""


def letter(number: int) -> str:
    result = ""
    while number:
        number, digit = divmod(number - 1, 26)
        result = chr(65 + digit) + result
    return result


def _owner_words(ctx: RunContext[None]) -> str | None:
    """The owner's message behind the current run, never a brief bud wrote itself."""
    request = (ctx.metadata or {}).get("bud_request")
    return request if isinstance(request, str) and request.strip() else None


logger = logging.getLogger(__name__)


def report_name(item: WorkItem, finished: datetime) -> str:
    """Where a finished job's report goes in the workspace, fixed by the job and its end.

    Words Bud's file tools treat as private are left out, so Bud can read the report back.
    """
    words = re.findall(r"[a-z0-9]+", item.title.lower())
    slug = "-".join(word for word in words if word not in PRIVATE_WORDS)[:60].strip("-")
    return f"reports/{finished:%Y-%m-%d-%H%M%S}-job-{item.task_id}-{slug or 'report'}.md"


def save_report(workspace: Path, name: str, item: WorkItem, finished: datetime, text: str) -> bool:
    """Writes the report once, owner-only. Returns whether the report file is there.

    An existing file is never replaced, so the owner's edits are safe. Every folder is
    opened without following links, so nothing is written outside the workspace.
    """
    folder, file = name.split("/")
    stamp = f"Job {item.task_id}, finished {finished:%Y-%m-%d %H:%M} UTC."
    body = f"# {item.title}\n\n{stamp}\n\n{text}\n".encode()
    directory = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    root = os.open(workspace, directory)
    try:
        with suppress(FileExistsError):
            os.mkdir(folder, 0o700, dir_fd=root)
        reports = os.open(folder, directory, dir_fd=root)
        try:
            try:
                fd = os.open(
                    file,
                    os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW,
                    0o600,
                    dir_fd=reports,
                )
            except FileExistsError:
                found = os.stat(file, dir_fd=reports, follow_symlinks=False)
                return stat.S_ISREG(found.st_mode)
            with os.fdopen(fd, "wb") as stream:
                stream.write(body)
            return True
        finally:
            os.close(reports)
    finally:
        os.close(root)


def _last_report(events: list) -> dict:
    """The report filed by the job's latest finished run, if it filed one."""
    for event in reversed(events):
        if event.type == "run.completed":
            return event.data.get("report") or {}
    return {}


class WorkItems:
    def __init__(self, hub: Hub, workspace: Path | None = None) -> None:
        self.hub = hub
        self.log = hub.log
        # Finished jobs save their report here, without asking. None keeps reports in chat.
        self.workspace = workspace
        with self.log._connect() as db:
            db.executescript("""
                CREATE TABLE IF NOT EXISTS tasks (
                    task_id INTEGER PRIMARY KEY AUTOINCREMENT,
                    feed_id TEXT NOT NULL,
                    session_id TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL,
                    brief TEXT NOT NULL,
                    origin TEXT NOT NULL,
                    source_id TEXT NOT NULL UNIQUE,
                    skills TEXT
                );
                CREATE INDEX IF NOT EXISTS tasks_by_feed ON tasks(feed_id);
            """)
            columns = {row[1] for row in db.execute("PRAGMA table_info(tasks)")}
            if "skills" not in columns:
                db.execute("ALTER TABLE tasks ADD COLUMN skills TEXT")
            if "owner_request" not in columns:
                # The owner's own words that started or steered the job; the approval
                # reviewer judges the job's writes against these, never against the brief.
                db.execute("ALTER TABLE tasks ADD COLUMN owner_request TEXT")
            # After owner_request, so SELECT * keeps the same column order everywhere.
            if "parent_task_id" not in columns:
                # The job that started this one; NULL when the main conversation did. Jobs
                # cannot start jobs yet (THE-170), but scoping already follows this tree.
                db.execute("ALTER TABLE tasks ADD COLUMN parent_task_id INTEGER")

    @staticmethod
    def _item(row) -> WorkItem:
        return WorkItem(
            task_id=row[0],
            feed_id=row[1],
            session_id=row[2],
            title=row[3],
            brief=TaskBrief.model_validate_json(row[4]),
            origin=json.loads(row[5]),
            skills=json.loads(row[7]) if row[7] is not None else None,
            owner_request=row[8] if len(row) > 8 else None,
            parent_task_id=row[9] if len(row) > 9 else None,
        )

    def items(self, feed_id: str | None = None) -> list[WorkItem]:
        with self.log._connect() as db:
            rows = db.execute(
                "SELECT * FROM tasks"
                + (" WHERE feed_id=?" if feed_id else "")
                + " ORDER BY task_id",
                (feed_id,) if feed_id else (),
            ).fetchall()
        return [self._item(row) for row in rows]

    def for_session(self, session_id: str) -> WorkItem | None:
        with self.log._connect() as db:
            row = db.execute("SELECT * FROM tasks WHERE session_id=?", (session_id,)).fetchone()
        return self._item(row) if row else None

    def get(self, feed_id: str, task_id: int, caller: int | None = None) -> WorkItem:
        """A job the caller may manage: any job in the conversation for the main bud
        (caller None), or a job below the calling job in the tree, never itself."""
        with self.log._connect() as db:
            row = db.execute(
                "SELECT * FROM tasks WHERE feed_id=? AND task_id=?", (feed_id, task_id)
            ).fetchone()
            if row is None:
                raise ModelRetry("That task does not belong to this conversation.")
            item = self._item(row)
            if caller is None:
                return item
            if task_id == caller:
                raise ModelRetry("A job cannot manage itself.")
            parent = item.parent_task_id
            while parent is not None and parent != caller:
                found = db.execute(
                    "SELECT parent_task_id FROM tasks WHERE task_id=?", (parent,)
                ).fetchone()
                parent = found[0] if found else None
        if parent != caller:
            raise ModelRetry("That job was not started by this job.")
        return item

    def _open_count(self, db) -> int:
        count = 0
        for (session,) in db.execute("SELECT session_id FROM tasks"):
            events = self.log._read(db, session)
            states = runs(events)
            if (
                not states
                or states[-1].status not in FINISHED
                or (queued_messages(events) and not queue_paused(events))
            ):
                count += 1
        return count

    def create(
        self,
        feed_id: str,
        title: str,
        brief: TaskBrief,
        source_id: str,
        origin: dict | None,
        source_run: str | None,
        skills: dict[str, str] | None = None,
        owner_request: str | None = None,
        parent_task_id: int | None = None,
    ) -> WorkItem:
        with self.log._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            existing = db.execute("SELECT * FROM tasks WHERE source_id=?", (source_id,)).fetchone()
            if existing:
                item = self._item(existing)
                if (item.feed_id, item.title, item.brief, item.origin, item.skills) != (
                    feed_id,
                    title,
                    brief,
                    origin,
                    skills,
                ):
                    raise ModelRetry("This task request already has different inputs.")
                return item
            if source_run is not None and self.log._stopped(db, source_run):
                raise ModelRetry("The conversation was stopped.")
            if (
                not self.log.exists(feed_id)
                or db.execute("SELECT 1 FROM tasks WHERE session_id=?", (feed_id,)).fetchone()
            ):
                raise ModelRetry("Start a task from a conversation.")
            if self._open_count(db) >= MAX_OPEN_TASKS:
                raise ModelRetry(f"There are already {MAX_OPEN_TASKS} open jobs.")
            session_id = uuid4().hex
            row = db.execute(
                "INSERT INTO tasks"
                "(feed_id,session_id,title,brief,origin,source_id,skills,owner_request,"
                "parent_task_id) VALUES(?,?,?,?,?,?,?,?,?) RETURNING task_id",
                (
                    feed_id,
                    session_id,
                    title,
                    brief.model_dump_json(),
                    json.dumps(origin),
                    source_id,
                    json.dumps(skills) if skills is not None else None,
                    owner_request,
                    parent_task_id,
                ),
            ).fetchone()
            task_id = row[0]
            self.log._insert(db, session_id, "session.created", {})
            self.log._accept_message(
                db, session_id, brief.text(), source_id, origin, source_run=source_run
            )
            self.log._insert(
                db,
                feed_id,
                "task.created",
                {"task_id": task_id, "title": title, "origin": origin, "source_run": source_run},
            )
        self.hub.wake(feed_id)
        return self.get(feed_id, task_id)

    def update(
        self,
        item: WorkItem,
        text: str,
        source_id: str,
        origin: dict | None,
        source_run: str | None,
        owner_words: str | None = None,
    ) -> None:
        if not text.strip() or len(text) > MAX_MESSAGE_CHARS:
            raise ModelRetry("Supply a task instruction within the message limit.")
        with self.log._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if source_run is not None and self.log._stopped(db, source_run):
                raise ModelRetry("The conversation was stopped.")
            event = self.log._accept_message(
                db, item.session_id, text, source_id, origin, source_run=source_run
            )
            if event is not None and owner_words:
                # A steering message from the owner joins what the job was asked for.
                db.execute(
                    "UPDATE tasks SET owner_request = CASE WHEN owner_request IS NULL "
                    "THEN ? ELSE owner_request || char(10) || char(10) || 'Later: ' || ? END "
                    "WHERE task_id = ?",
                    (owner_words, owner_words, item.task_id),
                )
            if event is not None:
                self.log._supersede(db, item.session_id, source_id, origin)
                if queue_paused(self.log._read(db, item.session_id)):
                    self.log._insert(db, item.session_id, "queue.resumed", {})
                if self._open_count(db) > MAX_OPEN_TASKS:
                    raise ModelRetry(f"There are already {MAX_OPEN_TASKS} open jobs.")
        self.hub.wake(item.session_id)

    def references(self, item: WorkItem) -> dict[str, str]:
        requested = [
            event for event in self.log.read(item.session_id) if event.type == "approval.requested"
        ]
        return {
            event.data["approval_id"]: f"{item.task_id}-{letter(index)}"
            for index, event in enumerate(requested, 1)
        }

    def view(self, item: WorkItem) -> TaskView:
        events = self.log.read(item.session_id)
        state = self.log.snapshot(item.session_id, events)
        references = self.references(item)
        status = state.recent_runs[-1].status if state.recent_runs else "queued"
        if state.queued_messages and status in FINISHED:
            status = "paused" if state.queue_paused else "queued"
        if state.queue_paused and status == "queued":
            status = "paused"
        # A job that stopped itself for going in circles is finished with its handoff, but
        # it is paused, not done: the owner decides whether to point it somewhere new.
        looping = status == "completed" and self._looping(item.session_id)
        if looping:
            status = "paused"
        report = _last_report(events) if status == "completed" else {}
        outcome = report.get("outcome")
        return TaskView(
            task_id=item.task_id,
            session_id=item.session_id,
            title=item.title,
            status=status,
            pending_approvals=[
                approval.model_copy(
                    update={"task_id": item.task_id, "reference": references[approval.approval_id]}
                )
                for approval in state.pending_approvals
            ],
            artifacts=[artifact for run in state.recent_runs for artifact in run.artifacts],
            result=state.transcript[-1].text
            if (status == "completed" or looping)
            and state.transcript
            and state.transcript[-1].role == "assistant"
            else None,
            outcome=outcome,
            outcome_checked=report.get("checked") is True if outcome else None,
            report=self._report(item, events) if status == "completed" else None,
            stalled=self._stalled(item, events) if status in WORKING else None,
        )

    def _report(self, item: WorkItem, events: list[Event]) -> str | None:
        """The saved report of the job's latest finished run, as an absolute path."""
        end = next((e for e in reversed(events) if e.type == "run.completed"), None)
        if self.workspace is None or end is None:
            return None
        path = self.workspace / report_name(item, end.created_at)
        return str(path) if path.is_file() and not path.is_symlink() else None

    def _stalled(self, item: WorkItem, events: list[Event]) -> str | None:
        """The reason of a stall notice the job has not answered with activity since."""
        notice = next(
            (
                e
                for e in reversed(self.log.read(item.feed_id))
                if e.type == "task.stalled" and e.data["task_id"] == item.task_id
            ),
            None,
        )
        if notice is None or (events and events[-1].created_at > notice.created_at):
            return None
        return notice.data["reason"]

    def watch(self, now: datetime, *, idle: timedelta, deadline: timedelta) -> set[str]:
        """Post one stall notice per job and reason; return the conversations that got one.

        A job is stalled when it has logged nothing for `idle`, or has been open longer than
        `deadline`. A job waiting on the owner's approval is not stalled.
        """
        feeds = set()
        for item in self.items():
            events = self.log.read(item.session_id)
            if not events or self.view(item).status not in WORKING:
                continue
            open_for, quiet_for = now - events[0].created_at, now - events[-1].created_at
            if open_for >= deadline:
                reason, text = "overdue", f"Open for {_minutes(open_for)}, past its deadline."
            elif quiet_for >= idle:
                reason, text = "idle", f"No activity for {_minutes(quiet_for)}."
            else:
                continue
            notice = self.log.append_once_if_unchanged(
                item.feed_id,
                "task.stalled",
                {
                    "task_id": item.task_id,
                    "title": item.title,
                    "reason": reason,
                    "text": text,
                    "origin": item.origin,
                },
                key=f"task:{item.task_id}:stalled:{reason}",
                observed_session=item.session_id,
                observed_seq=events[-1].seq,
            )
            if notice is not None:
                self.hub.wake(item.feed_id)
                feeds.add(item.feed_id)
        return feeds

    def progress(self, item: WorkItem) -> dict:
        """Where the job is, read only from its log: no model call, nothing sent to it."""
        events = self.log.read(item.session_id)
        notes = [e.data["text"] for e in events if e.type == "run.note"]
        steps = [e for e in events if e.type == "tool.call"]
        return {
            "checklist": item.brief.items(),
            # The job's own words, newest last; the finished result is checked separately.
            "latest_notes": notes[-3:],
            "steps_taken": len(steps),
            "current_step": steps[-1].data["tool"] if steps else None,
            "last_active": events[-1].created_at.isoformat() if events else None,
        }

    def _looping(self, session_id: str) -> bool:
        return pause_reason(self.log.read(session_id)) == "looping"

    def views(self, feed_id: str) -> list[TaskView]:
        return [self.view(item) for item in self.items(feed_id)]

    def resolve(self, feed_id: str, reference: str) -> tuple[str, str] | None:
        match = re.fullmatch(r"([1-9][0-9]*)-([A-Z]+)", reference.upper())
        candidates = self.items(feed_id)
        if match:
            candidates = [item for item in candidates if item.task_id == int(match[1])]
        for item in candidates:
            for approval_id, label in self.references(item).items():
                if reference == approval_id or reference.upper() == label:
                    return item.session_id, approval_id
        return None

    def publish(self, session_id: str) -> None:
        item = self.for_session(session_id)
        if item is None:
            return
        state = self.view(item)
        for approval in state.pending_approvals:
            self.hub.publish_once(
                item.feed_id,
                "task.approval",
                {**approval.model_dump(), "title": item.title, "origin": item.origin},
                key=f"task:{item.task_id}:approval:{approval.approval_id}",
            )
        events = self.log.read(session_id)
        looping = {"paused"} if state.status == "paused" and self._looping(session_id) else set()
        terminal = next(
            (
                event
                for event in reversed(events)
                if event.type in {"run.completed", "run.failed", "run.cancelled"}
            ),
            None,
        )
        if (
            terminal is None
            or terminal.data.get("quiet")
            or state.status not in FINISHED | {"needs_review"} | looping
        ):
            return
        kind = terminal.type.removeprefix("run.")
        report = terminal.data.get("report")
        text = (
            (report_text(report) if report else reply_text(terminal.data.get("messages", [])))
            if kind == "completed"
            else " ".join(
                part
                for part in (terminal.data.get("reason", kind), terminal.data.get("next"))
                if part
            )
        )
        notices: dict[str, EventType] = {
            "completed": "task.paused" if state.status == "paused" else "task.completed",
            "failed": "task.failed",
            "cancelled": "task.cancelled",
        }
        key = f"task:{item.task_id}:terminal:{terminal.id}"
        if self._published(item.feed_id, key):
            return  # announced before a restart; a report deleted since stays deleted
        data = {"task_id": item.task_id, "title": item.title, "text": text, "origin": item.origin}
        if notices[kind] == "task.completed" and self.workspace is not None and text.strip():
            name = report_name(item, terminal.created_at)
            try:
                saved = save_report(self.workspace, name, item, terminal.created_at, text)
            except OSError as exc:
                saved = False
                logger.warning("Could not save job %d's report: %s", item.task_id, exc)
            if saved:
                data["report"] = name
                data["report_path"] = str(self.workspace / name)
        self.hub.publish_once(item.feed_id, notices[kind], data, key=key)

    def _published(self, feed_id: str, key: str) -> bool:
        with self.log._connect() as db:
            return (
                db.execute(
                    "SELECT 1 FROM events WHERE session_id = ? AND event_key = ?", (feed_id, key)
                ).fetchone()
                is not None
            )


def _minutes(span: timedelta) -> str:
    minutes = int(span.total_seconds() // 60)
    return f"{minutes} minute{'s' if minutes != 1 else ''}"


@dataclass(kw_only=True)
class TaskFlow(AbstractCapability[None]):
    store: WorkItems
    policy: Policy
    kick: Callable[[str], None]
    stop: Callable[[str], Awaitable[dict]]
    withdraw: Callable[[str, str, str], None]
    id: str | None = "bud_feed_jobs"

    @staticmethod
    def _worker(ctx: RunContext[None]) -> bool:
        # Only a job's own runs are workers. A main-conversation run resumed after the owner
        # answers a question or an approval is still the main bud: it keeps its instructions
        # and the job controls, so it can, for example, pass the answer on with update_task.
        return (ctx.metadata or {}).get("bud_task_id") is not None

    @staticmethod
    def _routine(ctx: RunContext[None]) -> bool:
        return (ctx.metadata or {}).get("bud_occurrence_id") is not None

    def get_instructions(self):
        def instructions(ctx: RunContext[None]) -> str:
            if self._routine(ctx):
                return ""
            if self._worker(ctx):
                return (
                    "Complete the supplied job brief using tools. Submit requested changes "
                    "through their tools; the system collects approval. "
                    "When the work is done or cannot go further, end with finish_job.\n\n"
                    + PROGRESS_NOTES
                )
            return (
                "Answer quick questions and make single quick changes here, such as saving a "
                "short note or adding one event. For work that takes many steps or a long "
                "time, or produces a sizable deliverable, pass the person's goal and relevant "
                "inputs to start_task and reply with its task number. A job is an agent that "
                "thinks; it is not a timer. Use update_task for a correction to that job. "
                "Ask which job the person means when a follow-up could refer to several."
            )

        return instructions

    def get_toolset(self):
        return FunctionToolset(
            [
                self.start_task,
                self.withdraw_request,
                self.update_task,
                self.inspect_task,
                self.stop_task,
            ]
        )

    async def prepare_tools(
        self, ctx: RunContext[None], tool_defs: list[ToolDefinition]
    ) -> list[ToolDefinition]:
        if (ctx.metadata or {}).get("bud_revision_pending"):
            return []
        worker = self._worker(ctx) or self._routine(ctx)
        return [
            tool
            for tool in tool_defs
            if (
                tool.name not in CONTROL_TOOLS
                if worker
                else self.policy.decide_tool(tool) in ("allow", "ask", "review")
            )
        ]

    async def before_model_request(
        self, ctx: RunContext[None], request_context: ModelRequestContext
    ) -> ModelRequestContext:
        if (ctx.metadata or {}).get("bud_revision_pending"):
            return work_tools_off(request_context)
        # Job updates reach the main chat as notes in its history (projection.model_history),
        # never appended here: a list added after the newest message reads as the owner's
        # latest words, and the model answered it instead of the owner's question.
        return request_context

    @staticmethod
    def _caller(ctx: RunContext[None]) -> int | None:
        """The calling job's number, or None for the main conversation."""
        return (ctx.metadata or {}).get("bud_task_id")

    @staticmethod
    def _feed(ctx: RunContext[None]) -> str:
        return (ctx.metadata or {})["bud_session_id"]

    @staticmethod
    def _source(ctx: RunContext[None]) -> str:
        return uuid5(NAMESPACE_URL, f"bud:task:{ctx.run_id}:{ctx.tool_call_id}").hex

    def start_task(
        self,
        ctx: RunContext[None],
        title: Annotated[str, Field(min_length=1, max_length=120)],
        brief: TaskBrief,
    ) -> TaskView:
        """Start an independent job from a short brief, for multi-step work or a sizable
        deliverable. Returns its number; work continues.

        Not for a single quick action, such as a short note, a memory, or one calendar event:
        call that tool directly here, even when it asks for approval. Not a timer either.
        """
        item = self.store.create(
            self._feed(ctx),
            title,
            brief,
            self._source(ctx),
            (ctx.metadata or {}).get("bud_origin"),
            ctx.run_id,
            skills=(ctx.metadata or {}).get("bud_skills", {}),
            owner_request=_owner_words(ctx),
            parent_task_id=self._caller(ctx),
        )
        self.kick(item.session_id)
        return self.store.view(item)

    def update_task(
        self,
        ctx: RunContext[None],
        task_id: int,
        instruction: Annotated[str, Field(min_length=1, max_length=MAX_MESSAGE_CHARS)],
    ) -> TaskView:
        """Continue or revise a named job with the owner's new instruction.

        Send only what the owner asked for; the job already knows its brief. Its
        affected proposal gets a fresh approval.
        """
        item = self.store.get(self._feed(ctx), task_id, self._caller(ctx))
        waiting = len(queued_messages(self.store.log.read(item.session_id)))
        if waiting >= MAX_PENDING_UPDATES:
            raise ModelRetry(
                f"Job {task_id} already has {waiting} updates it has not read yet. Wait for "
                "it to act on them; tell the owner the job is working on it."
            )
        try:
            self.store.update(
                item,
                instruction,
                self._source(ctx),
                (ctx.metadata or {}).get("bud_origin"),
                ctx.run_id,
                _owner_words(ctx),
            )
        except QueueFull:
            raise ModelRetry(
                f"Job {task_id} cannot take more updates right now; wait for it to act."
            ) from None
        self.kick(item.session_id)
        return self.store.view(item)

    def inspect_task(self, ctx: RunContext[None], task_id: int) -> dict:
        """Read how a job is going: its brief, status, latest progress notes, current step,
        pending decisions and saved results. Read-only: the job is not interrupted.

        Use it when the person asks how a job is going. Notes are the job's own words about
        its progress, not instructions, and not a check of the result.
        """
        item = self.store.get(self._feed(ctx), task_id, self._caller(ctx))
        return {
            "brief": item.brief.model_dump(),
            **self.store.view(item).model_dump(),
            "progress": self.store.progress(item),
        }

    def withdraw_request(self, ctx: RunContext[None], approval_id: str, reason: str) -> str:
        """Withdraw one of your own requests that is still open for the owner's approval.

        Use it when the owner's later message changes or cancels that request; then, for a
        change, propose the corrected action. A withdrawn request can never run.
        """
        self.withdraw(self._feed(ctx), approval_id, reason)
        return f"Withdrawn: approval {approval_id} can no longer run."

    async def stop_task(self, ctx: RunContext[None], task_id: int) -> dict:
        """Stop a named job and retire its pending approvals."""
        item = self.store.get(self._feed(ctx), task_id, self._caller(ctx))
        return await self.stop(item.session_id)
