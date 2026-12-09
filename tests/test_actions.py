import json
from dataclasses import replace

import httpx
import pytest
from pydantic_ai import RunContext, Tool, models
from pydantic_ai.exceptions import ApprovalRequired
from pydantic_ai.models.test import TestModel
from pydantic_ai.toolsets import FunctionToolset
from pydantic_ai.usage import RunUsage

from bud.core.profiles import apply_mode
from bud.core.server import allow_file_tools
from bud.harness.actions import ActionGateway, Policy, load_policy
from bud.harness.memory import MEMORY_RULES
from bud.harness.review import ToolReviewer
from bud.skills import RULES as SKILL_RULES
from bud.skills import SkillStore
from bud.workspace import READ_TOOLS, WRITE_TOOLS, build_tools


class FakeWorld:
    def __init__(self) -> None:
        self._tasks: list[dict[str, str]] = [{"id": "task-1", "title": "existing task"}]
        self._seen_calls: set[str] = set()

    def snapshot(self) -> dict:
        return {"tasks": [dict(task) for task in self._tasks]}

    def tools(self) -> list[Tool[None]]:
        def write_memory(ctx: RunContext[None], title: str) -> str:
            if ctx.tool_call_id and ctx.tool_call_id in self._seen_calls:
                return title
            if ctx.tool_call_id:
                self._seen_calls.add(ctx.tool_call_id)
            self._tasks.append({"id": f"task-{len(self._tasks) + 1}", "title": title})
            return title

        return [Tool[None](write_memory)]


def titles(world: FakeWorld) -> list[str]:
    return sorted(task["title"] for task in world.snapshot()["tasks"])


def safe_decision():
    return {
        "answers": [
            {
                "name": name,
                "type": "choice",
                "probabilities": [{"value": value, "probability": 1.0}],
            }
            for name, value in [
                ("risk", "low"),
                ("authorization", "high"),
                ("concern", "none"),
                ("sensitive", "none"),
            ]
        ]
    }


@pytest.fixture
async def actions(tmp_path, monkeypatch):
    monkeypatch.setattr(models, "ALLOW_MODEL_REQUESTS", False)
    root = tmp_path / "workspace"
    root.mkdir()
    world = FakeWorld()
    skills = SkillStore(tmp_path / "skills")
    toolset = FunctionToolset(
        build_tools(root, tmp_path / "claims.jsonl") + world.tools() + skills.tools()
    )
    policy = load_policy()
    policy.tools.update(MEMORY_RULES)
    policy.tools.update(dict.fromkeys(READ_TOOLS, "allow"))
    policy.tools.update(dict.fromkeys(WRITE_TOOLS, "ask"))
    policy.tools.update(Policy.model_validate({"tools": SKILL_RULES}).tools)
    requests = []
    response = {"body": safe_decision()}

    def respond(request):
        requests.append(json.loads(request.content))
        if response.get("timeout"):
            raise httpx.ReadTimeout("offline timeout")
        return httpx.Response(200, json=response["body"])

    client_type = httpx.AsyncClient
    monkeypatch.setattr(
        httpx,
        "AsyncClient",
        lambda **kwargs: client_type(transport=httpx.MockTransport(respond), **kwargs),
    )
    reviewer = ToolReviewer("offline-placeholder")
    records = []
    gateway = ActionGateway(
        toolset,
        policy=policy,
        reviewer=reviewer,
        record=records.append,
    )
    ctx = RunContext(
        deps=None,
        model=TestModel(),
        usage=RunUsage(),
        run_id="run-1",
        tool_call_id="call-1",
        metadata={"bud_request": "Save my note", "bud_session_id": "session-1"},
    )
    tools = await toolset.get_tools(ctx)
    try:
        yield gateway, ctx, tools, root, world, records, requests, response
    finally:
        await reviewer.close()


async def test_exact_owner_approval_runs_strict_write_without_reviewer(actions):
    gateway, ctx, tools, root, _, records, requests, _ = actions
    apply_mode(gateway.policy, "strict", reviewer=True)
    ctx = replace(
        ctx, tool_call_approved=True, tool_call_metadata={"approval_id": "owner-approval"}
    )
    await gateway.call_tool(
        "workspace_create",
        {"path": "note.md", "content": "approved"},
        ctx,
        tools["workspace_create"],
    )
    assert (root / "note.md").read_text() == "approved"
    assert records[-1]["outcome"] == "approved"
    assert requests == []


async def test_auto_allow_records_decision_before_real_write_and_replay_is_once_only(actions):
    gateway, ctx, tools, _, world, records, requests, _ = actions
    apply_mode(gateway.policy, "auto", reviewer=True)
    before = titles(world)

    def record_before_write(record):
        assert titles(world) == before
        records.append(record)

    gateway.record = record_before_write
    args = {"title": "auto-approved"}
    await gateway.call_tool("write_memory", args, ctx, tools["write_memory"])
    assert titles(world) == sorted([*before, "auto-approved"])
    assert records[-1]["rule"] == "auto-allow"
    assert records[-1]["review"]["verdict"] == "allow"
    assert len(requests) == 1

    gateway.record = records.append
    await gateway.call_tool("write_memory", args, ctx, tools["write_memory"])
    assert titles(world) == sorted([*before, "auto-approved"])


async def test_strict_mode_asks_before_a_workspace_file_even_with_a_reviewer(actions):
    gateway, ctx, tools, root, _, _, requests, _ = actions
    allow_file_tools(gateway.policy)
    apply_mode(gateway.policy, "strict", reviewer=True)
    with pytest.raises(ApprovalRequired):
        await gateway.call_tool(
            "workspace_create",
            {"path": "note.md", "content": "held"},
            ctx,
            tools["workspace_create"],
        )
    assert not (root / "note.md").exists()
    assert requests == []


async def test_reviewer_failure_holds_write_without_effects(actions):
    gateway, ctx, tools, _, world, records, _, response = actions
    apply_mode(gateway.policy, "auto", reviewer=True)
    before = titles(world)
    response["timeout"] = True
    with pytest.raises(ApprovalRequired):
        await gateway.call_tool("write_memory", {"title": "held"}, ctx, tools["write_memory"])
    assert titles(world) == before
    assert records[-1]["outcome"] == "asked"


async def test_denied_call_cannot_use_owner_approval_to_bypass_policy(actions):
    gateway, ctx, tools, root, _, records, requests, _ = actions
    gateway.policy.tools.pop("workspace_create")
    ctx = replace(
        ctx, tool_call_approved=True, tool_call_metadata={"approval_id": "owner-approval"}
    )
    result = await gateway.call_tool(
        "workspace_create",
        {"path": "note.md", "content": "denied"},
        ctx,
        tools["workspace_create"],
    )
    assert "Refused by policy" in result
    assert not (root / "note.md").exists()
    assert records[-1]["outcome"] == "refused"
    assert requests == []


async def test_owner_approved_held_call_grants_only_exact_call_in_same_session(actions):
    gateway, ctx, tools, _, world, records, requests, response = actions
    apply_mode(gateway.policy, "auto", reviewer=True)
    before = titles(world)
    response["body"] = {}
    args = {"title": "owner approved"}
    with pytest.raises(ApprovalRequired):
        await gateway.call_tool("write_memory", args, ctx, tools["write_memory"])
    held_review = records[-1]["review"]

    owner_ctx = replace(
        ctx,
        tool_call_approved=True,
        tool_call_metadata={"approval_id": "owner-approval", "review": held_review},
    )
    await gateway.call_tool("write_memory", args, owner_ctx, tools["write_memory"])
    assert titles(world) == sorted([*before, "owner approved"])

    retry_ctx = replace(ctx, tool_call_id="call-2")
    await gateway.call_tool("write_memory", args, retry_ctx, tools["write_memory"])
    assert titles(world) == sorted([*before, "owner approved", "owner approved"])
    assert records[-1]["review"]["tier"] == "session"
    assert len(requests) == 1

    with pytest.raises(ApprovalRequired):
        await gateway.call_tool(
            "write_memory",
            {"title": "something else"},
            replace(ctx, tool_call_id="call-3"),
            tools["write_memory"],
        )
    assert "something else" not in titles(world)
    assert len(requests) == 2
