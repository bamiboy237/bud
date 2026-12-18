from types import SimpleNamespace
from unittest.mock import Mock

import httpx
import pytest
from pydantic import SecretStr

from bud.composio import connection
from bud.composio.binding import AccountBinding
from bud.composio.connection import ComposioSetupError, Connections
from bud.config import Settings
from bud.core import key_validation
from bud.core.key_validation import ComposioKeyError, validate_key_updates


@pytest.mark.parametrize(
    ("upstream", "code"),
    [(200, None), (401, "composio_project_key"), (403, "composio_accounts_read")],
)
async def test_composio_key_probes_required_permissions(monkeypatch, upstream, code):
    def respond(request):
        assert request.url == "https://backend.composio.dev/api/v3.1/connected_accounts?limit=1"
        assert request.method == "GET"
        assert request.headers["x-api-key"] == "ak_fixture"
        return httpx.Response(upstream, text="ak_fixture and hidden response details")

    client = httpx.AsyncClient
    monkeypatch.setattr(
        key_validation.httpx,
        "AsyncClient",
        lambda **kwargs: client(transport=httpx.MockTransport(respond), **kwargs),
    )
    if code is None:
        assert await validate_key_updates({"COMPOSIO_API_KEY": "ak_fixture"}) == {
            "COMPOSIO_API_KEY": "ak_fixture"
        }
    else:
        with pytest.raises(ComposioKeyError) as error:
            await validate_key_updates({"COMPOSIO_API_KEY": "ak_fixture"})
        assert error.value.code == code
        assert "ak_fixture" not in str(error.value)


async def test_composio_user_key_never_leaves_device(monkeypatch):
    monkeypatch.setattr(
        key_validation.httpx, "AsyncClient", lambda **_: pytest.fail("Sent the wrong key type")
    )
    with pytest.raises(ComposioKeyError) as error:
        await validate_key_updates({"COMPOSIO_API_KEY": "uak_fixture"})
    assert error.value.code == "composio_project_key"


def test_connection_missing_key_leaves_first_sign_in_available(tmp_path):
    connections = Connections(Settings(_env_file=None, data_dir=tmp_path))
    with pytest.raises(ComposioSetupError) as error:
        connections.connect("gmail")
    assert error.value.code == "composio_key_missing"
    assert connections.store.snapshot()[1] == {}
    assert connections.statuses()["gmail"] == "NOT_CONNECTED"


def test_rejected_composio_link_preserves_prior_account_and_success_installs_one(
    monkeypatch, tmp_path
):
    settings = Settings(_env_file=None, data_dir=tmp_path, composio_api_key=SecretStr("ak_fixture"))
    connections = Connections(settings)
    before = connections.store.inventory()
    connections.store.save_hosted_link(before, "gmail", "ca_old", replace_active=False)
    binding, pending = connections.store.snapshot()
    assert pending == {"gmail": "ca_old"}
    old = connections.store.accept_verified(binding, pending, {"gmail": "ca_old"}, {})
    assert isinstance(old, AccountBinding)
    first = connections.store.inventory()

    class Forbidden(Exception):
        status_code = 403

    session = Mock()
    client = Mock()
    client.create.return_value = session
    session.authorize.side_effect = Forbidden("provider mentioned ak_fixture")
    monkeypatch.setattr(connection, "Composio", lambda **kwargs: client)

    with pytest.raises(ComposioSetupError) as rejected:
        connections.connect("gmail")
    assert rejected.value.code == "composio_permissions"
    assert "ak_fixture" not in str(rejected.value)
    assert connections.store.inventory() == first

    session.authorize.side_effect = None
    session.authorize.return_value = SimpleNamespace(
        id="ca_bad", redirect_url="http://example.test"
    )
    with pytest.raises(connection.ConnectionError, match="valid sign-in link"):
        connections.connect("gmail")
    assert connections.store.inventory() == first

    session.authorize.return_value = SimpleNamespace(
        id="ca_new", redirect_url="https://example.test/sign-in"
    )
    assert connections.connect("gmail") == "https://example.test/sign-in"
    current, pending = connections.store.snapshot()
    assert current.generation == old.generation + 1
    assert current.accounts == {}
    assert pending == {"gmail": "ca_new"}
