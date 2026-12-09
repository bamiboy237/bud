from collections.abc import Iterator
from datetime import datetime, timedelta
from pathlib import Path
from stat import S_IMODE

import pytest
from httpx import Client

from bud.config import get_settings
from bud.core.log import EventLog
from bud.harness.memory import build_memory
from bud.harness.preferences import PreferenceStore
from tests.test_server import running


@pytest.fixture
def client(tmp_path: Path) -> Iterator[Client]:
    with running(tmp_path) as server:
        assert server.client is not None
        yield server.client


def private_file(name: str) -> Path:
    path = get_settings().data_dir / name
    assert S_IMODE(path.stat().st_mode) == 0o600
    return path


def test_owner_authentication(client: Client) -> None:
    routes = [
        ("GET", "/home"),
        ("GET", "/memory"),
        ("POST", "/memory"),
        ("DELETE", "/memory/example"),
        ("GET", "/calendar/events"),
        ("POST", "/calendar/events"),
        ("GET", "/intent/suggest"),
        ("GET", "/settings"),
        ("PATCH", "/settings"),
        ("GET", "/computers"),
        ("POST", "/computers/pair"),
    ]
    for method, path in routes:
        assert (
            client.request(method, path, headers={"Authorization": "Bearer wrong"}).status_code
            == 401
        )


def test_settings_patch(client: Client) -> None:
    defaults = client.get("/settings").json()
    assert defaults["appearance"]["texture_preset"] == "cedarSmoke"
    response = client.patch(
        "/settings",
        json={
            "owner_name": "Sam",
            "approval_mode": "strict",
            "appearance": {"mode": "light", "show_pet": False},
        },
    )
    assert response.status_code == 200
    saved = response.json()
    assert saved["appearance"] == {**defaults["appearance"], "mode": "light", "show_pet": False}
    assert client.get("/settings").json() == saved
    assert client.get("/runtime").json()["approval_mode"] == "strict"
    private_file("ui_settings.json")
    assert client.patch("/settings", json={"default_model": "invalid-model"}).status_code == 422
    model = client.get("/models").json()[0]["id"]
    assert client.patch("/settings", json={"default_model": model}).json()["default_model"] == model
    assert client.patch("/settings", json={"default_model": None}).json()["default_model"] is None


@pytest.mark.asyncio
async def test_memory_notes_and_preferences(client: Client) -> None:
    scope = client.get("/runtime").json()["scope"]
    session_dir = get_settings().data_dir / "composio" / "sessions" / scope
    session_dir.mkdir(parents=True, exist_ok=True)
    path = session_dir / "memory.db"
    memory = build_memory(path, namespace="owner")
    prefs = PreferenceStore(path, memory=memory)
    await prefs.set("global", "units", "Use metric units.")
    initial = client.get("/memory").json()["items"]
    assert {item["id"] for item in initial} == {"pref:units"}
    response = client.post("/memory", json={"title": "Plants", "body": "My garden has basil."})
    assert response.status_code == 201
    note = response.json()
    assert note["scope"] == "global"
    assert note in client.get("/memory").json()["items"]
    assert note["changelog"][0]["action"] == "saved"
    private_file("about_you_log.json")
    for item_id in ("pref:units", note["id"]):
        for _ in range(2):
            assert client.delete(f"/memory/{item_id}").json() == {
                "status": "retracted",
                "id": item_id,
            }
    items = client.get("/memory").json()["items"]
    assert len(items) == 2
    assert all(item["status"] == "retracted" and not item["body"] for item in items)
    assert all(item["changelog"][-1]["action"] == "retracted" for item in items)
    assert not prefs.list_preferences()
    assert await memory.store.list_paths(prefs.memory_scope + "/about-you-", limit=10) == []
    assert client.delete("/memory/invalid").status_code == 404


def test_calendar_and_home(client: Client) -> None:
    scope = client.get("/runtime").json()["scope"]
    session_dir = get_settings().data_dir / "composio" / "sessions" / scope
    primary = client.post("/sessions/primary").json()["session_id"]
    log = EventLog(session_dir / "bud.db")
    for approval_id, tool in (("approval-1", "send_email"), ("question-1", "ask_user")):
        log.append(
            primary,
            "approval.requested",
            {
                "approval_id": approval_id,
                "tool": tool,
                "args": {},
            },
        )
    log.append(primary, "run.waiting", {"run_id": "test-run"})
    log.append(
        primary,
        "capability.setup",
        {
            "capability": "calendar",
            "label": "Connect calendar",
            "status": "error",
        },
    )
    routine = client.post(
        "/routines",
        json={
            "feed_id": primary,
            "title": "Daily briefing",
            "skill": "attention-briefing",
            "prompt": "Summarize today.",
            "cron": "0 9 * * *",
        },
    )
    assert routine.status_code == 201
    client.patch("/settings", json={"owner_name": "Sam"})
    tomorrow = datetime.now().astimezone().replace(hour=9, minute=0) + timedelta(days=1)
    response = client.post(
        "/calendar/events",
        json={
            "title": "Design review",
            "start_iso": tomorrow.isoformat(),
            "end_iso": (tomorrow + timedelta(hours=1)).isoformat(),
        },
    )
    assert response.status_code == 201
    event = response.json()
    day = client.get("/calendar/events", params={"date": tomorrow.date().isoformat()}).json()
    assert day["source"] == "local"
    assert event in day["events"]
    assert event not in client.get("/calendar/events").json()["events"]
    assert client.get("/calendar/events", params={"date": "invalid"}).status_code == 422
    assert (
        client.post(
            "/calendar/events",
            json={
                "title": "Invalid",
                "start_iso": event["end_iso"],
                "end_iso": event["start_iso"],
            },
        ).status_code
        == 422
    )
    private_file("local_calendar.json")
    home = client.get("/home").json()
    assert home["owner_name"] == "Sam"
    assert home["greeting"].endswith(", Sam.")
    assert datetime.fromisoformat(home["now_iso"]).utcoffset() is not None
    assert {item["kind"] for item in home["needs_you"]} == {"approval", "question", "setup"}
    assert {"Read a project file", "Daily briefing"} <= {
        item["title"] for item in home["suggested"]
    }
    suggestions = client.get("/intent/suggest", params={"q": "daily briefing"}).json()
    assert suggestions["suggestions"][0]["kind"] == "routine"


@pytest.mark.asyncio
async def test_intent_and_computers(client: Client) -> None:
    query = client.get("/intent/suggest", params={"q": "Draft email"}).json()
    assert query["query"] == "Draft email"
    assert query["suggestions"][0]["id"] == "action:draft-email"
    assert query["suggestions"][0]["insert_text"] == "Draft email "
    scope = client.get("/runtime").json()["scope"]
    session_dir = get_settings().data_dir / "composio" / "sessions" / scope
    memory = build_memory(session_dir / "memory.db", namespace="owner")
    prefs = PreferenceStore(session_dir / "memory.db", memory=memory)
    await memory.store.write(
        f"{prefs.memory_scope}/contacts/Alex-Rivera.md",
        "Email: alex@example.com",
        expected_version=None,
    )
    result = client.get("/intent/suggest", params={"q": "Alex Rivera"}).json()
    assert any(
        item["kind"] == "person" and item["label"].lower() == "alex rivera"
        for item in result["suggestions"]
    )
    assert client.get("/intent/suggest", params={"q": "meet with"}).json()["slots"] == [
        "WHO?",
        "WHEN?",
    ]
    computers = client.get("/computers").json()
    assert computers["data_dir"] == str(get_settings().data_dir)
    assert computers["machines"][0]["kind"] == "mac"
    assert computers["machines"][0]["connected"]
    assert computers["relay_address"] == str(client.base_url).rstrip("/")
    first = computers["pairing"]
    assert first["expires_in_seconds"] == 600
    assert all(len(part) == 3 and part.isdecimal() for part in first["code"].split("-"))
    new = client.post("/computers/pair").json()
    assert new["code"] != first["code"]
    assert client.get("/computers").json()["pairing"]["code"] == new["code"]


def test_disconnected_calendar_and_restart_persistence(tmp_path: Path) -> None:
    with running(tmp_path, accounts=True) as server:
        http = server.client
        assert http is not None
        day = http.get("/calendar/events").json()
        assert day["source"] == "not_connected"
        assert day["connected"] is False
        assert day["events"] == []
        now = datetime.now().astimezone()
        event = http.post(
            "/calendar/events",
            json={
                "title": "Local appointment",
                "start_iso": now.isoformat(),
                "end_iso": (now + timedelta(hours=1)).isoformat(),
            },
        ).json()
        note = http.post("/memory", json={"title": "Plants", "body": "My garden has basil."}).json()
        model = http.get("/models").json()[0]["id"]
        assert (
            http.patch("/settings", json={"owner_name": "Sam", "default_model": model}).status_code
            == 200
        )
    with running(tmp_path, accounts=True) as server:
        http = server.client
        assert http is not None
        assert http.get("/settings").json()["default_model"] == model
        assert http.get("/home").json()["owner_name"] == "Sam"
        calendar = http.get("/calendar/events", params={"date": now.date().isoformat()}).json()
        assert calendar["source"] == "local"
        assert calendar["events"] == [event]
        assert http.get("/memory").json()["items"] == [note]
