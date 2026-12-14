import httpx
import pytest
from pydantic import SecretStr, ValidationError
from pydantic_ai import ModelMessage, ModelResponse, ToolCallPart
from pydantic_ai.models.function import AgentInfo, FunctionModel

from bud.config import Settings
from bud.core.projection import snapshot
from bud.core.runner import Runner
from bud.core.server import _create_app
from bud.gateway.ledger import Ledger
from bud.gateway.registry import ModelSpec, Registry
from bud.gateway.router import Gateway
from bud.harness.ui_catalog import SurfacePayload, extract_surfaces, present_ui
from tests.runner_support import reply, running_bud


def _sample_payload(surface_id: str = "q4-overview", surface: str = "both") -> dict:
    return {
        "surface_id": surface_id,
        "surface": surface,
        "title": "Q4 Launch Overview",
        "status": "active",
        "root": {
            "kind": "stack",
            "direction": "vertical",
            "gap": "md",
            "children": [
                {
                    "kind": "card",
                    "title": "Run Budget",
                    "subtitle": "Last 7 days",
                    "tone": "accent",
                    "shader_backdrop": True,
                    "children": [
                        {
                            "kind": "metric",
                            "label": "Total spend",
                            "value": "$12.40",
                            "delta": "-8.2%",
                            "tone": "good",
                        },
                        {
                            "kind": "breakdown",
                            "title": "By model",
                            "unit": "USD",
                            "items": [
                                {"label": "gpt-6-luna", "value": 8.4},
                                {"label": "claude-opus", "value": 4.0},
                            ],
                        },
                    ],
                },
                {
                    "kind": "bar_chart",
                    "title": "Daily tokens",
                    "unit": "k",
                    "sparkline": False,
                    "bars": [
                        {"label": "Mon", "value": 18.0},
                        {"label": "Tue", "value": 24.5, "tone": "accent"},
                    ],
                },
                {
                    "kind": "table",
                    "columns": ["Task", "Status"],
                    "rows": [["Schema", "Done"], ["Shader", "Ready"]],
                    "caption": "Component milestones",
                },
                {
                    "kind": "diff",
                    "reference": "GLASS-412",
                    "rows": [{"label": "Status", "before": "Triage", "after": "In progress"}],
                    "note": "Assigned for Thursday review.",
                },
                {
                    "kind": "artifact",
                    "title": "Catalog spec",
                    "path": "notes/ui-catalog.md",
                    "kind_label": "Markdown",
                    "excerpt": "# Catalog\nVerified schema.",
                    "language": "markdown",
                },
            ],
        },
    }


def test_ui_catalog_validates_composite_tree_and_rejects_invalid_bounds():
    parsed = SurfacePayload.model_validate(_sample_payload())
    assert parsed.surface_id == "q4-overview"
    assert parsed.surface == "both"

    too_deep = {
        "surface_id": "deep",
        "title": "Too deep",
        "root": {
            "kind": "stack",
            "children": [
                {
                    "kind": "stack",
                    "children": [
                        {
                            "kind": "stack",
                            "children": [
                                {
                                    "kind": "stack",
                                    "children": [{"kind": "badge", "label": "Too far"}],
                                }
                            ],
                        }
                    ],
                }
            ],
        },
    }
    bad_path = {
        "surface_id": "escape",
        "title": "Path traversal",
        "root": {"kind": "artifact", "title": "Secret", "path": "../.env"},
    }
    bad_table = {
        "surface_id": "cols",
        "title": "Bad table",
        "root": {"kind": "table", "columns": ["A", "B"], "rows": [["Only one"]]},
    }
    blank_metric = {
        "surface_id": "blank",
        "title": "Blank",
        "root": {"kind": "metric", "label": "   ", "value": "10"},
    }

    for invalid in (too_deep, bad_path, bad_table, blank_metric):
        with pytest.raises(ValidationError):
            SurfacePayload.model_validate(invalid)


async def test_present_ui_executes_without_approval_and_persists_across_surfaces(tmp_path):
    first = _sample_payload("budget-card", "home")
    updated = {
        **_sample_payload("budget-card", "both"),
        "title": "Q4 Launch Updated",
        "status": "done",
    }

    def respond(messages: list[ModelMessage], info: AgentInfo) -> ModelResponse:
        step = sum(len(getattr(message, "parts", [])) for message in messages)
        if step == 1:
            return ModelResponse(
                parts=[ToolCallPart("present_ui", {"payload": first}, tool_call_id="ui-1")]
            )
        if step == 3:
            return ModelResponse(
                parts=[ToolCallPart("present_ui", {"payload": updated}, tool_call_id="ui-2")]
            )
        return reply()

    async with running_bud(
        tmp_path,
        respond,
        extra_tools=[present_ui],
        extra_policy={"present_ui": "allow"},
    ) as bud:
        bud.log.append("owner", "session.created")
        bud.runner.start("owner", "Show my launch overview.", "msg-1")
        await bud.settle()

        events = bud.log.read("owner")
        surfaces = extract_surfaces(events)
        assert len(surfaces) == 1
        assert surfaces[0]["surface_id"] == "budget-card"
        assert surfaces[0]["title"] == "Q4 Launch Updated"
        assert surfaces[0]["status"] == "done"

        snap = snapshot("owner", events)
        assert len(snap.surfaces) == 1
        assert snap.surfaces[0].surface_id == "budget-card"


async def test_server_exposes_persisted_surfaces_on_session_and_home(tmp_path, monkeypatch):
    data_dir = tmp_path / "data"
    data_dir.mkdir(parents=True, exist_ok=True)
    spec = ModelSpec(provider="openai", name="scripted", tier="fast", input=0, output=0, cached=0)
    gateway = Gateway(
        Registry(models=[spec]),
        Ledger(tmp_path / "costs.db"),
        lambda _: FunctionModel(lambda m, i: reply(), model_name="scripted"),
    )
    monkeypatch.setattr("bud.core.server.build_gateway", lambda *a, **kw: gateway)
    created: list[Runner] = []

    def make_runner(*args, **kwargs):
        kwargs["durable"] = False
        instance = Runner(*args, **kwargs)
        created.append(instance)
        return instance

    monkeypatch.setattr("bud.core.server.Runner", make_runner)
    token = "test-token-12345678901234567890"
    app = _create_app(
        Settings(data_dir=data_dir), SecretStr(token), None, simulate=True, model_id=None
    )
    headers = {"Authorization": f"Bearer {token}"}
    try:
        async with app.router.lifespan_context(app):
            log = created[0].hub.log
            async with httpx.AsyncClient(
                transport=httpx.ASGITransport(app=app), base_url="http://test"
            ) as client:
                session = (await client.post("/sessions/primary", headers=headers)).json()[
                    "session_id"
                ]
                log.append(
                    session,
                    "tool.call",
                    {
                        "run_id": "r1",
                        "call_id": "ui-home",
                        "tool": "present_ui",
                        "args": {"payload": _sample_payload("home-metric", "home")},
                    },
                )
                log.append(
                    session,
                    "tool.call",
                    {
                        "run_id": "r1",
                        "call_id": "ui-chat",
                        "tool": "present_ui",
                        "args": {"payload": _sample_payload("chat-metric", "chat")},
                    },
                )
                home_doc = (await client.get("/home", headers=headers)).json()
                assert [item["surface_id"] for item in home_doc["surfaces"]] == ["home-metric"]

                session_doc = (await client.get(f"/sessions/{session}", headers=headers)).json()
                assert [item["surface_id"] for item in session_doc["surfaces"]] == [
                    "home-metric",
                    "chat-metric",
                ]
    finally:
        gateway.close()
