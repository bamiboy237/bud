"""Schema-validated declarative UI component catalog for Bud's native Rune frontend."""

from __future__ import annotations

import math
from contextlib import suppress
from typing import Annotated, Any, Literal

from pydantic import BaseModel, BeforeValidator, Field, ValidationError, model_validator
from pydantic_ai import RunContext

from bud.core.events import Event
from bud.workspace import visible_workspace_path

SCHEMA_VERSION = 2
MAX_DEPTH = 4
MAX_NODES = 64
MAX_CHILDREN = 24
MAX_ROWS = 100
MAX_SERIES = 12
MAX_COLS = 8

Tone = Literal["neutral", "accent", "good", "warn", "error"]
SurfaceTarget = Literal["chat", "home", "both"]
_LEGACY_STATES = {
    "active": "working",
    "done": "completed",
    "needs_you": "awaiting_input",
}


def _normalize_lifecycle(value: Any) -> Any:
    if isinstance(value, str):
        return _LEGACY_STATES.get(value, value)
    return value


LifecycleState = Annotated[
    Literal[
        "preparing",
        "working",
        "awaiting_input",
        "awaiting_approval",
        "completed",
        "interrupted",
        "failed",
        "cancelled",
    ],
    BeforeValidator(_normalize_lifecycle),
]
SurfaceStatus = LifecycleState


def _non_blank(value: str, field_name: str) -> str:
    if not value.strip():
        raise ValueError(f"{field_name} must not be blank.")
    return value


def _safe_rel_path(path: str) -> str:
    cleaned = path.strip()
    if (
        len(cleaned.encode()) > 260
        or cleaned.startswith("~")
        or ":" in cleaned
        or not visible_workspace_path(cleaned)
    ):
        raise ValueError("Artifact path must be a relative workspace path.")
    return cleaned


class BadgeNode(BaseModel):
    kind: Literal["badge"] = "badge"
    label: str = Field(min_length=1, max_length=48)
    tone: Tone = "neutral"

    @model_validator(mode="after")
    def _validate(self) -> BadgeNode:
        _non_blank(self.label, "Badge label")
        return self


class MetricNode(BaseModel):
    kind: Literal["metric"] = "metric"
    label: str = Field(min_length=1, max_length=64)
    value: str = Field(min_length=1, max_length=64)
    delta: str | None = Field(default=None, min_length=1, max_length=40)
    tone: Literal["neutral", "good", "warn", "error"] = "neutral"

    @model_validator(mode="after")
    def _validate(self) -> MetricNode:
        _non_blank(self.label, "Metric label")
        _non_blank(self.value, "Metric value")
        return self


class BreakdownItem(BaseModel):
    label: str = Field(min_length=1, max_length=64)
    value: float = Field(ge=0.0)
    tone: Literal["series", "neutral", "accent", "good", "warn", "error"] | None = None

    @model_validator(mode="after")
    def _validate(self) -> BreakdownItem:
        _non_blank(self.label, "Breakdown item label")
        if not math.isfinite(self.value):
            raise ValueError("Breakdown item value must be finite.")
        return self


class BreakdownNode(BaseModel):
    kind: Literal["breakdown"] = "breakdown"
    title: str | None = Field(default=None, min_length=1, max_length=120)
    unit: str | None = Field(default=None, min_length=1, max_length=24)
    items: list[BreakdownItem] = Field(min_length=1, max_length=MAX_SERIES)


class TableNode(BaseModel):
    kind: Literal["table"] = "table"
    columns: list[str] = Field(min_length=1, max_length=MAX_COLS)
    rows: list[list[str]] = Field(default_factory=list, max_length=MAX_ROWS)
    caption: str | None = Field(default=None, min_length=1, max_length=200)

    @model_validator(mode="after")
    def _validate(self) -> TableNode:
        if any(not col.strip() or len(col) > 80 for col in self.columns):
            raise ValueError("Each table column needs 1 to 80 non-blank characters.")
        width = len(self.columns)
        for row in self.rows:
            if len(row) != width:
                raise ValueError("Each table row must match the column count.")
            if any(len(cell) > 240 for cell in row):
                raise ValueError("Table cells are limited to 240 characters.")
        return self


class BarPoint(BaseModel):
    label: str = Field(min_length=1, max_length=48)
    value: float
    tone: Tone | None = None

    @model_validator(mode="after")
    def _validate(self) -> BarPoint:
        _non_blank(self.label, "Bar label")
        if not math.isfinite(self.value):
            raise ValueError("Bar value must be finite.")
        return self


class BarChartNode(BaseModel):
    kind: Literal["bar_chart"] = "bar_chart"
    title: str | None = Field(default=None, min_length=1, max_length=120)
    unit: str | None = Field(default=None, min_length=1, max_length=24)
    bars: list[BarPoint] = Field(min_length=1, max_length=MAX_SERIES)
    sparkline: bool = False


class DiffRow(BaseModel):
    label: str = Field(min_length=1, max_length=48)
    before: str = Field(min_length=1, max_length=120)
    after: str = Field(min_length=1, max_length=120)

    @model_validator(mode="after")
    def _validate(self) -> DiffRow:
        _non_blank(self.label, "Diff label")
        return self


class DiffNode(BaseModel):
    kind: Literal["diff"] = "diff"
    reference: str | None = Field(default=None, min_length=1, max_length=120)
    rows: list[DiffRow] = Field(min_length=1, max_length=MAX_SERIES)
    note: str | None = Field(default=None, min_length=1, max_length=600)


class MarkdownNode(BaseModel):
    kind: Literal["markdown"] = "markdown"
    body: str = Field(min_length=1, max_length=8000)

    @model_validator(mode="after")
    def _validate(self) -> MarkdownNode:
        _non_blank(self.body, "Markdown body")
        return self


class ArtifactNode(BaseModel):
    kind: Literal["artifact"] = "artifact"
    title: str = Field(min_length=1, max_length=120)
    path: str = Field(min_length=1, max_length=260)
    kind_label: str = Field(default="File", min_length=1, max_length=32)
    excerpt: str | None = Field(default=None, min_length=1, max_length=2400)
    language: str | None = Field(default=None, min_length=1, max_length=32)

    @model_validator(mode="after")
    def _validate(self) -> ArtifactNode:
        _non_blank(self.title, "Artifact title")
        self.path = _safe_rel_path(self.path)
        return self


class ChoiceOption(BaseModel):
    id: str = Field(min_length=1, max_length=64, pattern=r"^[a-zA-Z0-9_-]{1,64}$")
    label: str = Field(min_length=1, max_length=120)
    subtitle: str | None = Field(default=None, min_length=1, max_length=160)
    detail: str | None = Field(default=None, min_length=1, max_length=120)
    selected: bool = False
    disabled: bool = False

    @model_validator(mode="after")
    def _validate(self) -> ChoiceOption:
        _non_blank(self.label, "Option label")
        return self


class ChoiceListNode(BaseModel):
    kind: Literal["choice_list"] = "choice_list"
    title: str | None = Field(default=None, min_length=1, max_length=120)
    selection_mode: Literal["single", "multiple"] = "single"
    allow_skip: bool = False
    submit_label: str | None = Field(default=None, min_length=1, max_length=40)
    options: list[ChoiceOption] = Field(min_length=1, max_length=MAX_SERIES)

    @model_validator(mode="after")
    def _validate(self) -> ChoiceListNode:
        ids = [option.id for option in self.options]
        labels = [option.label.strip() for option in self.options]
        if len(set(ids)) != len(ids):
            raise ValueError("Choice option IDs must be unique.")
        if len(set(labels)) != len(labels):
            raise ValueError("Choice option labels must be unique.")
        if self.selection_mode == "single" and sum(1 for o in self.options if o.selected) > 1:
            raise ValueError("Single-choice lists allow at most one pre-selected option.")
        return self


class FileEntry(BaseModel):
    name: str = Field(min_length=1, max_length=120)
    path: str = Field(min_length=1, max_length=260)
    entry_kind: Literal["file", "folder"] = "file"
    size_label: str | None = Field(default=None, min_length=1, max_length=32)
    modified_label: str | None = Field(default=None, min_length=1, max_length=48)
    excerpt: str | None = Field(default=None, min_length=1, max_length=240)

    @model_validator(mode="after")
    def _validate(self) -> FileEntry:
        _non_blank(self.name, "File name")
        self.path = _safe_rel_path(self.path)
        return self


class FileListNode(BaseModel):
    kind: Literal["file_list"] = "file_list"
    title: str | None = Field(default=None, min_length=1, max_length=120)
    items: list[FileEntry] = Field(default_factory=list, max_length=MAX_CHILDREN)


class EventEntry(BaseModel):
    title: str = Field(min_length=1, max_length=120)
    date_month: str = Field(min_length=1, max_length=12)
    date_day: str = Field(min_length=1, max_length=8)
    time_range: str = Field(min_length=1, max_length=64)
    location: str | None = Field(default=None, min_length=1, max_length=120)
    attendees: list[str] = Field(default_factory=list, max_length=8)
    status: Literal["confirmed", "tentative", "free", "busy"] = "confirmed"
    summary: str | None = Field(default=None, min_length=1, max_length=240)

    @model_validator(mode="after")
    def _validate(self) -> EventEntry:
        _non_blank(self.title, "Event title")
        _non_blank(self.time_range, "Event time range")
        if any(not a.strip() or len(a) > 80 for a in self.attendees):
            raise ValueError("Attendee names must be 1 to 80 non-blank characters.")
        return self


class EventListNode(BaseModel):
    kind: Literal["event_list"] = "event_list"
    title: str | None = Field(default=None, min_length=1, max_length=120)
    items: list[EventEntry] = Field(default_factory=list, max_length=MAX_SERIES)


class PhotoEntry(BaseModel):
    title: str = Field(min_length=1, max_length=120)
    path: str = Field(min_length=1, max_length=260)
    caption: str | None = Field(default=None, min_length=1, max_length=160)
    metadata: str | None = Field(default=None, min_length=1, max_length=80)
    selected: bool = False

    @model_validator(mode="after")
    def _validate(self) -> PhotoEntry:
        _non_blank(self.title, "Photo title")
        self.path = _safe_rel_path(self.path)
        return self


class PhotoCollectionNode(BaseModel):
    kind: Literal["photo_collection"] = "photo_collection"
    title: str | None = Field(default=None, min_length=1, max_length=120)
    layout: Literal["grid", "compare"] = "grid"
    items: list[PhotoEntry] = Field(default_factory=list, max_length=MAX_SERIES)


class StatusNoticeNode(BaseModel):
    kind: Literal["status_notice"] = "status_notice"
    state: LifecycleState
    title: str = Field(min_length=1, max_length=120)
    detail: str | None = Field(default=None, min_length=1, max_length=320)
    progress: float | None = Field(default=None, ge=0.0, le=1.0)
    recoverable: bool = False
    retry_prompt: str | None = Field(default=None, min_length=1, max_length=240)

    @model_validator(mode="after")
    def _validate(self) -> StatusNoticeNode:
        _non_blank(self.title, "Status title")
        if self.progress is not None and not math.isfinite(self.progress):
            raise ValueError("Progress must be finite.")
        if self.retry_prompt is not None:
            _non_blank(self.retry_prompt, "Retry prompt")
        return self


class ReceiptNode(BaseModel):
    kind: Literal["receipt"] = "receipt"
    label: str = Field(min_length=1, max_length=140)
    decision: Literal["approved", "denied", "expired"]
    status: Literal["confirmed", "denied", "unknown"]
    decided_at: str | None = Field(default=None, min_length=1, max_length=48)
    detail: str | None = Field(default=None, min_length=1, max_length=240)
    reversible_grant_tool: str | None = Field(
        default=None, min_length=1, max_length=80, pattern=r"^[a-zA-Z0-9_-]{1,80}$"
    )

    @model_validator(mode="after")
    def _validate(self) -> ReceiptNode:
        _non_blank(self.label, "Receipt label")
        return self


class StackNode(BaseModel):
    kind: Literal["stack"] = "stack"
    direction: Literal["vertical", "horizontal"] = "vertical"
    gap: Literal["sm", "md", "lg"] = "md"
    children: list[UiNode] = Field(min_length=1, max_length=MAX_CHILDREN)


class CardNode(BaseModel):
    kind: Literal["card"] = "card"
    title: str | None = Field(default=None, min_length=1, max_length=120)
    subtitle: str | None = Field(default=None, min_length=1, max_length=240)
    tone: Literal["default", "subtle", "accent"] = "default"
    shader_backdrop: bool = False
    children: list[UiNode] = Field(default_factory=list, max_length=MAX_CHILDREN)


UiNode = Annotated[
    StackNode
    | CardNode
    | BadgeNode
    | MetricNode
    | BreakdownNode
    | TableNode
    | BarChartNode
    | DiffNode
    | MarkdownNode
    | ArtifactNode
    | ChoiceListNode
    | FileListNode
    | EventListNode
    | PhotoCollectionNode
    | StatusNoticeNode
    | ReceiptNode,
    Field(discriminator="kind"),
]

StackNode.model_rebuild()
CardNode.model_rebuild()


class SurfacePayload(BaseModel):
    schema_version: Literal[1, 2] = SCHEMA_VERSION
    surface_id: str = Field(min_length=1, max_length=64, pattern=r"^[a-zA-Z0-9_-]{1,64}$")
    surface: SurfaceTarget = "chat"
    title: str = Field(min_length=1, max_length=120)
    status: LifecycleState = "working"
    task_id: int | None = Field(default=None, ge=1, le=2**63 - 1)
    approval_id: str | None = Field(
        default=None, min_length=1, max_length=128, pattern=r"^[a-zA-Z0-9_-]{1,128}$"
    )
    summary: str | None = Field(default=None, min_length=1, max_length=240)
    error: str | None = Field(default=None, min_length=1, max_length=400)
    progress: float | None = Field(default=None, ge=0.0, le=1.0)
    updated_at: str | None = Field(default=None, min_length=1, max_length=64)
    root: UiNode

    @model_validator(mode="after")
    def _check_bounds(self) -> SurfacePayload:
        _non_blank(self.title, "Surface title")
        if self.progress is not None and not math.isfinite(self.progress):
            raise ValueError("Surface progress must be finite.")
        pending: list[tuple[UiNode, int]] = [(self.root, 1)]
        count = 0
        while pending:
            node, depth = pending.pop()
            if depth > MAX_DEPTH:
                raise ValueError(f"Component tree exceeds maximum depth of {MAX_DEPTH}.")
            count += 1
            if count > MAX_NODES:
                raise ValueError(f"Component tree exceeds maximum of {MAX_NODES} nodes.")
            if isinstance(node, (StackNode, CardNode)):
                for child in node.children:
                    pending.append((child, depth + 1))
        return self


def extract_surfaces(
    events: list[Event],
    *,
    hidden_runs: set[str] | None = None,
    surface_filter: set[str] | None = None,
) -> list[dict[str, Any]]:
    """Fold stored present_ui tool calls into deduplicated validated surface records."""
    by_id: dict[str, dict[str, Any]] = {}
    # The log records tool.call before argument validation and policy checks finish.
    rejected = {
        (event.data.get("run_id"), event.data.get("call_id"))
        for event in events
        if event.type == "tool.result"
        and event.data.get("tool") == "present_ui"
        and event.data.get("outcome") != "success"
    }
    for event in events:
        etype = event.type
        data = event.data
        run_id = data.get("run_id")
        if etype in ("run.failed", "run.cancelled") and run_id:
            terminal = (
                "failed"
                if etype == "run.failed"
                else ("interrupted" if data.get("uncertain_tools") else "cancelled")
            )
            reason = data.get("reason") or data.get("error")
            for record in by_id.values():
                if record.get("run_id") == run_id and record.get("status") in (
                    "preparing",
                    "working",
                ):
                    record["status"] = terminal
                    if isinstance(reason, str) and reason.strip() and not record.get("error"):
                        record["error"] = reason.strip()[:400]
            continue
        if etype != "tool.call" or data.get("tool") != "present_ui":
            continue
        if hidden_runs and run_id in hidden_runs:
            continue
        if (run_id, data.get("call_id")) in rejected:
            continue
        args = data.get("args") or {}
        raw = args.get("payload") if isinstance(args, dict) and "payload" in args else args
        with suppress(ValidationError, ValueError, TypeError):
            validated = SurfacePayload.model_validate(raw)
            record = validated.model_dump()
            prev = by_id.get(validated.surface_id)
            record["seq"] = event.seq
            record["created_seq"] = prev["created_seq"] if prev else event.seq
            record["revision"] = (prev["revision"] + 1) if prev else 1
            if isinstance(run_id, str) and run_id:
                record["run_id"] = run_id
            by_id[validated.surface_id] = record
    items = [{k: v for k, v in record.items() if k != "run_id"} for record in by_id.values()]
    if surface_filter is not None:
        return [item for item in items if item["surface"] in surface_filter]
    return items


def present_ui(ctx: RunContext[None], payload: SurfacePayload) -> str:
    """Present a persistent, structured native UI component in Bud instead of markdown walls.

    Supports reusable personal-assistant primitives (choice lists, workspace files, calendar
    events, photo collections, status notices, receipts, diffs, tables, and workspace artifacts)
    across the 8-state work lifecycle (`preparing`, `working`, `awaiting_input`,
    `awaiting_approval`, `completed`, `interrupted`, `failed`, `cancelled`). Reusing the same
    `surface_id` updates the component cleanly in place across Chat and Home.

    Args:
        payload: Validated surface schema, target (`chat`, `home`, or `both`), status, and tree.
    """
    _ = ctx
    return f"Presented '{payload.title}' on {payload.surface} (id: {payload.surface_id})."
