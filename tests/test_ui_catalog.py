from pathlib import Path

import httpx
import pytest
from pydantic import SecretStr, ValidationError
from pydantic_ai import ModelMessage, ModelResponse, ToolCallPart
from pydantic_ai.models.function import AgentInfo, FunctionModel

from bud.config import Settings
from bud.core.log import Event
from bud.core.projection import snapshot
from bud.core.runner import Runner
from bud.core.server import _create_app, workspace_root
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


@pytest.mark.parametrize("path", ["notes/.env", "./trip.pdf", "a//b", "~/a.pdf", "C:/file.pdf"])
def test_artifact_paths_must_be_visible_workspace_entries(path):
    payload = _sample_payload()
    payload["root"] = {"kind": "artifact", "title": "Report", "path": path}
    with pytest.raises(ValidationError):
        SurfacePayload.model_validate(payload)


def test_ui_catalog_v2_lifecycle_aliases_and_personal_assistant_primitives():
    for alias, normalized in (
        ("active", "working"),
        ("done", "completed"),
        ("needs_you", "awaiting_input"),
    ):
        parsed = SurfacePayload.model_validate(
            {
                "surface_id": f"alias-{alias}",
                "title": "Alias test",
                "status": alias,
                "root": {"kind": "badge", "label": "Ok"},
            }
        )
        assert parsed.status == normalized

    payload = {
        "schema_version": 2,
        "surface_id": "kyoto-trip",
        "surface": "both",
        "title": "Family Trip to Kyoto",
        "status": "awaiting_input",
        "task_id": 42,
        "summary": "Pick an airport transfer and check flight options.",
        "progress": 0.65,
        "root": {
            "kind": "stack",
            "children": [
                {
                    "kind": "choice_list",
                    "title": "Which Alex should receive the itinerary?",
                    "selection_mode": "single",
                    "allow_skip": True,
                    "options": [
                        {
                            "id": "alex-home",
                            "label": "Alex Chen (Family)",
                            "subtitle": "alex.chen@icloud.com",
                            "selected": True,
                        },
                        {
                            "id": "alex-travel",
                            "label": "Alex Rivera (Travel Agent)",
                            "subtitle": "alex@kyototours.jp",
                        },
                    ],
                },
                {
                    "kind": "file_list",
                    "title": "Trip documents",
                    "items": [
                        {
                            "name": "Kyoto Itinerary.pdf",
                            "path": "trips/kyoto-itinerary.pdf",
                            "entry_kind": "file",
                            "size_label": "420 KB",
                        },
                        {
                            "name": "Bookings",
                            "path": "trips/bookings",
                            "entry_kind": "folder",
                        },
                    ],
                },
                {
                    "kind": "event_list",
                    "title": "Thursday availability",
                    "items": [
                        {
                            "title": "Dentist appointment",
                            "date_month": "DEC",
                            "date_day": "17",
                            "time_range": "2:00 – 2:45 PM",
                            "location": "Oak Street Dental",
                            "attendees": ["Dr. Patel"],
                            "status": "confirmed",
                        }
                    ],
                },
                {
                    "kind": "photo_collection",
                    "title": "Ryokan candidates",
                    "layout": "compare",
                    "items": [
                        {
                            "title": "Gion courtyard",
                            "path": "photos/gion.jpg",
                            "caption": "Quiet garden wing",
                            "metadata": "Dec 12 · 4032×3024",
                            "selected": True,
                        }
                    ],
                },
                {
                    "kind": "status_notice",
                    "state": "interrupted",
                    "title": "Flight search paused cleanly",
                    "detail": "Waiting on seat preference before booking.",
                    "progress": 0.5,
                    "recoverable": True,
                    "retry_prompt": "Resume the Kyoto flight comparison.",
                },
                {
                    "kind": "receipt",
                    "label": "Sent quote confirmation to Sam",
                    "decision": "approved",
                    "status": "confirmed",
                    "decided_at": "11:40 AM",
                    "reversible_grant_tool": "send_email",
                },
            ],
        },
    }
    validated = SurfacePayload.model_validate(payload)
    assert validated.schema_version == 2
    assert validated.status == "awaiting_input"
    assert validated.task_id == 42

    bad_cases = [
        {
            "surface_id": "dup-choice",
            "title": "Dup choices",
            "root": {
                "kind": "choice_list",
                "selection_mode": "single",
                "options": [
                    {"id": "a", "label": "One", "selected": True},
                    {"id": "b", "label": "Two", "selected": True},
                ],
            },
        },
        {
            "surface_id": "bad-file",
            "title": "Bad file",
            "root": {
                "kind": "file_list",
                "items": [{"name": "Secret", "path": "../.env"}],
            },
        },
        {
            "surface_id": "bad-photo",
            "title": "Bad photo",
            "root": {
                "kind": "photo_collection",
                "items": [{"title": "Pic", "path": "/etc/passwd"}],
            },
        },
        {
            "surface_id": "bad-grant",
            "title": "Bad receipt",
            "root": {
                "kind": "receipt",
                "label": "Approved",
                "decision": "approved",
                "status": "confirmed",
                "reversible_grant_tool": "../bad",
            },
        },
        {
            "surface_id": "bad-progress",
            "title": "Bad progress",
            "progress": 1.5,
            "root": {"kind": "badge", "label": "X"},
        },
    ]
    for invalid in bad_cases:
        with pytest.raises(ValidationError):
            SurfacePayload.model_validate(invalid)


def test_extract_surfaces_reconciles_lifecycle_and_revisions():
    events = [
        Event(
            id="e1",
            seq=1,
            session_id="s1",
            type="tool.call",
            created_at="2026-12-14T10:00:00Z",
            data={
                "run_id": "r1",
                "call_id": "c1",
                "tool": "present_ui",
                "args": {
                    "payload": {
                        "surface_id": "trip-work",
                        "title": "Planning Trip",
                        "status": "preparing",
                        "root": {"kind": "badge", "label": "Step 1"},
                    }
                },
            },
        ),
        Event(
            id="e2",
            seq=2,
            session_id="s1",
            type="tool.call",
            created_at="2026-12-14T10:00:05Z",
            data={
                "run_id": "r1",
                "call_id": "c2",
                "tool": "present_ui",
                "args": {
                    "payload": {
                        "surface_id": "trip-work",
                        "title": "Planning Trip",
                        "status": "working",
                        "progress": 0.4,
                        "root": {"kind": "badge", "label": "Step 2"},
                    }
                },
            },
        ),
        Event(
            id="e3",
            seq=3,
            session_id="s1",
            type="run.cancelled",
            created_at="2026-12-14T10:00:10Z",
            data={
                "run_id": "r1",
                "uncertain_tools": ["draft_reply"],
                "reason": "Interrupted during calendar lookup.",
            },
        ),
    ]
    surfaces = extract_surfaces(events)
    assert len(surfaces) == 1
    assert surfaces[0]["created_seq"] == 1
    assert surfaces[0]["seq"] == 2
    assert surfaces[0]["revision"] == 2
    assert surfaces[0]["status"] == "interrupted"
    assert surfaces[0]["error"] == "Interrupted during calendar lookup."


@pytest.fixture
async def ui_server(tmp_path, monkeypatch):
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
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as client:
            yield client, headers, created[0].hub.log
    finally:
        gateway.close()


async def test_workspace_open_and_reveal_enforce_containment(tmp_path, monkeypatch, ui_server):
    client, headers, _ = ui_server
    data_dir = tmp_path / "data"
    ws = workspace_root(data_dir)
    notes_dir = ws / "notes"
    notes_dir.mkdir()
    quote = notes_dir / "quote.pdf"
    quote.write_bytes(b"%PDF-1.4\n")
    script = notes_dir / "run.command"
    script.write_text("#!/bin/sh\n")
    escape = tmp_path / "secret.pdf"
    escape.write_bytes(b"%PDF-1.4\n")
    (notes_dir / "link.pdf").symlink_to(escape)

    opened_calls: list[list[str]] = []

    async def fake_open(args: list[str]) -> bool:
        opened_calls.append(args)
        return True

    monkeypatch.setattr("bud.apps.available", lambda: True)
    monkeypatch.setattr("bud.core.server.apps_available", lambda: True)
    monkeypatch.setattr("bud.apps.run_open", fake_open)
    monkeypatch.setattr("bud.core.server.run_open", fake_open)

    assert (
        await client.post("/workspace/open", json={"path": "notes/quote.pdf"})
    ).status_code == 401
    ok_open = await client.post(
        "/workspace/open", json={"path": "notes/quote.pdf"}, headers=headers
    )
    assert ok_open.status_code == 200
    assert ok_open.json() == {"ok": True}
    copy = Path(opened_calls[0][-1])
    assert copy.is_relative_to(data_dir / "open-copies")
    assert copy.read_bytes() == quote.read_bytes()

    ok_reveal = await client.post("/workspace/reveal", json={"path": "notes"}, headers=headers)
    assert ok_reveal.status_code == 200
    assert opened_calls[1] == ["-R", str(notes_dir)]

    bad_type = await client.post(
        "/workspace/open", json={"path": "notes/run.command"}, headers=headers
    )
    assert bad_type.status_code == 422

    bad_symlink = await client.post(
        "/workspace/open", json={"path": "notes/link.pdf"}, headers=headers
    )
    assert bad_symlink.status_code == 404

    bad_escape = await client.post(
        "/workspace/reveal", json={"path": "../secret.pdf"}, headers=headers
    )
    assert bad_escape.status_code == 404
    (notes_dir / "hardlink.pdf").hardlink_to(escape)
    (ws / "alias").symlink_to(notes_dir)
    for path in ("alias/quote.pdf", "notes/hardlink.pdf", "notes/link.pdf", ".env"):
        response = await client.post("/workspace/reveal", json={"path": path}, headers=headers)
        assert response.status_code == 404
    assert len(opened_calls) == 2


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
        assert surfaces[0]["status"] == "completed"

        snap = snapshot("owner", events)
        assert len(snap.surfaces) == 1
        assert snap.surfaces[0].surface_id == "budget-card"


async def test_server_exposes_persisted_surfaces_on_session_and_home(ui_server):
    client, headers, log = ui_server
    assert (await client.get("/home")).status_code == 401
    assert (await client.get("/home", headers=headers)).json() == {"surfaces": []}
    session = (await client.post("/sessions/primary", headers=headers)).json()["session_id"]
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


async def test_home_ignores_retried_and_superseded_surface_updates(ui_server):
    client, headers, log = ui_server
    session = (await client.post("/sessions/primary", headers=headers)).json()["session_id"]
    for run in ("original", "retry", "edited"):
        log.append(session, "user.message", {"message_id": run, "run_id": run, "text": run})
        call = {"run_id": run, "call_id": "c1", "tool": "present_ui"}
        payload = {**_sample_payload(), "title": run}
        log.append(session, "tool.call", {**call, "args": {"payload": payload}})
        outcome = "retried" if run == "retry" else "success"
        log.append(session, "tool.result", {**call, "outcome": outcome})
    log.append(
        session,
        "user.message",
        {"message_id": "replacement", "supersedes_message_id": "edited", "text": "new"},
    )
    for url in ("/home", f"/sessions/{session}"):
        doc = (await client.get(url, headers=headers)).json()
        assert [(s["title"], s["revision"]) for s in doc["surfaces"]] == [("original", 1)]
