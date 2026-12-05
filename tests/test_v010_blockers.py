"""Offline regression coverage for the V0.1.0 backend release blockers."""

import asyncio
import os
import runpy
import stat
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock

import httpx
import pytest
from pydantic import SecretStr
from pydantic_ai.messages import ModelResponse, ToolCallPart

from bud import browser, cli
from bud.composio.connection import Connections
from bud.config import Settings, get_settings
from bud.core import server
from bud.core.handoff_client import connection
from bud.core.onboarding import MANAGED_KEYS, resolve_config_env_path, write_env_updates
from bud.core.projection import RoutineDestination
from bud.core.runner import Runner
from bud.evals import sim
from bud.release import service, updater
from tests.runner_support import running_bud


def test_loopback_clients_bypass_proxy_and_stop_at_redirect(tmp_path, monkeypatch, capsys):
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            body = b'{"tools":["test_grant"]}'
            status = {"/redirect": 302, "/runtime": 401}.get(self.path, 200)
            self.send_response(status)
            self.send_header("Location", "/unexpected")
            self.end_headers()
            self.wfile.write(body)

    for name in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"):
        monkeypatch.setenv(name, "http://127.0.0.1:9")
    monkeypatch.setenv("NO_PROXY", "")
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as listener:
        worker = threading.Thread(target=listener.serve_forever)
        worker.start()
        port = listener.server_port
        url = f"http://127.0.0.1:{port}"
        try:
            (tmp_path / "auth").mkdir()
            (tmp_path / "auth" / "owner.token").write_text("test-token")
            sim._save(tmp_path, {"port": port})
            with connection(url, "test-token") as handoff, sim._client(tmp_path) as eval_client:
                for client in (handoff, eval_client):
                    assert client.get("/ok").status_code == 200
                    assert client.get("/redirect").status_code == 302

            assert service._default_runtime_fetcher(f"{url}/service", "token") == {
                "tools": ["test_grant"]
            }
            cli.grants("list", None, url)
            assert capsys.readouterr().out.strip() == "test_grant"

            process = Mock(pid=123, **{"poll.side_effect": [None, 1]})
            monkeypatch.setattr(sim, "stop_process_group", Mock())
            monkeypatch.setattr(sim.subprocess, "Popen", Mock(return_value=process))
            assert sim.launch_server(tmp_path, port, simulate=True) == 123
        finally:
            listener.shutdown()
            worker.join()
    assert requests == [
        "/ok",
        "/redirect",
        "/ok",
        "/redirect",
        "/service/runtime",
        "/grants",
        "/runtime",
    ]


def test_launch_server_strips_env_keys_set_to_none(tmp_path, monkeypatch):
    captured = {}

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(401)
            self.end_headers()

    def popen(*args, **kwargs):
        captured.update(kwargs["env"])
        return Mock(pid=123, **{"poll.return_value": None})

    monkeypatch.setenv("COMPOSIO_API_KEY", "live-secret")
    monkeypatch.setattr(sim.subprocess, "Popen", Mock(side_effect=popen))
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as listener:
        worker = threading.Thread(target=listener.serve_forever)
        worker.start()
        try:
            assert (
                sim.launch_server(
                    tmp_path, listener.server_port, simulate=True, env={"COMPOSIO_API_KEY": None}
                )
                == 123
            )
        finally:
            listener.shutdown()
            worker.join()
    assert "COMPOSIO_API_KEY" not in captured
    assert captured["DATA_DIR"] == str(tmp_path)


@pytest.mark.parametrize("mode", ["checkout", "explicit", "standalone"])
def test_onboarding_key_survives_reload(tmp_path, monkeypatch, mode):
    base = tmp_path
    if mode == "explicit":
        monkeypatch.setenv("BUD_HOME", str(tmp_path))
        monkeypatch.setenv("DATA_DIR", str(tmp_path / "custom-data"))
    elif mode == "standalone":
        monkeypatch.setattr(Path, "home", lambda: tmp_path)
        monkeypatch.delenv("DATA_DIR")
        base = tmp_path / ".bud"
        (base / "data").mkdir(parents=True)
    else:
        (tmp_path / "data").mkdir()
    path = resolve_config_env_path(get_settings())
    assert path == base / "config.env"
    write_env_updates(path, {"OPENAI_API_KEY": "offline-test"})
    get_settings.cache_clear()
    assert get_settings().openai_api_key == SecretStr("offline-test")


@pytest.mark.parametrize("simulate", [False, True])
async def test_server_resolves_state_dir_and_uses_home_browse(tmp_path, monkeypatch, simulate):
    real = tmp_path / "private"
    real.mkdir()
    alias = tmp_path / "tmp"
    alias.symlink_to(real, target_is_directory=True)
    monkeypatch.setenv("BUD_HOME", str(alias))
    settings = Settings(
        data_dir=alias / "data", openai_api_key=SecretStr("offline-test") if simulate else None
    )
    monkeypatch.setenv("WORKSPACE_DIR", str(real / "workspace"))
    settings.data_dir.mkdir()

    state_dirs = []
    workspace_tools = server.workspace_tools
    relay = browser.Relay
    relay_factory = Mock(side_effect=relay)
    monkeypatch.setattr(browser, "Relay", relay_factory)

    def build(root, state_dir, *args):
        state_dirs.append(state_dir)
        return workspace_tools(root, state_dir, *args)

    def runner(*args, **kwargs):
        kwargs["durable"] = False
        return Runner(*args, **kwargs)

    monkeypatch.setattr(server, "workspace_tools", build)
    monkeypatch.setattr(server, "Runner", runner)
    token = SecretStr("offline-owner-token")
    app = server._create_app(settings, token, None, simulate=simulate, model_id=None)
    assert state_dirs and all(path.is_relative_to(real) for path in state_dirs)
    assert relay_factory.call_args.args[0] == alias / "browse"

    for root in (tmp_path / ".bud", real):
        executable = root / "bin" / "browse"
        executable.parent.mkdir(parents=True)
        executable.touch(mode=0o700)
    monkeypatch.setattr(Path, "home", lambda: tmp_path)
    assert browser.executable() == alias / "bin" / "browse"

    if not simulate:
        from bud.core.log import EventLog

        (db,) = (settings.data_dir / "composio" / "sessions").glob("*/bud.db")
        log = EventLog(db)
        log.append("session", "session.created")
        log.append(
            "session",
            "capability.setup",
            {
                "capability": "gmail",
                "label": "Gmail",
                "kind": "url",
                "status": "failed",
                "reason": "Add a Composio key in Settings → Integrations, then try again.",
            },
        )
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=app),
            base_url="http://test",
            headers={"Authorization": f"Bearer {token.get_secret_value()}"},
        ) as client:
            for requested in (False, True):
                if requested:
                    Connections(settings).store.begin_connect("gmail")
                response = await client.post("/sessions/session/setup/gmail/check")
                assert response.status_code == 200
                assert response.json()["status"] == "failed"
                assert "Composio key" in response.json()["reason"]
                assert "Integrations" in response.json()["reason"]


async def test_routine_approval_reaches_idle_feed_once(tmp_path):
    def send_email(to: str) -> str:
        return f"Sent to {to}"

    def model(messages, info):
        return ModelResponse(parts=[ToolCallPart("send_email", {"to": "owner@example.test"})])

    async with running_bud(
        tmp_path, model, jobs=True, extra_tools=[send_email], extra_policy={"send_email": "ask"}
    ) as bud:
        feed = "owner"
        bud.log.append(feed, "session.created")
        routine = bud.runner.create_routine(
            feed_id=feed,
            title="Mail check",
            skill="attention-briefing",
            prompt="Send the report.",
            cron="0 9 * * *",
        )

        async def approval_event():
            async for event in bud.runner.hub.subscribe(feed, bud.log.last_seq(feed)):
                if event is not None and event.type == "task.approval":
                    return server.sse_frame(event)

        subscriber = asyncio.create_task(approval_event())
        await asyncio.sleep(0)
        occ = bud.runner.run_routine_now(routine.routine_id, trigger_id="mail-check")
        await bud.settle()
        frame = await asyncio.wait_for(subscriber, 2)
        assert "event: task.approval" in frame
        (approval,) = bud.runner.snapshot(feed).pending_approvals
        assert approval.approval_id in frame
        bud.runner._sync_routine_occurrence(occ.session_id)
        assert sum(event.type == "task.approval" for event in bud.log.read(feed)) == 1


async def test_routine_approval_publishes_on_destination_feed(tmp_path):
    def send_email(to: str) -> str:
        return f"Sent to {to}"

    def model(messages, info):
        return ModelResponse(parts=[ToolCallPart("send_email", {"to": "owner@example.test"})])

    async with running_bud(
        tmp_path, model, jobs=True, extra_tools=[send_email], extra_policy={"send_email": "ask"}
    ) as bud:
        feed, dest = "owner", "digests"
        bud.log.append(feed, "session.created")
        bud.log.append(dest, "session.created")
        routine = bud.runner.create_routine(
            feed_id=feed,
            title="Mail check",
            skill="attention-briefing",
            prompt="Send the report.",
            cron="0 9 * * *",
            destination=RoutineDestination(feed_id=dest),
        )

        async def approval_event():
            async for event in bud.runner.hub.subscribe(dest, bud.log.last_seq(dest)):
                if event is not None and event.type == "task.approval":
                    return server.sse_frame(event)

        subscriber = asyncio.create_task(approval_event())
        await asyncio.sleep(0)
        occ = bud.runner.run_routine_now(routine.routine_id, trigger_id="mail-check")
        await bud.settle()
        frame = await asyncio.wait_for(subscriber, 2)
        assert "event: task.approval" in frame
        assert not [event for event in bud.log.read(feed) if event.type == "task.approval"]
        bud.runner._sync_routine_occurrence(occ.session_id)
        assert sum(event.type == "task.approval" for event in bud.log.read(dest)) == 1


def test_signing_uses_valid_identities_only(tmp_path, monkeypatch):
    monkeypatch.setattr(updater.sys, "platform", "darwin")
    commands = []

    def run(command):
        commands.append(command)
        return 0, "", "Signature=adhoc" if command[:2] == ["codesign", "-dvv"] else ""

    updater._sign_app_if_needed(tmp_path, runner=run)
    assert ["security", "find-identity", "-v", "-p", "codesigning"] in commands
    assert ["codesign", "--force", "--sign", "-", str(tmp_path)] in commands


def test_dev_stack_fresh_scrubs_managed_keys_from_server_and_app_envs(tmp_path, monkeypatch):
    script = Path(__file__).resolve().parents[1] / "scripts" / "dev-stack"
    up = runpy.run_path(str(script))["up"]
    data = tmp_path / "stack" / "data"
    launch = Mock(return_value=123)
    app = Mock(return_value=SimpleNamespace(pid=124))
    monkeypatch.setattr("subprocess.Popen", app)
    monkeypatch.setattr("subprocess.run", Mock())
    monkeypatch.setenv("COMPOSIO_API_KEY", "live-secret")
    up.__globals__.update(
        ROOT=tmp_path,
        DATA=data,
        STATE=data.parent / "state.json",
        launch_server=launch,
        snapshot_bindings=Mock(side_effect=AssertionError("Fresh mode cannot snapshot accounts")),
    )
    up(False, True, fresh=True)
    assert launch.call_args.kwargs["simulate"] is False
    server_env = launch.call_args.kwargs["env"]
    assert server_env["BUD_HOME"] == str(data)
    assert all(server_env.get(key.env_name) is None for key in MANAGED_KEYS)
    app_env = app.call_args.kwargs["env"]
    assert app_env["BUD_HOME"] == str(data)
    assert app_env["DATA_DIR"] == str(data)
    assert all(key.env_name not in app_env for key in MANAGED_KEYS)
    assert not (data / "config.env").exists()


def test_dev_stack_up_copies_dot_env_with_owner_only_mode(tmp_path, monkeypatch):
    script = Path(__file__).resolve().parents[1] / "scripts" / "dev-stack"
    up = runpy.run_path(str(script))["up"]
    data = tmp_path / "stack" / "data"
    (tmp_path / ".env").write_text("OPENAI_API_KEY=checkout-key\n")
    launch = Mock(return_value=123)
    app = Mock(return_value=SimpleNamespace(pid=124))
    monkeypatch.setattr("subprocess.Popen", app)
    monkeypatch.setattr("subprocess.run", Mock())
    chmods = []
    real_chmod = os.chmod

    def chmod(path, mode):
        chmods.append((path, mode))
        real_chmod(path, mode)

    monkeypatch.setattr(os, "chmod", chmod)
    up.__globals__.update(
        ROOT=tmp_path,
        DATA=data,
        STATE=data.parent / "state.json",
        launch_server=launch,
        snapshot_bindings=Mock(),
    )
    up(False, True, fresh=False)
    config = data / "config.env"
    assert config.read_text() == "OPENAI_API_KEY=checkout-key\n"
    assert stat.S_IMODE(config.stat().st_mode) == 0o600
    assert chmods == [(config, 0o600)]
