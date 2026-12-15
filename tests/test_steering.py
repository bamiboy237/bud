"""Offline tests for immediate mid-run steering, stream preemption, durability, and taint."""

import asyncio
import json
import os
import sqlite3
import subprocess
import sys
from pathlib import Path

from pydantic_ai.messages import ModelMessage, UserPromptPart
from pydantic_ai.models.function import AgentInfo, FunctionModel

from bud.core.log import EventLog
from tests.runner_support import reply, running_bud

ROOT = Path(__file__).resolve().parents[1]


def _prompt_texts(messages: list[ModelMessage]) -> list[str]:
    return [
        part.content
        for message in messages
        for part in message.parts
        if isinstance(part, UserPromptPart) and isinstance(part.content, str)
    ]


async def test_mid_model_call_slow_stream_preemption_redirects_immediately(tmp_path, monkeypatch):
    first_chunk_sent = asyncio.Event()
    never_release = asyncio.Event()
    calls = 0

    async def stream_fn(messages: list[ModelMessage], info: AgentInfo):
        nonlocal calls
        calls += 1
        if calls == 1:
            yield "Starting a long essay..."
            first_chunk_sent.set()
            # Would hang forever without mid-call stream preemption.
            await never_release.wait()
            yield " unreachable"
            return
        prompts = _prompt_texts(messages)
        assert any("Make it just: ok" in p for p in prompts)
        yield "ok"

    async with running_bud(tmp_path, lambda m, i: reply()) as bud:
        model = FunctionModel(lambda m, i: reply(), stream_function=stream_fn)
        monkeypatch.setattr(bud.runner.gateway, "build_model", lambda _: model)
        bud.log.append("owner", "session.created")
        bud.runner.start("owner", "Write a very long essay", "msg-1")
        await asyncio.wait_for(first_chunk_sent.wait(), timeout=5)

        bud.runner.start("owner", "Make it just: ok", "steer-1")
        await asyncio.wait_for(bud.settle(), timeout=5)

        snap = bud.runner.snapshot("owner")
        assert len(snap.recent_runs) == 1
        assert snap.recent_runs[0].status == "completed"
        assert not snap.queued_messages
        assert [(t.role, t.text) for t in snap.transcript] == [
            ("user", "Write a very long essay"),
            ("assistant", "Starting a long essay..."),
            ("user", "Make it just: ok"),
            ("assistant", "ok"),
        ]


def test_durable_dbos_steering_survives_crash_and_replay(tmp_path):
    """Run durable=True DBOS workflow, steer mid-run, kill mid-stream, and recover cleanly."""
    script = tmp_path / "durable_steer_driver.py"
    script.write_text(
        """
import asyncio
import json
import os
import sqlite3
import subprocess
import sys
from pathlib import Path

from dbos import DBOS
from pydantic_ai.messages import ModelMessage, ModelResponse, TextPart, ToolCallPart, UserPromptPart
from pydantic_ai.models.function import AgentInfo, DeltaToolCall, FunctionModel

from bud.core.hub import Hub
from bud.core.log import EventLog
from bud.core.runner import Runner
from bud.gateway.ledger import Ledger
from bud.gateway.registry import ModelSpec, Registry
from bud.gateway.router import Gateway
from bud.harness.actions import Policy
from bud.harness.agent import Harness
from bud.workspace import READ_TOOLS

mode = sys.argv[1]
root_dir = Path(sys.argv[2])
workspace = root_dir / "workspace"
workspace.mkdir(parents=True, exist_ok=True)
log = EventLog(root_dir / "events.db")

tool_gate = asyncio.Event()
marker = root_dir / "marker"

async def step_tool() -> str:
    if mode == "phase1":
        marker.write_text("in_tool")
        await asyncio.sleep(0.15)
    return "tool-done"

def respond(messages: list[ModelMessage], info: AgentInfo) -> ModelResponse:
    prompts = [
        p.content
        for m in messages
        for p in m.parts
        if isinstance(p, UserPromptPart) and isinstance(p.content, str)
    ]
    if any("Steer durable" in p for p in prompts):
        return ModelResponse(parts=[TextPart("Durable steered reply")])
    return ModelResponse(parts=[ToolCallPart("step_tool", {}, tool_call_id="c1")])

async def stream(messages: list[ModelMessage], info: AgentInfo):
    prompts = [
        p.content
        for m in messages
        for p in m.parts
        if isinstance(p, UserPromptPart) and isinstance(p.content, str)
    ]
    if any("Steer durable" in p for p in prompts):
        if mode == "phase1":
            marker.write_text("before_crash")
            await asyncio.Event().wait()
        yield "Durable steered reply"
        return
    yield {0: DeltaToolCall(name="step_tool", json_args="{}", tool_call_id="c1")}

spec = ModelSpec(provider="openai", name="scripted", tier="fast", input=0, output=0, cached=0)
registry = Registry(models=[spec])
model = FunctionModel(respond, stream_function=stream, model_name="scripted")
gateway = Gateway(registry, Ledger(root_dir / "costs.db"), lambda _: model)
policy = Policy(tools={**dict.fromkeys(READ_TOOLS, "allow"), "step_tool": "allow"})
harness = Harness(
    [step_tool],
    policy,
    registry,
    "Test profile",
    state_dir=root_dir,
    result_path=log.path,
    read_tools=READ_TOOLS,
)
runner = Runner(Hub(log), gateway, harness, durable=True)

DBOS(
    config={
        "name": "bud",
        "system_database_url": f"sqlite:///{root_dir / 'dbos.sqlite'}",
        "executor_id": "bud-core",
        "application_version": runner.version,
        "enable_otlp": False,
        "log_level": "WARNING",
    }
)

async def main():
    DBOS.launch()
    if mode == "phase1":
        log.append("owner", "session.created")
        runner.start("owner", "Initial durable", "m1")
        while not marker.exists() or marker.read_text() != "in_tool":
            await asyncio.sleep(0.01)
        runner.start("owner", "Steer durable", "m2")
        while not marker.exists() or marker.read_text() != "before_crash":
            await asyncio.sleep(0.01)
        # Simulate hard crash before final reply completes.
        os._exit(0)
    else:
        await runner.recover()
        while runner.tasks:
            await asyncio.gather(*list(runner.tasks.values()))
            await asyncio.sleep(0)
        snap = runner.snapshot("owner")
        print(json.dumps([(t.role, t.text) for t in snap.transcript]))
        await runner.stop()

asyncio.run(main())
"""
    )
    env = {
        **os.environ,
        "PYTHONPATH": os.pathsep.join((str(ROOT), str(ROOT / "src"))),
        "DBOS_DISABLE_OTLP": "true",
    }
    p1 = subprocess.run(
        [sys.executable, str(script), "phase1", str(tmp_path)],
        cwd=tmp_path,
        env=env,
        capture_output=True,
        text=True,
        timeout=30,
    )
    assert p1.returncode == 0, p1.stderr + p1.stdout

    p2 = subprocess.run(
        [sys.executable, str(script), "phase2", str(tmp_path)],
        cwd=tmp_path,
        env=env,
        capture_output=True,
        text=True,
        timeout=30,
    )
    assert p2.returncode == 0, p2.stderr + p2.stdout
    lines = [line for line in p2.stdout.splitlines() if line.startswith("[")]
    assert lines, p2.stdout + p2.stderr
    assert json.loads(lines[-1]) == [
        ["user", "Initial durable"],
        ["user", "Steer durable"],
        ["assistant", "Durable steered reply"],
    ]
    log = EventLog(tmp_path / "events.db")
    events = log.read("owner")
    user_msgs = [e for e in events if e.type == "user.message"]
    assert len(user_msgs) == 2
    assert len([e for e in events if e.type == "run.completed"]) == 1
    with sqlite3.connect(tmp_path / "dbos.sqlite") as db:
        rows = db.execute("SELECT status FROM workflow_status").fetchall()
        assert rows == [("SUCCESS",)]
