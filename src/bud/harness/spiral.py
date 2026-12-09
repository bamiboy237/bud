"""Spiral detection backed by `pydantic_ai_harness.DetectLoops`."""

from __future__ import annotations

from collections.abc import Callable, Sequence
from dataclasses import dataclass, replace
from typing import TYPE_CHECKING, Any

from pydantic_ai import RunContext
from pydantic_ai.capabilities import AbstractCapability
from pydantic_ai.messages import (
    InstructionPart,
    ModelMessage,
    ModelRequest,
    SystemPromptPart,
)
from pydantic_ai.models import ModelRequestContext
from pydantic_ai_harness import DetectLoops
from pydantic_ai_harness.detect_loops import DetectedLoop

if TYPE_CHECKING:
    from bud.harness.operating_profile import ExecutionLimitsConfig

LoopReport = Callable[[dict[str, Any]], None]

NUDGE = "bud.spiral.nudge"
PAUSE = "bud.spiral.pause"


@dataclass(frozen=True)
class SpiralConfig:
    enabled: bool = True
    repeat_note: int = 3
    cycle_repeats: int = 3
    chant_repeats: int = 3

    @classmethod
    def from_settings(cls) -> SpiralConfig:
        from bud.config import get_settings

        settings = get_settings()
        return cls(
            enabled=settings.loop_detection,
            repeat_note=settings.loop_repeat_note,
            cycle_repeats=settings.loop_cycle_repeats,
            chant_repeats=settings.loop_chant_repeats,
        )

    @classmethod
    def from_profile(cls, limits: ExecutionLimitsConfig) -> SpiralConfig:
        from bud.config import get_settings

        settings = get_settings()
        return cls(
            enabled=(
                settings.loop_detection if limits.spiral_enabled is None else limits.spiral_enabled
            ),
            repeat_note=limits.spiral_repeat_note,
            cycle_repeats=limits.spiral_cycle_repeats,
            chant_repeats=limits.spiral_chant_repeats,
        )


def work_tools_off(request_context: ModelRequestContext) -> ModelRequestContext:
    """Disable work tools while keeping explicit output tools active when required."""
    params = request_context.model_request_parameters
    if params.output_tools and not params.allow_text_output:
        return replace(request_context, model_request_parameters=replace(params, function_tools=[]))
    return replace(
        request_context,
        model_settings=(request_context.model_settings or {}) | {"tool_choice": "none"},
    )


def marks(messages: Sequence[ModelMessage]) -> list[dict[str, Any]]:
    return [
        part.metadata
        for message in messages
        if isinstance(message, ModelRequest)
        for part in message.parts
        if isinstance(part, SystemPromptPart)
        and isinstance(part.metadata, dict)
        and part.metadata.get("origin") in (NUDGE, PAUSE)
    ]


def paused_in(messages: Sequence[ModelMessage]) -> dict[str, Any] | None:
    return next((mark for mark in marks(messages) if mark["origin"] == PAUSE), None)


def escalate(
    ctx: RunContext[None],
    report: LoopReport,
    kind: str,
    detail: str,
) -> bool:
    """Escalate once from nudge to pause and return whether the run is now paused."""
    ladder = marks([m for m in ctx.messages if m.run_id == ctx.run_id])
    if any(mark["origin"] == PAUSE for mark in ladder):
        return False
    if not ladder:
        ctx.enqueue(
            SystemPromptPart(
                f"Self-check: {detail}",
                metadata={"origin": NUDGE, "kind": kind, "detail": detail},
            )
        )
        return False
    ctx.enqueue(
        SystemPromptPart(
            f"Still going in circles: {detail} Work tools are now off.",
            metadata={"origin": PAUSE, "kind": kind, "detail": detail},
        )
    )
    report({"run_id": ctx.run_id, "kind": kind, "detail": detail})
    return True


def loop_detector(config: SpiralConfig, report: LoopReport) -> DetectLoops[None]:
    def on_loop(ctx: RunContext[None], loop: DetectedLoop) -> None:
        escalate(ctx, report, loop.pattern, loop.message)

    return DetectLoops(
        window=max(10, config.repeat_note, 2 * config.cycle_repeats),
        repeated_call_threshold=None,
        repeated_result_threshold=config.repeat_note,
        alternating_calls_threshold=config.cycle_repeats,
        repeated_text_threshold=config.chant_repeats,
        action=on_loop,
    )


JOB_HANDOFF = (
    "This job is paused because it was going in circles, and its work tools are now off. "
    "End it with finish_job: outcome not_delivered or partly_delivered; summary says what "
    "you confirmed; missing says what keeps blocking you, why, and what to try next. Do not "
    "claim anything succeeded that you did not confirm."
)

HANDOFF = (
    "This run is paused because it was going in circles, and tools are now off. Reply to the "
    "owner with a short handoff in exactly three labeled parts, in plain text with no "
    "preamble:\nDone: what you have confirmed so far.\nStuck on: what keeps blocking you and "
    "why.\nNext step: what you or the owner should try next.\nBe specific and honest; do not "
    "claim anything succeeded that you did not confirm."
)


@dataclass(kw_only=True)
class SpiralGuard(AbstractCapability[None]):
    """Turns work tools off once a run has escalated to PAUSE."""

    config: SpiralConfig
    id: str | None = "bud_spiral_guard"

    async def before_model_request(
        self, ctx: RunContext[None], request_context: ModelRequestContext
    ) -> ModelRequestContext:
        if not self.config.enabled:
            return request_context
        messages = [m for m in request_context.messages if m.run_id == ctx.run_id]
        if paused_in(messages) is not None:
            return self._tools_off(request_context)
        return request_context

    @staticmethod
    def _tools_off(request_context: ModelRequestContext) -> ModelRequestContext:
        params = request_context.model_request_parameters
        report = bool(params.output_tools) and not params.allow_text_output
        if params.instruction_parts is not None:
            note = InstructionPart(content=JOB_HANDOFF if report else HANDOFF, dynamic=True)
            params = replace(
                params, instruction_parts=InstructionPart.sorted([*params.instruction_parts, note])
            )
        return work_tools_off(replace(request_context, model_request_parameters=params))
