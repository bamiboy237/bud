from pathlib import Path

import httpx
import pytest
from fastapi.testclient import TestClient

from bud.config import get_settings
from bud.core import key_validation
from bud.core.key_validation import (
    KeyCheckUnavailable,
    install_key_updates,
    validate_key_updates,
)
from bud.core.onboarding import OnboardingError, write_env_updates
from bud.core.runner import Runner
from bud.core.server import create_app

KEY = "OPENAI_API_KEY"


def mock_provider(monkeypatch, responder):
    client = httpx.AsyncClient

    def make_client(**kwargs):
        assert kwargs["follow_redirects"] is False
        assert kwargs["trust_env"] is False
        return client(transport=httpx.MockTransport(responder), **kwargs)

    monkeypatch.setattr(httpx, "AsyncClient", make_client)


async def test_verify_before_writing_then_replace_and_remove(monkeypatch, tmp_path):
    path = tmp_path / "config.env"
    write_env_updates(path, {KEY: "fixture-old"})

    def respond(request):
        assert request.url == "https://api.openai.com/v1/models"
        assert request.method == "GET"
        assert request.headers["Authorization"] == "Bearer fixture-new"
        assert path.read_text() == "OPENAI_API_KEY=fixture-old\n"
        return httpx.Response(200)

    mock_provider(monkeypatch, respond)
    changes = await validate_key_updates({KEY: " fixture-new "})
    activated = []
    install_key_updates(path, changes, activated.append)
    assert activated == [set()]
    assert path.read_text() == "OPENAI_API_KEY=fixture-new\n"
    assert path.stat().st_mode & 0o777 == 0o600

    changes = await validate_key_updates({KEY: None})
    install_key_updates(path, changes, activated.append)
    assert activated[-1] == {KEY}
    assert path.read_text() == ""


@pytest.mark.parametrize(
    ("status", "error"),
    [
        (401, OnboardingError),
        (403, OnboardingError),
        (429, KeyCheckUnavailable),
        (302, KeyCheckUnavailable),
        (503, KeyCheckUnavailable),
    ],
)
async def test_provider_failure_does_not_echo_key_or_upstream_body(monkeypatch, status, error):
    def respond(request):
        assert request.url.host == "api.openai.com"
        return httpx.Response(
            status,
            text="fixture-secret",
            headers={"Location": "https://other.test/capture"},
        )

    mock_provider(monkeypatch, respond)
    with pytest.raises(error) as caught:
        await validate_key_updates({KEY: "fixture-secret"})
    assert "fixture-secret" not in str(caught.value)
    assert type(caught.value) is error


@pytest.mark.parametrize("candidate", [" ", "\t", "strange\nkey", "⌘", "toolong" * 200])
async def test_malformed_key_is_not_a_removal_and_never_leaves_device(monkeypatch, candidate):
    def unexpected_request(_request):
        pytest.fail("A malformed key went to a provider")

    mock_provider(monkeypatch, unexpected_request)
    with pytest.raises(OnboardingError):
        await validate_key_updates({KEY: candidate})


def test_reload_failure_restores_configuration(tmp_path: Path):
    path = tmp_path / "config.env"
    path.write_bytes(b"# preserve exactly\nOPENAI_API_KEY=fixture-old\n")
    previous = path.read_bytes()

    def fail_reload(_cleared):
        assert "fixture-new" in path.read_text()
        raise OnboardingError("Could not load the new configuration.")

    with pytest.raises(OnboardingError):
        install_key_updates(path, {KEY: "fixture-new"}, fail_reload)
    assert path.read_bytes() == previous
    assert path.stat().st_mode & 0o777 == 0o600


async def test_exa_never_issues_paid_request_on_save(monkeypatch):
    def unexpected_request(_request):
        pytest.fail("Saving Exa must not make a billable request")

    mock_provider(monkeypatch, unexpected_request)
    assert await validate_key_updates({"EXA_API_KEY": "example-fixture"}) == {
        "EXA_API_KEY": "example-fixture"
    }


def test_http_key_lifecycle_hot_reloads_and_saves_for_relaunch(monkeypatch, tmp_path):
    owner_token = "local-test-token-" + "s" * 43
    monkeypatch.setenv("OWNER_TOKEN", owner_token)
    monkeypatch.setenv("BUD_HOME", str(tmp_path))
    for name in ("ALL_PROXY", "HTTP_PROXY", "HTTPS_PROXY"):
        monkeypatch.delenv(name, raising=False)
        monkeypatch.delenv(name.lower(), raising=False)
    path = tmp_path / "config.env"

    async def check_key(_client, key, value):
        assert key == KEY
        if value == "fixture-invalid":
            raise OnboardingError("The provider rejected this API key.")

    monkeypatch.setattr(key_validation, "_check_key", check_key)
    headers = {"Authorization": f"Bearer {owner_token}"}
    with TestClient(create_app(), headers=headers) as client:
        runtime = client.get("/runtime").json()
        client.headers["x-bud-scope"] = runtime["scope"]
        assert runtime["needs_onboarding"]

        bad = client.post("/onboarding/keys", json={"keys": {KEY: "fixture-invalid"}})
        assert bad.status_code == 422
        assert not path.exists()

        saved = client.post("/onboarding/keys", json={"keys": {KEY: "fixture-valid"}})
        assert saved.status_code == 200, saved.text
        assert saved.json()["keys"][KEY]["configured"] is True
        assert saved.json()["needs_onboarding"] is False
        runtime = client.get("/runtime").json()
        assert runtime["needs_onboarding"] is False
        assert "fixture-valid" not in saved.text

        invalid_rotation = client.post("/onboarding/keys", json={"keys": {KEY: "fixture-invalid"}})
        assert invalid_rotation.status_code == 422
        assert path.read_text() == "OPENAI_API_KEY=fixture-valid\n"

        def failed_preparation(*_args, **_kwargs):
            raise ValueError("private failure details")

        with monkeypatch.context() as failing:
            failing.setattr(Runner, "_build_models", failed_preparation)
            rejected = client.post("/onboarding/keys", json={"keys": {KEY: "fixture-rotation"}})
            assert rejected.status_code == 503
            assert "private failure" not in rejected.text
            assert path.read_text() == "OPENAI_API_KEY=fixture-valid\n"
            assert not client.get("/runtime").json()["needs_onboarding"]

        rotation = client.post("/onboarding/keys", json={"keys": {KEY: "fixture-rotation"}})
        assert rotation.status_code == 200
        assert rotation.json()["active_model"] == saved.json()["active_model"]

        get_settings.cache_clear()
        restarted_settings = get_settings()
        assert restarted_settings.openai_api_key is not None
        assert restarted_settings.openai_api_key.get_secret_value() == "fixture-rotation"
        removed = client.post("/onboarding/keys", json={"keys": {KEY: None}})
        assert removed.status_code == 200
        assert removed.json()["keys"][KEY]["configured"] is False
        assert removed.json()["needs_onboarding"]
