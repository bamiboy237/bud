import asyncio
from datetime import UTC, datetime, timedelta

import pytest
from pydantic_ai.messages import ModelResponse, ToolCallPart
from pydantic_ai.models.function import AgentInfo

from bud.core.projection import RoutineBudget
from bud.core.runner import ApprovalExpired
from bud.gateway.ledger import LedgerEntry
from tests.runner_support import create_note, reply, running_bud


async def test_routine_approval_expiry_rejects_late_decide_and_sweeps(tmp_path):
    clock = [datetime(2026, 11, 6, 12, 0, tzinfo=UTC)]

    def respond(messages, info):
        if any(getattr(p, "part_kind", None) == "tool-return" for m in messages for p in m.parts):
            return reply("Skipped expired action.")
        return create_note("Routine draft")

    async with running_bud(tmp_path, respond, jobs=True) as bud:
        bud.runner.harness.clock = lambda: clock[0]
        bud.log.append("owner", "session.created")
        routine = bud.runner.create_routine(
            feed_id="owner",
            title="Draft Routine",
            skill="attention-briefing",
            prompt="Create note.txt.",
            cron="0 * * * *",
            approval_expiry_seconds=60,
        )
        occ = bud.runner.run_routine_now(routine.routine_id, trigger_id="exp-1")
        await bud.settle()

        snap = bud.runner.snapshot("owner")
        assert len(snap.pending_approvals) == 1
        approval = snap.pending_approvals[0]
        assert approval.reference == "R1-A"
        assert approval.expires_at is not None

        # Advance past expiry: late decide must fail and never execute the write.
        clock[0] = datetime(2026, 11, 6, 12, 2, tzinfo=UTC)
        with pytest.raises(ApprovalExpired):
            bud.runner.decide("owner", approval.approval_id, True)
        await bud.settle()
        assert not (bud.root / "note.txt").exists()
        assert bud.runner.snapshot("owner").pending_approvals == []
        assert bud.runner.routines is not None
        assert bud.runner.routines.occurrence(occ.occurrence_id).execution_status == "completed"

        # Test periodic sweep expiry without calling decide().
        occ2 = bud.runner.run_routine_now(routine.routine_id, trigger_id="exp-2")
        await bud.settle()
        assert len(bud.runner.snapshot("owner").pending_approvals) == 1
        clock[0] = datetime(2026, 11, 6, 12, 5, tzinfo=UTC)
        expired = bud.runner.expire_approvals(clock[0])
        assert len(expired) == 1
        await bud.settle()
        assert not (bud.root / "note.txt").exists()
        assert bud.runner.routines.occurrence(occ2.occurrence_id).execution_status == "completed"


async def test_routine_budget_limits_requests_and_usd(tmp_path):
    def looping_reads(messages, info: AgentInfo):
        return ModelResponse(
            parts=[ToolCallPart("list_directory", {}, tool_call_id=f"ls-{len(messages)}")]
        )

    async with running_bud(tmp_path, looping_reads, jobs=True) as bud:
        bud.log.append("owner", "session.created")
        routine = bud.runner.create_routine(
            feed_id="owner",
            title="Capped Requests",
            skill="attention-briefing",
            prompt="List files.",
            cron="0 9 * * *",
            budget=RoutineBudget(max_requests=1),
        )
        occ = bud.runner.run_routine_now(routine.routine_id, trigger_id="req-cap")
        await bud.settle()
        assert bud.runner.routines is not None
        finished = bud.runner.routines.occurrence(occ.occurrence_id)
        assert finished.execution_status == "failed"

        # Also verify USD budget cap enforced before model call.
        usd_routine = bud.runner.create_routine(
            feed_id="owner",
            title="USD Capped",
            skill="attention-briefing",
            prompt="Briefing.",
            cron="0 9 * * *",
            budget=RoutineBudget(max_usd=0.05),
        )
        occ_usd = bud.runner.routines.claim_manual_occurrence(
            usd_routine.routine_id, trigger_id="usd-cap"
        )[0]
        bud.runner.gateway.ledger.record(
            LedgerEntry(
                model="openai:scripted",
                status="ok",
                latency_ms=10.0,
                session_id=occ_usd.session_id,
                cost_usd=0.06,
            )
        )
        bud.runner._dispatch_routine_occurrence(usd_routine, occ_usd)
        await bud.settle()
        failed_usd = bud.runner.routines.occurrence(occ_usd.occurrence_id)
        assert failed_usd.execution_status == "failed"
        assert "USD budget" in (failed_usd.error or "")


async def test_routine_budget_deadline_minutes_enforced(tmp_path):
    async def slow_read() -> str:
        await asyncio.sleep(0.5)
        return "too late"

    def model_fn(messages, info):
        parts = [p for m in messages for p in m.parts]
        if any(getattr(p, "tool_name", None) == "slow_read" for p in parts):
            return reply("Done.")
        return ModelResponse(parts=[ToolCallPart("slow_read", {}, tool_call_id="slow-1")])

    clock = [datetime(2026, 11, 6, 12, 0, tzinfo=UTC)]
    async with running_bud(
        tmp_path,
        model_fn,
        jobs=True,
        extra_tools=[slow_read],
        extra_policy={"slow_read": "allow"},
    ) as bud:
        bud.runner.harness.clock = lambda: clock[0]
        bud.log.append("owner", "session.created")

        # 1. Wall-clock asyncio.timeout in _execute enforces deadline_minutes.
        wall_routine = bud.runner.create_routine(
            feed_id="owner",
            title="Wall Deadline",
            skill="attention-briefing",
            prompt="Run slow read.",
            cron="0 9 * * *",
            budget=RoutineBudget(deadline_minutes=0.001),
        )
        occ_wall = bud.runner.run_routine_now(wall_routine.routine_id, trigger_id="wall-dl")
        await bud.settle()
        assert bud.runner.routines is not None
        failed_wall = bud.runner.routines.occurrence(occ_wall.occurrence_id)
        assert failed_wall.execution_status == "failed"
        assert "deadline" in (failed_wall.error or "").lower()

        # 2. Clock-based deadline check in tick_routines catches overdue running occurrences.
        tick_routine = bud.runner.create_routine(
            feed_id="owner",
            title="Tick Deadline",
            skill="attention-briefing",
            prompt="Run long task.",
            cron="0 9 * * *",
            budget=RoutineBudget(deadline_minutes=5),
        )
        occ_tick, _ = bud.runner.routines.claim_manual_occurrence(
            tick_routine.routine_id, now=clock[0], trigger_id="tick-dl"
        )
        assert occ_tick.run_id is not None
        bud.log.append(
            occ_tick.session_id, "run.queued", {"run_id": occ_tick.run_id, "trigger": "routine"}
        )
        bud.log.append(
            occ_tick.session_id, "run.started", {"run_id": occ_tick.run_id, "trigger": "routine"}
        )
        bud.runner.routines.sync_execution(occ_tick.session_id, "running")

        clock[0] = clock[0] + timedelta(minutes=6)
        bud.runner.tick_routines(clock[0])
        failed_tick = bud.runner.routines.occurrence(occ_tick.occurrence_id)
        assert failed_tick.execution_status == "failed"
        assert "deadline" in (failed_tick.error or "").lower()
        # Deadline timeout on an occurrence leaves the routine schedule active.
        assert bud.runner.routines.get(tick_routine.routine_id).status == "active"
