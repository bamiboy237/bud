"""Schema-validated declarative UI component catalog for Bud's native Rune frontend."""

from __future__ import annotations

import math
from contextlib import suppress
from pathlib import PurePosixPath
from typing import Annotated, Any, Literal

from pydantic import BaseModel, Field, ValidationError, model_validator
from pydantic_ai import RunContext

MAX_DEPTH = 4
MAX_NODES = 64
MAX_CHILDREN = 24
MAX_ROWS = 100
MAX_SERIES = 12
MAX_COLS = 8

Tone = Literal["neutral", "accent", "good", "warn", "error"]
SurfaceTarget = Literal["chat", "home", "both"]
SurfaceStatus = Literal["active", "done", "needs_you"]


def _non_blank(value: str, field_name: str) -> str:
    if not value.strip():
        raise ValueError(f"{field_name} must not be blank.")
    return value


def _safe_rel_path(path: str) -> str:
    cleaned = path.strip()
    if (
        not cleaned
        or len(cleaned) > 260
        or cleaned.startswith("/")
        or "\\" in cleaned
        or "://" in cleaned
        or any(ord(ch) < 32 for ch in cleaned)
    ):
        raise ValueError("Artifact path must be a relative workspace path.")
    posix = PurePosixPath(cleaned)
    if posix.is_absolute() or ".." in posix.parts:
        raise ValueError("Artifact path cannot escape the workspace.")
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
    | ArtifactNode,
    Field(discriminator="kind"),
]

StackNode.model_rebuild()
CardNode.model_rebuild()


class SurfacePayload(BaseModel):
    surface_id: str = Field(min_length=1, max_length=64, pattern=r"^[a-zA-Z0-9_-]{1,64}$")
    surface: SurfaceTarget = "chat"
    title: str = Field(min_length=1, max_length=120)
    status: SurfaceStatus = "active"
    root: UiNode

    @model_validator(mode="after")
    def _check_bounds(self) -> SurfacePayload:
        _non_blank(self.title, "Surface title")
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
    events: list[Any],
    *,
    hidden_runs: set[str] | None = None,
    surface_filter: set[str] | None = None,
) -> list[dict[str, Any]]:
    """Fold stored present_ui tool calls into deduplicated validated surface records."""
    by_id: dict[str, dict[str, Any]] = {}
    for event in events:
        if getattr(event, "type", None) != "tool.call":
            continue
        data = event.data
        if data.get("tool") != "present_ui":
            continue
        if hidden_runs and data.get("run_id") in hidden_runs:
            continue
        args = data.get("args") or {}
        raw = args.get("payload") if isinstance(args, dict) and "payload" in args else args
        with suppress(ValidationError, ValueError, TypeError):
            validated = SurfacePayload.model_validate(raw)
            record = validated.model_dump()
            record["seq"] = event.seq
            by_id[validated.surface_id] = record
    items = list(by_id.values())
    if surface_filter is not None:
        return [item for item in items if item["surface"] in surface_filter]
    return items


def present_ui(ctx: RunContext[None], payload: SurfacePayload) -> str:
    """Present a structured native UI surface in Bud instead of raw markdown tables or ASCII.

    Use this for concise metrics, cost/usage breakdowns, structured comparisons (tables or diffs),
    compact charts, or workspace artifact cards that benefit from visual hierarchy or persistence
    on Home. Reusing the same `surface_id` updates the existing card cleanly in place.

    Args:
        payload: Validated surface title, target (`chat`, `home`, or `both`), status, and node tree.
    """
    _ = ctx
    return f"Presented '{payload.title}' on {payload.surface} (id: {payload.surface_id})."
