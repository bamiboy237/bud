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
from bud.harness.actions import ActionGateway, Policy, load_policy
from bud.harness.review import ToolReviewer
from bud.skills import RULES as SKILL_RULES
from bud.skills import SkillStore
from bud.workspace import READ_TOOLS, WRITE_TOOLS, build_tools
from bud.world.describe import build_notifies_others
from bud.world.store import World
from bud.world.tools import build_tools as world_tools


def titles(world: World) -> list[str]:
    """The to-do titles, sorted: a reviewed write's visible effect."""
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
    world = World(tmp_path / "world.sqlite")
    skills = SkillStore(tmp_path / "skills")

    def read_file(path: str) -> str:
        """Stands in for the harness FileSystem read tool, which needs a run workspace."""
        return (root / path).read_text()

    toolset = FunctionToolset(
        build_tools(root, tmp_path / "claims.jsonl")
        + world_tools(world)
        + skills.tools()
        + [Tool(read_file)]
    )
    policy = load_policy()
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
        notifies_others=build_notifies_others(world),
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


@pytest.mark.parametrize("name", ["send_email"])
@pytest.mark.parametrize("misclassified", [False])
async def test_protected_tools_never_reach_reviewer_or_change_state(actions, name, misclassified):
    gateway, ctx, tools, _, world, _, requests, _ = actions
    apply_mode(gateway.policy, "auto", reviewer=True)
    if misclassified:
        gateway.policy.tools[name] = "review"
    before = world.snapshot()
    with pytest.raises(ApprovalRequired):
        await gateway.call_tool(name, {}, ctx, tools[name])
    assert world.snapshot() == before
    assert requests == []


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
