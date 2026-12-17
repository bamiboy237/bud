"""Consolidated tests for runtime speed optimizations and A1-A4 / B5-B10 invariants."""

from __future__ import annotations

import asyncio
import json
import os
import socket
import subprocess
import sys
import time
from dataclasses import replace
from datetime import UTC, datetime, timedelta
from decimal import Decimal
from pathlib import Path
from typing import Any, cast
from unittest.mock import Mock

import pytest
from pydantic_ai import Agent, RunContext, Tool, ToolReturn
from pydantic_ai.embeddings import Embedder
from pydantic_ai.exceptions import ModelHTTPError
from pydantic_ai.messages import (
    BinaryContent,
    ModelMessage,
    ModelRequest,
    ModelResponse,
    TextContent,
    TextPart,
    ToolCallPart,
    ToolReturnPart,
    UserContent,
    UserPromptPart,
)
from pydantic_ai.models import ModelRequestContext, ModelRequestParameters
from pydantic_ai.models.function import AgentInfo, FunctionModel
from pydantic_ai.models.test import TestModel
from pydantic_ai.toolsets import FunctionToolset
from pydantic_ai.usage import RequestUsage, RunUsage
from pydantic_ai_harness.compaction import DeduplicateFileReads
from pydantic_ai_harness.spend import SpendLimitExceeded

from bud import browser, shell, web
from bud.config import Settings
from bud.core.background import Background
from bud.core.hub import Hub
from bud.core.log import EventLog
from bud.core.projection import RoutineBudget
from bud.core.routines import RoutineStore
from bud.core.runner import BudgetExceededError, RoutineBudgetGuard, Runner, recent_lessons_note
from bud.gateway.attachments import ATTACHMENT_SHA256, attachment_prompt, render_attachments
from bud.gateway.ledger import Ledger, LedgerEntry
from bud.gateway.ratelimit import KeyRateLimiter, key_fingerprint, retry_after_seconds
from bud.gateway.registry import ModelSpec, Registry
from bud.gateway.router import Gateway
from bud.gateway.spend import SqliteSpendStore, build_spend_limits
from bud.gateway.tracked import TrackedModel
from bud.harness.actions import ActionGateway, Policy
from bud.harness.agent import Harness
from bud.harness.context import BackgroundCompaction, file_read_key
from bud.harness.learning import Learner
from bud.harness.memory import build_memory
from bud.harness.preferences import PreferenceStore
from bud.harness.recall import Recall
from bud.harness.results import SqliteResultStore
from bud.harness.taint import owner_text
from bud.shell import OUTPUT_CHARS
from bud.shell import run as run_shell
from bud.workspace import _MAX_BYTES, _revision
from bud.workspace import build_tools as build_workspace_tools
from tests.runner_support import reply, running_bud, scripted_model
from tests.test_gateway import api_spec


def _approved_ctx(approval_id: str = "approval-1") -> RunContext[None]:
    return RunContext(
        deps=None,
        model=TestModel(),
        usage=RunUsage(),
        tool_call_approved=True,
        tool_call_metadata={"approval_id": approval_id},
    )


async def test_runtime_cli_sqlite_wal_and_indexes(tmp_path: Path):
    # 1. `bud --help` keeps heavy server/SDK modules unimported.
    probe = """
import contextlib, io, json, sys
from bud import cli
with contextlib.redirect_stdout(io.StringIO()):
    try:
        cli.main(["--help"])
    except SystemExit as exc:
        code = exc.code
heavy = sorted(
    m for m in ("uvicorn", "fastapi", "openai", "dbos", "pydantic_ai", "httpx")
    if m in sys.modules
)
print(json.dumps({"code": code, "heavy": heavy}))
"""
    res = subprocess.run([sys.executable, "-c", probe], capture_output=True, text=True, check=True)
    data = json.loads(res.stdout.strip())
    assert data["code"] == 0 and data["heavy"] == []

    # 2. EventLog uses WAL + synchronous=NORMAL + reused connections + run.queued partial index.
    log = EventLog(tmp_path / "events.db")
    try:
        with log._connect() as db:
            assert str(db.execute("PRAGMA journal_mode").fetchone()[0]).lower() == "wal"
            assert db.execute("PRAGMA synchronous").fetchone()[0] == 1
        log.append("s1", "run.queued", {"run_id": "r1"})
        ev = log.append("s1", "run.started", {"run_id": "r1"})
        assert ev.data["run_id"] == "r1"
        with log._connect() as db:
            plan = db.execute(
                "EXPLAIN QUERY PLAN SELECT 1 FROM events "
                "WHERE session_id=? AND type='run.queued' AND json_extract(data, '$.run_id')=?",
                ("s1", "r1"),
            ).fetchall()
        assert "events_queued_by_run" in " ".join(str(row) for row in plan)
    finally:
        log.close()

    # 3. Remaining SQLite stores (A3) share WAL + synchronous=NORMAL + single reused connection.
    results = SqliteResultStore(tmp_path / "results.db", retention=timedelta(hours=1))
    spend = SqliteSpendStore(tmp_path / "spend.db")
    ledger = Ledger(tmp_path / "ledger.db")
    ws = tmp_path / "ws"
    ws.mkdir()
    bg = Background(tmp_path / "bg.db", ws, None)
    try:
        for store in (results, spend, ledger):
            with store._connect() as db:
                assert str(db.execute("PRAGMA journal_mode").fetchone()[0]).lower() == "wal"
                assert db.execute("PRAGMA synchronous").fetchone()[0] == 1
            with store._connect() as db_again:
                assert len(store._conns) == 1 and db_again is store._conns[0]
        with bg._db() as db:
            assert str(db.execute("PRAGMA journal_mode").fetchone()[0]).lower() == "wal"
            assert db.execute("PRAGMA synchronous").fetchone()[0] == 1
        assert len(bg._conns) == 1
        ledger.record(LedgerEntry(model="m1", status="ok", latency_ms=10.0, session_id="s1"))
        assert ledger.session_profile("s1") == (1, 0.01)
    finally:
        results.close()
        spend.close()
        ledger.close()
        await bg.close()


async def test_runtime_durable_handle_parallel_reads_and_cache_prefix(tmp_path: Path):
    # 1. Direct DBOS handle skips 1s polling.
    script = """
import asyncio, sys, time
from pathlib import Path
from dbos import DBOS
from pydantic_ai.messages import ModelResponse, TextPart
from bud.core.hub import Hub
from bud.core.log import EventLog
from bud.core.runner import Runner
from bud.gateway.ledger import Ledger
from bud.gateway.registry import ModelSpec, Registry
from bud.gateway.router import Gateway
from bud.harness.actions import Policy
from bud.harness.agent import Harness
from tests.runner_support import scripted_model

root = Path(sys.argv[1])
log = EventLog(root / "events.db")
spec = ModelSpec(provider="openai", name="scripted", tier="fast", input=0, output=0, cached=0)
reg = Registry(models=[spec])
model = scripted_model(lambda m, i: ModelResponse(parts=[TextPart("Fast durable")]))
gw = Gateway(reg, Ledger(root / "costs.db"), lambda _: model)
harness = Harness(
    [], Policy(tools={}), reg, "Test", state_dir=root, result_path=log.path, read_tools=set()
)
runner = Runner(Hub(log), gw, harness, durable=True, jobs=False, routines=False)
DBOS(config={
    "name": "bud",
    "system_database_url": f"sqlite:///{root / 'runtime.db'}",
    "executor_id": "bud-core",
    "application_version": runner.version,
    "enable_otlp": False,
    "log_level": "WARNING",
})
DBOS.launch()

async def go():
    log.append("s1", "session.created")
    t0 = time.perf_counter()
    runner.start("s1", "Hello", "m1")
    while runner.tasks:
        await asyncio.gather(*list(runner.tasks.values()))
        await asyncio.sleep(0)
    elapsed_ms = (time.perf_counter() - t0) * 1000
    assert runner.snapshot("s1").transcript[-1].text == "Fast durable"
    await runner.stop()
    gw.close()
    log.close()
    DBOS.destroy(workflow_completion_timeout_sec=2)
    print(f"ELAPSED:{elapsed_ms:.2f}")

asyncio.run(go())
"""
    env = dict(os.environ)
    env["PYTHONPATH"] = f"{Path(__file__).resolve().parents[1]}:{env.get('PYTHONPATH', '')}".rstrip(
        ":"
    )
    res = subprocess.run(
        [sys.executable, "-c", script, str(tmp_path / "durable")],
        capture_output=True,
        text=True,
        env=env,
        check=True,
    )
    elapsed_line = [ln for ln in res.stdout.splitlines() if ln.startswith("ELAPSED:")][-1]
    assert float(elapsed_line.split(":")[1]) < 500.0

    # 2. Parallel reads run concurrently while writes serialize on ActionGateway.write_lock.
    active_r = max_r = active_w = max_w = 0

    async def read_item(idx: int) -> str:
        nonlocal active_r, max_r
        active_r += 1
        max_r = max(max_r, active_r)
        try:
            await asyncio.sleep(0.05)
            return f"r:{idx}"
        finally:
            active_r -= 1

    async def write_item(idx: int) -> str:
        nonlocal active_w, max_w
        active_w += 1
        max_w = max(max_w, active_w)
        try:
            await asyncio.sleep(0.03)
            return f"w:{idx}"
        finally:
            active_w -= 1

    model = scripted_model(lambda m, i: ModelResponse(parts=[TextPart("ok")]))
    gate = ActionGateway(
        FunctionToolset([Tool(read_item), Tool(write_item)]),
        policy=Policy(tools={"read_item": "allow", "write_item": "ask"}),
        record=lambda _: None,
    )
    ctx = RunContext(deps=None, model=model, usage=RunUsage())
    tools = await gate.get_tools(ctx)
    approved = replace(ctx, tool_call_approved=True, tool_call_id="c1")
    await asyncio.gather(
        *(gate.call_tool("read_item", {"idx": i}, ctx, tools["read_item"]) for i in range(4)),
        gate.call_tool(
            "write_item", {"idx": 0}, replace(approved, tool_call_id="w1"), tools["write_item"]
        ),
        gate.call_tool(
            "write_item", {"idx": 1}, replace(approved, tool_call_id="w2"), tools["write_item"]
        ),
    )
    assert max_r == 4 and max_w == 1

    # 3. Learned lessons stay out of instructions prefix so prompt cache survives.
    cache_dir = tmp_path / "cache"
    log = EventLog(cache_dir / "events.db")
    mem = build_memory(cache_dir / "memory.db", namespace="world")
    prefs = PreferenceStore(cache_dir / "prefs.db", memory=mem)
    seen_inst: list[str] = []
    seen_prompts: list[str] = []

    def respond(messages: list[ModelMessage], info: AgentInfo) -> ModelResponse:
        seen_inst.append(getattr(info, "instructions", "") or "")
        for msg in reversed(messages):
            if msg.kind == "request":
                seen_prompts.append(
                    "\n".join(str(p.content) for p in msg.parts if p.part_kind == "user-prompt")
                )
                break
        return ModelResponse(parts=[TextPart("Ok.")])

    spec = ModelSpec(provider="openai", name="scripted", tier="fast", input=0, output=0, cached=0)
    reg = Registry(models=[spec])
    gw = Gateway(reg, Ledger(cache_dir / "costs.db"), lambda _: scripted_model(respond))
    harness = Harness(
        [],
        Policy(tools={}),
        reg,
        "Base profile",
        memory=mem,
        preferences=prefs,
        state_dir=cache_dir,
        result_path=log.path,
        read_tools=set(),
    )
    learner = Learner(
        mem,
        lambda _: scripted_model(lambda m, i: ModelResponse(parts=[TextPart('{"memories": []}')])),
        preferences=prefs,
    )
    runner = Runner(
        Hub(log), gw, harness, learner=learner, durable=False, jobs=False, routines=False
    )
    try:
        log.append("s1", "session.created")
        runner.start("s1", "First turn", "m1")
        while runner.tasks:
            await asyncio.gather(*list(runner.tasks.values()))
            await asyncio.sleep(0)
        await runner.settle_learning()
        log.append(
            "s1",
            "memory.learned",
            {"run_id": "r1", "lessons": [{"scope": "global", "key": "tone", "fact": "Be brief."}]},
        )
        runner.start("s1", "Second turn", "m2")
        while runner.tasks:
            await asyncio.gather(*list(runner.tasks.values()))
            await asyncio.sleep(0)
        assert seen_inst[0] == seen_inst[1]
        assert "<recent_lessons>" in seen_prompts[1] and "Be brief." in seen_prompts[1]
        note = recent_lessons_note(log.read("s1"))
        assert owner_text([ModelRequest(parts=[UserPromptPart(f"hello{note}")])]) == "hello"
    finally:
        await runner.stop()
        gw.close()
        log.close()


async def test_compaction_dedup_clamp_and_web_exa_ssrf(monkeypatch, tmp_path: Path):
    # A1: Range-aware DeduplicateFileReads + ClampOversizedMessages (>64k).
    full_call = ToolCallPart("read_file", {"path": "notes.md"}, tool_call_id="c1")
    slice_a = ToolCallPart(
        "read_file", {"path": "notes.md", "offset": 0, "limit": 50}, tool_call_id="c2"
    )
    slice_b = ToolCallPart(
        "read_file", {"path": "notes.md", "offset": 50, "limit": 50}, tool_call_id="c3"
    )
    assert file_read_key(slice_a) != file_read_key(slice_b) != file_read_key(full_call)

    model = FunctionModel(lambda msgs, info: ModelResponse(parts=[TextPart("ok")]))
    ctx = RunContext(deps=None, model=model, usage=RunUsage(), run_id="r1", conversation_id="s1")
    messages = [
        ModelRequest(parts=[UserPromptPart("read files")]),
        ModelResponse(parts=[full_call]),
        ModelRequest(parts=[ToolReturnPart("read_file", "OLD BODY", tool_call_id="c1")]),
        ModelResponse(parts=[slice_a]),
        ModelRequest(parts=[ToolReturnPart("read_file", "SLICE 0..50", tool_call_id="c2")]),
        ModelResponse(parts=[slice_b]),
        ModelRequest(parts=[ToolReturnPart("read_file", "SLICE 50..100", tool_call_id="c3")]),
        ModelResponse(parts=[ToolCallPart("read_file", {"path": "notes.md"}, tool_call_id="c4")]),
        ModelRequest(parts=[ToolReturnPart("read_file", "LATEST BODY", tool_call_id="c4")]),
    ]
    compacted = await DeduplicateFileReads(file_key=file_read_key).compact(messages, ctx)
    returns = {
        p.tool_call_id: p.content
        for m in compacted
        if isinstance(m, ModelRequest)
        for p in m.parts
        if isinstance(p, ToolReturnPart)
    }
    assert returns == {
        "c1": "[superseded file read]",
        "c2": "SLICE 0..50",
        "c3": "SLICE 50..100",
        "c4": "LATEST BODY",
    }
    compaction = BackgroundCompaction(record=lambda _: None, fallback_context_window=200_000)
    req_out = await compaction.before_model_request(
        ctx,
        ModelRequestContext(
            model=model,
            messages=[
                ModelRequest(parts=[UserPromptPart("hi")]),
                ModelResponse(parts=[TextPart("A" * 70_000)]),
                ModelRequest(parts=[UserPromptPart("next")]),
            ],
            model_settings=None,
            model_request_parameters=ModelRequestParameters(),
        ),
    )
    clamped = req_out.messages[1]
    assert isinstance(clamped, ModelResponse) and isinstance(clamped.parts[0], TextPart)
    assert len(clamped.parts[0].content) < 10_000

    # A2: Persistent Exa MCP client + concurrent calls + 1-retry reconnect + SSRF refusal.
    created: list[Any] = []

    class FakeMCPToolset:
        def __init__(self, url: str, **kwargs: Any) -> None:
            self.entered = self.exited = self.in_flight = self.max_in_flight = 0
            created.append(self)

        async def __aenter__(self) -> FakeMCPToolset:
            self.entered += 1
            return self

        async def __aexit__(self, *args: Any) -> None:
            self.exited += 1

        async def direct_call_tool(self, name: str, arguments: dict[str, Any]) -> Any:
            self.in_flight += 1
            self.max_in_flight = max(self.max_in_flight, self.in_flight)
            try:
                await asyncio.sleep(0.02)
                if len(created) == 1 and arguments.get("query") == "drop":
                    raise RuntimeError("secret-header-leak-check")
                return {"results": [{"query": arguments.get("query")}]}
            finally:
                self.in_flight -= 1

    monkeypatch.setattr(web, "MCPToolset", FakeMCPToolset)
    toolset = web.build_tools(Settings(data_dir=tmp_path / "d", workspace_dir=tmp_path / "w"))
    search = cast(Any, toolset.tools["search_web"].function)
    r1, r2 = await asyncio.gather(search("first", "verify"), search("second", "verify"))
    assert r1["results"][0]["query"] == "first" and r2["results"][0]["query"] == "second"
    assert len(created) == 1 and created[0].max_in_flight == 2
    assert (await search("drop", "reconnect"))["results"][0]["query"] == "drop"
    assert len(created) == 2 and created[0].exited == 1

    async def always_fail(self, name: str, arguments: dict[str, Any]) -> Any:
        raise RuntimeError("Authorization: Bearer super-secret")

    monkeypatch.setattr(FakeMCPToolset, "direct_call_tool", always_fail)
    err = await search("broken", "fail")
    assert err["available"] is False and "super-secret" not in err["error"]
    assert isinstance(toolset, web.ExaToolset)
    await toolset.aclose()

    for addresses in (["127.0.0.1"], ["1.1.1.1", "::ffff:127.0.0.1"], []):
        monkeypatch.setattr(
            socket,
            "getaddrinfo",
            lambda *a, _addr=addresses, **k: [
                (socket.AF_INET, socket.SOCK_STREAM, 6, "", (addr, 0)) for addr in _addr
            ],
        )
        with pytest.raises(ValueError):
            web._public_url("https://blocked.example/")


async def test_rate_limiter_and_budget_reservations(tmp_path: Path):
    # A4: Per-key rate limiter coordinates 429 cooldown without blocking other keys.
    class _HeaderError(Exception):
        headers = {"Retry-After": "0.04"}

    assert retry_after_seconds(_HeaderError("rate")) == pytest.approx(0.04)
    key_a = key_fingerprint("openai", "sk-alpha")
    key_b = key_fingerprint("openai", "sk-beta")
    assert key_a != key_b and "sk-alpha" not in key_a

    limiter = KeyRateLimiter(base_backoff=0.08, max_backoff=0.2)
    spec_a = api_spec("m-a", provider="openai", input=1_000_000, output=0, cached=0)
    calls: list[str] = []

    def respond_a(msgs, info):
        calls.append("a")
        if len(calls) == 1:
            raise ModelHTTPError(429, "m-a", body="limit")
        return ModelResponse(
            parts=[TextPart("ok-a")],
            model_name="m-a",
            usage=RequestUsage(input_tokens=1),
        )

    ledger = Ledger(tmp_path / "ledger.db")
    store = SqliteSpendStore(tmp_path / "spend.db")
    try:
        model_a = TrackedModel(
            FunctionModel(respond_a), spec_a, ledger, rate_limiter=limiter, rate_limit_key=key_a
        )
        with pytest.raises(ModelHTTPError):
            await model_a.request(
                [ModelRequest(parts=[UserPromptPart("1")])], None, ModelRequestParameters()
            )
        t0 = asyncio.get_running_loop().time()
        async with limiter.acquire(key_b):
            assert asyncio.get_running_loop().time() - t0 < 0.04
        t1 = asyncio.get_running_loop().time()
        await model_a.request(
            [ModelRequest(parts=[UserPromptPart("2")])], None, ModelRequestParameters()
        )
        assert asyncio.get_running_loop().time() - t1 >= 0.05
        assert limiter._states[key_a].consecutive_429 == 0

        spec_2 = api_spec("m-2", provider="openai", input=1, output=1, cached=0)
        gw = Gateway(
            Registry(models=[spec_a, spec_2]),
            ledger,
            lambda s: FunctionModel(lambda m, i: ModelResponse(parts=[TextPart("hi")])),
            rate_limiter=limiter,
        )
        m1 = gw.model("fast", selected=spec_a.id)
        m2 = gw.model("fast", selected=spec_2.id)
        assert isinstance(m1, TrackedModel) and isinstance(m2, TrackedModel)
        assert m1.rate_limiter is limiter and m1.rate_limit_key == m2.rate_limit_key

        # B8: Spend cap + atomic concurrent reserve/release/TTL + RoutineBudgetGuard.
        cap = Decimal("0.08")
        h1, h2 = await asyncio.gather(
            store.reserve("routine:s1", Decimal("0.05"), cap=cap, ttl_seconds=60),
            store.reserve("routine:s1", Decimal("0.05"), cap=cap, ttl_seconds=60),
        )
        winners = [h for h in (h1, h2) if h is not None]
        assert len(winners) == 1
        await store.release(winners[0])
        assert await store.reserve("routine:s1", Decimal("0.05"), cap=cap, ttl_seconds=0.01)
        await asyncio.sleep(0.02)
        h4 = await store.reserve("routine:s1", Decimal("0.05"), cap=cap, ttl_seconds=60)
        assert h4 is not None
        await store.release(h4)

        guard = RoutineBudgetGuard(ledger=ledger, spend_store=store, estimate_usd=Decimal("0.05"))
        gate = asyncio.Event()
        entered = 0

        async def call_model() -> ModelResponse:
            async def handler(rc: ModelRequestContext) -> ModelResponse:
                nonlocal entered
                entered += 1
                await gate.wait()
                return ModelResponse(parts=[TextPart("ok")])

            m = FunctionModel(lambda msgs, info: ModelResponse(parts=[TextPart("ok")]))
            rc = RunContext(
                deps=None,
                model=m,
                usage=RunUsage(),
                metadata={"bud_session_id": "routine-s1", "bud_budget_usd": 0.08},
            )
            req = ModelRequestContext(
                model=m,
                messages=[],
                model_settings=None,
                model_request_parameters=ModelRequestParameters(),
            )
            return await guard.wrap_model_request(rc, request_context=req, handler=handler)

        t = asyncio.create_task(call_model())
        await asyncio.sleep(0.02)
        assert entered == 1
        with pytest.raises(BudgetExceededError):
            await call_model()
        gate.set()
        await t

        # Daily USD cap on Agent via SpendLimits enforces ceiling across runs.
        daily_model = TrackedModel(
            FunctionModel(
                lambda msgs, info: ModelResponse(
                    parts=[TextPart("done")],
                    model_name=spec_a.name,
                    usage=RequestUsage(input_tokens=1),
                )
            ),
            spec_a,
            ledger,
        )
        limits = build_spend_limits(
            tmp_path / "daily.db", Registry(models=[spec_a]), Decimal("0.5")
        )
        assert limits is not None
        with pytest.raises(SpendLimitExceeded):
            agent = Agent(daily_model, capabilities=[limits])
            await agent.run("one")
            await agent.run("two")
    finally:
        store.close()
        ledger.close()


async def test_run_scoped_stop_and_routine_wait_deadline(tmp_path: Path):
    # B5: Stale stop targeting an already-finished run is a no-op; matching active run stops.
    async with running_bud(tmp_path / "b5", lambda m, i: reply()) as bud:
        bud.log.append("s1", "run.queued", {"run_id": "run-old", "text": "first"})
        bud.log.append("s1", "run.started", {"run_id": "run-old"})
        bud.log.append("s1", "run.completed", {"run_id": "run-old", "text": "done", "messages": []})
        bud.log.append("s1", "run.queued", {"run_id": "run-new", "text": "second"})
        bud.log.append("s1", "run.started", {"run_id": "run-new"})

        stale = await bud.runner.stop_session("s1", run_id="run-old")
        assert stale["stop_requested"] is False and stale["stale_run_id"] is True
        snap = bud.log.snapshot("s1", bud.log.read("s1"))
        assert not snap.queue_paused and snap.run_active is True
        stopped = bud.log.request_stop("s1", run_id="run-new")
        assert stopped is not None and bud.log.stop_requested("run-new") is True

    # B6: Human approval wait time does not count against routine deadline_minutes.
    log = EventLog(tmp_path / "b6.db")
    routines = RoutineStore(Hub(log))
    try:
        t0 = datetime(2026, 6, 1, 10, 0, tzinfo=UTC)
        log.append("feed-1", "user.message", {"text": "setup"})
        routine = routines.create(
            feed_id="feed-1",
            title="Daily check",
            skill="email",
            prompt="check inbox",
            cron="0 10 * * *",
            timezone="UTC",
            budget=RoutineBudget(deadline_minutes=10),
            now=t0,
        )
        occ, created = routines.claim_manual_occurrence(routine.routine_id, now=t0)
        assert created is True
        routines.sync_execution(occ.session_id, "running", now=t0)
        routines.sync_execution(occ.session_id, "awaiting_approval", now=t0 + timedelta(minutes=2))
        t_resume = t0 + timedelta(minutes=45)
        occ_view = routines.occurrence(occ.occurrence_id)
        assert occ_view.active_elapsed(t_resume) == timedelta(minutes=2)
        resumed = routines.sync_execution(occ.session_id, "running", now=t_resume)
        assert resumed is not None and resumed.paused_seconds == pytest.approx(43 * 60)
        assert resumed.active_elapsed(t_resume + timedelta(minutes=9)) == timedelta(minutes=11)
    finally:
        log.close()


async def test_shell_truncation_wait_background_and_browse_recall(tmp_path: Path, monkeypatch):
    # B7: Shell truncation/timeout metadata + direct wait_background.
    ws = tmp_path / "ws"
    ws.mkdir()
    if not Path(shell.SANDBOX_EXEC).is_file():
        # Exercise real subprocess I/O and termination without requiring macOS Seatbelt.
        launcher = tmp_path / "test-shell-launcher"
        launcher.write_text(
            '#!/bin/sh\n[ "$1" = "-p" ] && [ "$3" = "/bin/zsh" ] || exit 2\n'
            'shift 3\nexec /bin/sh "$@"\n'
        )
        launcher.chmod(0o700)
        monkeypatch.setattr(shell, "SANDBOX_EXEC", str(launcher))
    big = await run_shell(ws, f"python3 -c 'print(\"x\" * {OUTPUT_CHARS + 500})'", timeout=10)
    assert big["stdout_truncated"] is True and big["stdout_total_chars"] >= OUTPUT_CHARS + 500
    timed = await run_shell(ws, "sleep 5", timeout=0.1)
    assert "timed_out" in timed and timed["terminated"] is True and timed["exit_code_lost"] is True

    async def fake_shell(cmd: str, timeout: float, req: str) -> dict[str, Any]:
        await asyncio.sleep(0.05)
        return {"exit_code": 0, "stdout": f"ran: {cmd}\n", "stderr": ""}

    log = EventLog(tmp_path / "events.db")
    bg = Background(tmp_path / "bg.db", ws, fake_shell)
    bg.bind(Hub(log))
    try:
        tools = {tool.name: tool.function for tool in bg.tools()}
        ctx = RunContext(
            deps=None,
            model=TestModel(),
            usage=RunUsage(),
            metadata={"bud_session_id": "s1", "bud_request": "run background"},
        )
        item_id = (await tools["run_in_background"](ctx, "quick build", "echo hi"))["started"]["id"]
        assert (await bg.wait_item("s1", item_id, timeout_seconds=0.01))["timed_out"] is True
        done = await tools["wait_background"](ctx, id=item_id, timeout_seconds=5)
        assert done["completed"] is True and "ran: echo hi" in done["log_tail"]
    finally:
        await bg.close()
        log.close()

    # BrowseTools schema cache + Recall non-blocking FTS fallback.
    binary = tmp_path / "browse"
    binary.write_text("#!/bin/sh\n")
    consent = browser.Consent(tmp_path / "consent.json")
    consent.set(True)
    fake_toolset = FunctionToolset([Tool(lambda: "snap", name="browser_snapshot")])
    connect_calls = 0

    class _FakeConn:
        async def __aenter__(self):
            return fake_toolset

        async def __aexit__(self, *args):
            return None

    def fake_connect(_self):
        nonlocal connect_calls
        connect_calls += 1
        return _FakeConn()

    monkeypatch.setattr(browser.BrowseTools, "_connect", fake_connect)
    btools = browser.BrowseTools(binary, consent, browser.Relay(tmp_path / "relay"))
    bctx = RunContext(
        deps=None,
        model=FunctionModel(lambda m, i: ModelResponse(parts=[TextPart("ok")])),
        usage=RunUsage(),
    )
    assert "browser_snapshot" in await btools.get_tools(bctx)
    assert "browser_snapshot" in await btools.get_tools(bctx)
    assert connect_calls == 1
    consent.set(False)
    assert await btools.get_tools(bctx) == {}
    consent.set(True)
    await btools.get_tools(bctx)
    assert connect_calls == 2

    (ws / "notes.md").write_text("Saffron risotto recipe requires arborio rice.")

    class _SlowEmbedder:
        async def embed_documents(self, texts, settings=None):
            await asyncio.sleep(5)
            return Mock(embeddings=[[0.1] * 256 for _ in texts])

    recall = Recall(
        tmp_path / "recall.db", embedder=cast(Embedder, _SlowEmbedder()), memory=None, workspace=ws
    )
    try:
        t0 = time.perf_counter()
        await recall.index_workspace(embed=False)
        assert (time.perf_counter() - t0) < 0.5
        hits = await recall.search("arborio")
        assert [(h.source, h.path) for h in hits] == [("workspace", "notes.md")]
    finally:
        recall.close()


def test_workspace_edit_byte_overrun_and_attachment_pinning(tmp_path: Path):
    # B9: Unique-match workspace_edit + idempotent replay + exact byte overrun errors.
    root = tmp_path / "ws"
    root.mkdir()
    tools = {t.name: t.function for t in build_workspace_tools(root, tmp_path / "claims.jsonl")}
    created = tools["workspace_create"](
        _approved_ctx("c1"), "notes.txt", "alpha\nbeta\ngamma\nbeta\n"
    )
    assert isinstance(created, ToolReturn)
    rev1 = created.return_value["revision"]
    ambig = tools["workspace_edit"](_approved_ctx("e1"), "notes.txt", "beta", "BETA", rev1)
    assert "matched 2 places" in ambig["error"]
    missing = tools["workspace_edit"](_approved_ctx("e1"), "notes.txt", "delta", "DELTA", rev1)
    assert "not found" in missing["error"]
    edited = tools["workspace_edit"](
        _approved_ctx("e1"), "notes.txt", "alpha\nbeta\ngamma", "alpha\nBETA\ngamma", rev1
    )
    assert isinstance(edited, ToolReturn) and edited.return_value["ok"] is True
    assert (root / "notes.txt").read_text() == "alpha\nBETA\ngamma\nbeta\n"
    replay = tools["workspace_edit"](
        _approved_ctx("e1"), "notes.txt", "alpha\nbeta\ngamma", "alpha\nBETA\ngamma", rev1
    )
    assert isinstance(replay, ToolReturn) and replay.return_value.get("replayed") is True
    too_big = tools["workspace_create"](_approved_ctx("big"), "big.txt", "x" * (_MAX_BYTES + 25))
    assert f"{_MAX_BYTES + 25:,} bytes" in too_big["error"] and "by 25 bytes" in too_big["error"]

    # B10: Attachment SHA-256 pinning + swapped bytes refusal + missing file placeholder.
    (root / "attachments").mkdir(parents=True)
    img = root / "attachments" / "photo.png"
    raw = b"\x89PNG\r\n\x1a\npayload"
    img.write_bytes(raw)
    prompt = attachment_prompt("Look at this", ["attachments/photo.png"], "", workspace=root)
    assert prompt is not None and isinstance(prompt[2], TextContent)
    assert prompt[2].metadata is not None
    assert prompt[2].metadata[ATTACHMENT_SHA256] == _revision(raw)
    msg = ModelRequest(parts=[UserPromptPart(prompt)])

    def _items(messages: list[Any]) -> list[UserContent | str]:
        part = messages[0].parts[0]
        assert isinstance(part, UserPromptPart) and not isinstance(part.content, str)
        return list(part.content)

    ok_items = _items(render_attachments([msg], root, vision=True))
    assert any(isinstance(i, BinaryContent) for i in ok_items)
    img.write_bytes(b"\x89PNG\r\n\x1a\nswapped")
    changed = _items(render_attachments([msg], root, vision=True))
    assert any(
        isinstance(i, TextContent) and "changed since it was attached" in i.content for i in changed
    )
    assert not any(isinstance(i, BinaryContent) for i in changed)
    img.unlink()
    missing = _items(render_attachments([msg], root, vision=True))
    assert any(isinstance(i, TextContent) and "unavailable" in i.content for i in missing)
    assert not any(isinstance(i, BinaryContent) for i in missing)
