"""The account binding fence: a new app is additive, a removal or replacement is not."""

from collections.abc import Callable
from types import SimpleNamespace
from typing import cast

import pytest
from composio import Composio

from bud.composio.binding import AccountBinding, BindingStore, ConnectionError
from bud.composio.connection import Connections
from bud.composio.tools import stale_approval
from bud.config import Settings
from bud.core.events import EventType
from bud.core.log import EventLog
from bud.core.server import deny_stale


class FakeComposio:
    """Composio's connected-account reads, keyed by the ids the store holds."""

    def __init__(self, owner: str, accounts: dict[str, tuple[str, str]]) -> None:
        self.owner = owner
        self.accounts = accounts

    def get(self, *, nanoid: str):
        toolkit, status = self.accounts[nanoid]
        return SimpleNamespace(
            id=nanoid,
            user_id=self.owner,
            toolkit=SimpleNamespace(slug=toolkit),
            is_disabled=False,
            status=status,
            state=SimpleNamespace(
                model_dump=lambda: {"val": {"redirect_url": "https://example.test/sign-in"}}
            ),
        )


@pytest.fixture
def connections(tmp_path):
    settings = cast(Settings, SimpleNamespace(data_dir=tmp_path, composio_api_key=None))
    found = Connections(settings)
    remote: dict[str, tuple[str, str]] = {}
    found.client = cast(
        Callable[[], Composio],
        lambda: SimpleNamespace(connected_accounts=FakeComposio(found.user_id, remote)),
    )
    return found, remote


def connect(connections, remote, toolkit: str, account_id: str) -> None:
    attempt = connections.store.begin_connect(toolkit)
    connections.store.save_pending(attempt, toolkit, account_id)
    remote[account_id] = (toolkit, "ACTIVE")
    connections.refresh()


def test_a_new_app_does_not_fence_the_session(connections):
    found, remote = connections
    connect(found, remote, "gmail", "acct-gmail")
    binding = found.capture_binding()
    scope = found.store.session_scope(binding)

    connect(found, remote, "slack", "acct-slack")

    assert found.accounts() == {"gmail": "acct-gmail", "slack": "acct-slack"}
    assert not found.restart_required()
    assert found.store.session_scope(found.capture_binding()) == scope
    reopened = BindingStore(found.path)
    assert reopened.session_scope(reopened.snapshot()[0]) == scope
    found.assert_current_binding(binding, "gmail")


def test_cancelled_sign_in_is_not_adopted_when_the_browser_finishes(connections):
    found, remote = connections
    connect(found, remote, "googlecalendar", "acct-calendar")
    binding = found.capture_binding()
    attempt = found.store.begin_connect("slack")
    found.store.save_pending(attempt, "slack", "acct-slack")
    remote["acct-slack"] = ("slack", "ACTIVE")
    assert found.store.cancel_connect("slack")
    assert not found.store.cancel_connect("slack")
    found.refresh()
    assert found.accounts() == {"googlecalendar": "acct-calendar"}
    assert not found.restart_required()
    found.assert_current_binding(binding, "googlecalendar")


def test_reconnecting_keeps_the_chat_and_the_dispatch_fence(connections):
    found, remote = connections
    connect(found, remote, "gmail", "acct-gmail")
    binding = found.capture_binding()
    old_scope = found.store.session_scope(binding)

    connect(found, remote, "gmail", "acct-gmail")

    assert found.restart_required()
    current = found.store.snapshot()[0]
    assert found.store.session_scope(current) == old_scope
    with pytest.raises(ConnectionError):
        found.assert_current_binding(binding, "gmail")


def test_cards_asked_under_an_old_account_generation_are_denied(tmp_path):
    log = EventLog(tmp_path / "events.db")
    events: list[tuple[EventType, dict]] = [
        ("run.queued", {"run_id": "r"}),
        (
            "approval.requested",
            {
                "approval_id": "old",
                "tool": "GOOGLE_DRIVE_DELETE_FILE",
                "review": {"account_generation": 1},
            },
        ),
        (
            "approval.requested",
            {"approval_id": "new", "tool": "GMAIL_SEND_EMAIL", "review": {"account_generation": 2}},
        ),
        ("approval.requested", {"approval_id": "legacy", "tool": "workspace_create"}),
        ("approval.requested", {"approval_id": "unstamped", "tool": "SLACK_SEND_MESSAGE"}),
        ("run.waiting", {"run_id": "r"}),
    ]
    for event_type, data in events:
        log.append("chat", event_type, data)
    asked: list[tuple[str, str, bool]] = []

    def decide(session_id, approval_id, approved, origin):
        asked.append((session_id, approval_id, approved))
        return True

    assert deny_stale(log, decide, 2) == ["old", "unstamped"]
    assert [approval for _, approval, _ in asked] == ["old", "unstamped"]


def test_an_approval_from_another_generation_never_dispatches():
    current = AccountBinding("owner", 3, (("gmail", "acct-2"),))

    def ctx(metadata):
        return SimpleNamespace(tool_call_metadata=metadata)

    assert stale_approval(ctx({"review": {"account_generation": 2}}), current)  # type: ignore[arg-type]
    assert stale_approval(ctx({"account_generation": 1}), current)  # type: ignore[arg-type]
    assert not stale_approval(ctx({"review": {"account_generation": 3}}), current)  # type: ignore[arg-type]
    assert stale_approval(ctx({"approval_id": "a"}), current)  # type: ignore[arg-type]
