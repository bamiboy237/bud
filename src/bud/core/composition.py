"""Shared harness and runner composition."""

from __future__ import annotations

from collections.abc import Callable
from pathlib import Path
from typing import Any

from bud.config import Settings
from bud.core.history import conversation_search
from bud.core.hub import Hub
from bud.core.log import EventLog
from bud.core.profiles import Mode, apply_mode
from bud.core.profiles import guidance as mode_guidance
from bud.core.runner import Runner
from bud.gateway import Gateway
from bud.harness.agent import Harness
from bud.harness.learning import Learner
from bud.harness.recall import Recall, embedder
from bud.harness.review import ToolReviewer


def compose_runner(
    hub: Hub,
    gateway: Gateway,
    harness: Harness,
    log: EventLog,
    settings: Settings,
    *,
    approval_mode: Mode,
    recall_path: Path,
    reviewer: ToolReviewer | None = None,
    grants: frozenset[str] | None = None,
    durable: bool = False,
    jobs: bool = True,
    workspace: Path | None = None,
    include_history_search: bool = True,
    mode_holder: dict[str, Mode] | None = None,
    runner_cls: Callable[..., Runner] = Runner,
    allow_unconfigured: bool = False,
) -> Any:
    """Apply approval mode, memory/recall, and build the Runner + Agent via one path."""
    harness.set_reviewer(reviewer)
    if grants is not None:
        harness.policy.grants = grants
    has_reviewer = harness.reviewer is not None
    apply_mode(harness.policy, approval_mode, reviewer=has_reviewer)
    live_mode = mode_holder if mode_holder is not None else {"mode": approval_mode}
    harness.live_instructions.append(
        lambda: mode_guidance(live_mode["mode"], reviewer=harness.reviewer is not None)
    )
    if include_history_search:
        harness.capabilities.append(
            conversation_search(log, deferred=harness.operating_profile.harness.defer_capabilities)
        )
    profile = harness.operating_profile
    learner = (
        Learner(
            harness.memory,
            lambda session_id: gateway.model(
                profile.model.tier,
                f"{session_id}:learn",
                require_tools=True,
                selected=profile.model.model_id,
            ),
            preferences=harness.preferences,
        )
        if harness.memory is not None
        else None
    )
    recall = Recall(
        recall_path,
        embedder=embedder(settings),
        memory=harness.memory,
        workspace=workspace,
    )
    kwargs: dict[str, Any] = {
        "durable": durable,
        "jobs": jobs,
        "learner": learner,
        "recall": recall,
        "workspace": workspace,
        "operating_profile": profile,
    }
    if allow_unconfigured:
        kwargs["allow_unconfigured"] = True
    return runner_cls(hub, gateway, harness, **kwargs)
