"""Offline checks for the desktop ChatGPT OAuth exchange and live activation."""

import asyncio
from pathlib import Path

import httpx
import pytest
from pydantic import SecretStr
from pydantic_ai.providers.openai_chatgpt import OpenAIChatGPTCredentials

from bud.config import Settings
from bud.core.onboarding import ChatGPTLoginManager, DefaultModelChoice
from bud.core.runner import Runner
from bud.core.server import _create_app
from bud.gateway import build_gateway
from bud.gateway.chatgpt import ChatGPTStore


def credentials(name: str) -> OpenAIChatGPTCredentials:
    return OpenAIChatGPTCredentials(
        client_id=f"{name}-client",
        access_token=f"{name}-access",
        refresh_token=f"{name}-refresh",
        scope="openid profile email chatgpt.tokens.use.direct",
    )


async def refresh(store: ChatGPTStore) -> list[dict[str, str]]:
    models = [{"slug": "gpt-6.3-test", "display_name": "Offline test model"}]
    store.save_state({**store.state(), "models": models, "selected_model": models[0]["slug"]})
    return models


def make_manager(tmp_path: Path, **kwargs):
    callback = asyncio.get_running_loop().create_future()

    class Flow:
        def __init__(self, **_kwargs):
            pass

        def authorization_url(self, **_kwargs) -> str:
            return "https://auth.openai.com/oauth/authorize"

        async def exchange_code_from_callback(self) -> OpenAIChatGPTCredentials:
            return await callback

    async def listener(_task):
        pass

    return ChatGPTLoginManager(
        tmp_path, flow_factory=Flow, wait_listener=listener, **kwargs
    ), callback


def assert_sanitized(snapshot: dict) -> None:
    for sensitive in ("-access", "-refresh", "private exception"):
        assert sensitive not in str(snapshot)


@pytest.fixture
def without_proxy(monkeypatch: pytest.MonkeyPatch):
    for name in ("ALL_PROXY", "HTTP_PROXY", "HTTPS_PROXY"):
        monkeypatch.delenv(name, raising=False)
        monkeypatch.delenv(name.lower(), raising=False)


async def test_login_waits_for_gateway_and_is_still_active_after_relaunch(
    tmp_path: Path, without_proxy
):
    allow_refresh = asyncio.Event()
    refresh_started = asyncio.Event()
    activated = []
    settings = Settings(_env_file=None, data_dir=tmp_path, workspace_dir=tmp_path / "workspace")

    async def delayed_refresh(store):
        refresh_started.set()
        await allow_refresh.wait()
        return await refresh(store)

    def activate():
        gateway = build_gateway(settings)
        try:
            activated.extend(gateway.selectable_models())
        finally:
            gateway.close()

    manager, callback = make_manager(tmp_path, refresh_fn=delayed_refresh, on_complete=activate)
    assert manager.snapshot()["status"] == "idle"
    assert (await manager.start())["status"] == "waiting"
    callback.set_result(credentials("new"))
    await asyncio.wait_for(refresh_started.wait(), 2)
    connecting = manager.snapshot()
    assert connecting["status"] == "connecting"
    assert not connecting["connected"] and connecting["url"] is None
    assert not ChatGPTStore(tmp_path).connected
    assert not activated
    allow_refresh.set()
    await manager._auth_task
    assert manager.snapshot()["status"] == "connected"
    assert "openai-chatgpt:gpt-6.3-test" in activated
    assert_sanitized(manager.snapshot())
    await manager.shutdown()
    relaunched = ChatGPTLoginManager(tmp_path)
    assert relaunched.snapshot()["status"] == "connected"
    assert (tmp_path / "chatgpt" / "credentials.json").stat().st_mode & 0o777 == 0o600


async def test_catalog_failure_can_retry_after_relaunch_without_oauth(tmp_path: Path):
    async def failed(_store):
        raise RuntimeError("private exception")

    manager, callback = make_manager(tmp_path, refresh_fn=failed)
    await manager.start()
    callback.set_result(credentials("new"))
    await manager._auth_task
    snapshot = manager.snapshot()
    assert snapshot["status"] == "error" and snapshot["retry_available"]
    assert not snapshot["connected"] and not ChatGPTStore(tmp_path).connected
    assert_sanitized(snapshot)
    await manager.shutdown()

    relaunched = ChatGPTLoginManager(tmp_path, refresh_fn=refresh)
    assert relaunched.snapshot()["retry_available"]
    assert (await relaunched.retry())["status"] == "connecting"
    assert relaunched._auth_task is not None
    await relaunched._auth_task
    assert relaunched.snapshot()["status"] == "connected"
    assert not relaunched.snapshot()["retry_available"]


async def test_cancel_reconnect_preserves_previous_account(tmp_path: Path):
    store = ChatGPTStore(tmp_path)
    await store.save(credentials("original"))
    await refresh(store)
    store.close()
    manager, callback = make_manager(tmp_path, refresh_fn=refresh)
    assert (await manager.start())["status"] == "waiting"
    assert (await manager.cancel())["status"] == "connected"
    assert callback.cancelled()
    try:
        assert (await store.load()).access_token == "original-access"
    finally:
        store.close()


async def test_activation_failure_keeps_original_account_and_allows_retry(tmp_path: Path):
    store = ChatGPTStore(tmp_path)
    await store.save(credentials("original"))
    await refresh(store)
    store.close()
    fail = True

    def activate():
        if fail:
            raise RuntimeError("private exception")

    manager, callback = make_manager(tmp_path, refresh_fn=refresh, on_complete=activate)
    await manager.start()
    callback.set_result(credentials("new"))
    await manager._auth_task
    assert manager.snapshot()["status"] == "error"
    try:
        assert (await store.load()).access_token == "original-access"
    finally:
        store.close()
    fail = False
    await manager.retry()
    await manager._auth_task
    assert manager.snapshot()["status"] == "connected"
    try:
        assert (await store.load()).access_token == "new-access"
    finally:
        store.close()


async def test_callback_expiry_can_restart(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    monkeypatch.setattr("bud.core.onboarding.LOGIN_TIMEOUT_SECONDS", 0)
    manager, callback = make_manager(tmp_path, refresh_fn=refresh)
    await manager.start()
    await manager._auth_task
    assert callback.cancelled()
    assert manager.snapshot()["status"] == "error"
    assert not manager.snapshot()["retry_available"]
    assert (await manager.cancel())["status"] == "idle"


async def test_desktop_http_routes_retry_live_and_preserve_account_on_failed_logout(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, without_proxy
):
    settings = Settings(_env_file=None, data_dir=tmp_path / "data", workspace_dir=tmp_path / "ws")
    token = "offline-chatgpt-test-owner-" + "x" * 32
    runners: list[Runner] = []

    def nondurable_runner(*args, **kwargs):
        kwargs["durable"] = False
        runner = Runner(*args, **kwargs)
        runners.append(runner)
        return runner

    monkeypatch.setattr("bud.core.server.Runner", nondurable_runner)
    app = _create_app(settings, SecretStr(token), None, simulate=False, model_id=None)
    manager: ChatGPTLoginManager = app.state.chatgpt_login
    fake, callback = make_manager(settings.data_dir, refresh_fn=refresh)
    monkeypatch.setattr(manager, "_flow_factory", fake._flow_factory)
    monkeypatch.setattr(manager, "_wait_listener", fake._wait_listener)
    monkeypatch.setattr(manager, "_refresh_fn", refresh)

    write = DefaultModelChoice.write
    fail_write = True

    def flaky_write(choice: DefaultModelChoice, model: str | None) -> None:
        if fail_write:
            raise OSError("private exception")
        write(choice, model)

    monkeypatch.setattr(DefaultModelChoice, "write", flaky_write)
    try:
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=app),
            base_url="http://test",
            headers={"Authorization": f"Bearer {token}"},
        ) as client:
            assert (await client.get("/runtime")).json()["needs_onboarding"]
            started = await client.post("/onboarding/chatgpt/start")
            assert started.status_code == 200
            assert started.json()["chatgpt"]["status"] == "waiting"
            callback.set_result(credentials("new"))
            assert manager._auth_task is not None
            await manager._auth_task
            failed = (await client.get("/onboarding")).json()
            assert failed["needs_onboarding"]
            assert failed["active_model"] is None
            assert failed["chatgpt"]["retry_available"]
            assert_sanitized(failed)
            assert not ChatGPTStore(settings.data_dir).connected

            fail_write = False
            retrying = await client.post("/onboarding/chatgpt/retry")
            assert retrying.json()["chatgpt"]["status"] == "connecting"
            await manager._auth_task
            done = (await client.get("/onboarding")).json()
            assert not done["needs_onboarding"]
            assert done["chatgpt"]["status"] == "connected"
            assert done["active_model"] == "openai-chatgpt:gpt-6.3-test"
            assert done["default_model"] == done["active_model"]

            fail_write = True
            assert (await client.post("/onboarding/chatgpt/logout")).status_code == 503
            preserved = (await client.get("/onboarding")).json()
            assert preserved["chatgpt"]["status"] == "connected"
            assert preserved["active_model"] == done["active_model"]
            fail_write = False
            logout = await client.post("/onboarding/chatgpt/logout")
            assert logout.status_code == 200
            assert logout.json()["needs_onboarding"]
            assert logout.json()["chatgpt"]["status"] == "idle"
    finally:
        await manager.shutdown()
        await runners[0].stop()
        runners[0].gateway.close()


async def test_cancel_during_model_fetch_keeps_running_account(tmp_path: Path):
    store = ChatGPTStore(tmp_path)
    await store.save(credentials("original"))
    await refresh(store)
    store.close()
    fetching = asyncio.Event()
    activated = []

    async def held_refresh(_store):
        fetching.set()
        await asyncio.Event().wait()
        pytest.fail("Canceled catalog fetch resumed")

    manager, callback = make_manager(
        tmp_path, refresh_fn=held_refresh, on_complete=lambda: activated.append(True)
    )
    await manager.start()
    callback.set_result(credentials("candidate"))
    await asyncio.wait_for(fetching.wait(), 2)
    assert manager.snapshot()["status"] == "connecting"
    assert (await manager.cancel())["status"] == "connected"
    assert not activated
    try:
        assert (await store.load()).access_token == "original-access"
    finally:
        store.close()
    assert not manager._pending_store().connected
