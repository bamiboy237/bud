"""Capability setup: the registry, the tool, and the events a setup card needs.

Whatever a task needs but bud lacks — an account, a messaging feed, a provider
sign-in — surfaces as a card the person can act on inside their conversation,
never as a `run /connect` dead end (rubric §7). The registry maps a capability
id to its initiation and status check; the model calls `setup_capability` and
the journaled `capability.*` events render as cards on every interface. A
future capability (messaging, skills source) is one `register` call — nothing
else learns about it.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from typing import Any, Literal
from uuid import uuid4

from pydantic import BaseModel, Field, model_validator
from pydantic_ai import RunContext
from pydantic_ai.toolsets import FunctionToolset

from bud.composio.binding import ConnectionError, valid_toolkit
from bud.composio.connection import Connections
from bud.core.events import EventType
from bud.core.hub import Hub
from bud.core.projection import (
    TERMINAL_SETUP_STATUSES,
    PendingSetup,
    pending_setups,
    setup_status_version,
)

SetupState = Literal["waiting", "connected", "failed"]


class SetupInitiation(BaseModel):
    """What a person finishes: one sign-in link, or steps the chat lists."""

    kind: Literal["url", "steps"]
    url: str | None = None
    steps: list[str] = Field(default_factory=list)

    @model_validator(mode="after")
    def _shape_matches_kind(self) -> SetupInitiation:
        if self.kind == "url" and not self.url:
            raise ValueError("a url initiation needs its sign-in link")
        if self.kind == "steps" and not self.steps:
            raise ValueError("a steps initiation needs its steps")
        return self


class SetupStatus(BaseModel):
    """One card state: waiting on the person, connected, or failed with why."""

    state: SetupState
    reason: str | None = None


@dataclass(frozen=True)
class SetupEntry:
    """One capability the model can offer to set up in place."""

    label: str
    kind: Literal["url", "steps"]
    initiate: Callable[[], SetupInitiation]
    status: Callable[[], SetupStatus]


class SetupRegistry:
    """Capability id → label, initiate, and status check.

    ``fallback`` builds an entry on demand for a capability bud did not ship, such as an app
    the model discovered in Composio's catalog.
    """

    def __init__(self, fallback: Callable[[str], SetupEntry | None] | None = None) -> None:
        self._entries: dict[str, SetupEntry] = {}
        self._fallback = fallback

    def register(self, capability: str, entry: SetupEntry) -> None:
        """Add one setup-able capability; the card UX comes for free."""
        if not capability or capability != capability.strip().lower():
            raise ValueError(f"Capability ids are plain lowercase ids: {capability!r}.")
        if capability in self._entries:
            raise ValueError(f"{capability!r} is already registered.")
        self._entries[capability] = entry

    def entry(self, capability: str) -> SetupEntry | None:
        found = self._entries.get(capability)
        if found is not None:
            return found
        return self._fallback(capability) if self._fallback is not None else None

    def capabilities(self) -> list[str]:
        return sorted(self._entries)


class SetupJournal:
    """Setup events are journaled through the session log; never a side channel.

    The toolset is built into the harness before the event log and hub exist,
    so bind() is the seam that hands the hub over afterwards.
    """

    def __init__(self) -> None:
        self._hub: Hub | None = None
        self._on_wakeup: Callable[[str], None] | None = None

    def bind(self, hub: Hub, *, on_wakeup: Callable[[str], None] | None = None) -> None:
        self._hub = hub
        self._on_wakeup = on_wakeup

    @property
    def _live(self) -> Hub:
        if self._hub is None:
            raise RuntimeError("The setup journal is not bound to the event hub yet.")
        return self._hub

    def publish(self, session_id: str, type: EventType, data: dict[str, Any], *, key: str) -> None:
        self._live.publish_once(session_id, type, data, key=key)

    def show_live(self, session_id: str, type: EventType, data: dict[str, Any]) -> None:
        """Deliver data to the streams open now and store nothing."""
        self._live.broadcast(session_id, type, data)

    def pending(self, session_id: str) -> dict[str, PendingSetup]:
        """The session's setup cards that still need the person, by id."""
        events = self._live.log.read(session_id)
        return {card.capability: card for card in pending_setups(events)}

    def status_version(self, session_id: str, capability: str) -> str | None:
        return setup_status_version(self._live.log.read(session_id), capability)

    def update_status(
        self,
        session_id: str,
        data: dict[str, Any],
        version: str | None,
        *,
        key: str,
        origin: dict[str, Any] | None = None,
    ) -> bool:
        applied = self._live.log.update_setup_status(
            session_id, data, version, key=key, origin=origin
        )
        if applied:
            self._live.wake(session_id)
            if data.get("status") in TERMINAL_SETUP_STATUSES and self._on_wakeup is not None:
                self._on_wakeup(session_id)
        return applied


def check_setup(
    entry: SetupEntry,
    journal: SetupJournal,
    session: str,
    capability: str,
    *,
    key: str,
    refresh: Callable[[], None] | None = None,
) -> dict[str, Any]:
    """Recheck a card and load connected tools, without issuing another sign-in link."""
    version = journal.status_version(session, capability)
    try:
        status = entry.status()
    except ConnectionError as exc:
        status = SetupStatus(state="failed", reason=str(exc))
    data: dict[str, Any] = {
        "capability": capability,
        "label": entry.label,
        "status": status.state,
    }
    if status.reason:
        data["reason"] = status.reason
    if status.state == "connected" and refresh is not None:
        try:
            refresh()
        except ConnectionError as exc:
            return {
                **data,
                "status": "failed",
                "reason": str(exc),
                "note": "Do not reconnect the account. Follow the reason above.",
            }
    if not journal.update_status(session, data, version, key=key):
        current = journal.pending(session).get(capability)
        return {
            "capability": capability,
            "label": entry.label,
            "status": current.status if current is not None else "cancelled",
            **({"reason": current.reason} if current is not None and current.reason else {}),
        }
    if status.state == "waiting":
        return {
            **data,
            "note": "The person has not finished the sign-in yet. The card keeps "
            "its link; ask them to finish in their browser, then check again.",
        }
    if status.state == "connected":
        return {
            **data,
            "note": "The capability is connected. Its tools load for the next "
            "turn. End this turn so Bud can wake up with the new tools and continue.",
        }
    return data


def setup_tool(
    registry: SetupRegistry, journal: SetupJournal, *, refresh: Callable[[], None] | None = None
) -> Callable[[RunContext[None], str], dict[str, Any]]:
    """The model-facing half of the machinery: one tool over the whole registry."""

    def setup_capability(ctx: RunContext[None], capability: str) -> dict[str, Any]:
        """Start a capability setup the person finishes in place, or recheck one already waiting.

        Call it the moment a missing or disconnected capability — an account,
        messaging, a provider — blocks the task, instead of telling the person
        to run a command: their chat gets an actionable card with the sign-in
        link or the steps, and the person authorizes in their browser.
        Initiation is metadata only; no approval is requested. While the card
        waits, another call rechecks and settles it. Once it is connected, the
        app's tools load for the next message; no restart is needed.

        Args:
            capability: The capability id, such as gmail, calendar, or a discovered app slug.
        """
        session = str((ctx.metadata or {}).get("bud_session_id") or "")
        if not session:
            raise RuntimeError("setup_capability runs only inside a bud session.")
        entry = registry.entry(capability)
        if entry is None:
            known = ", ".join(registry.capabilities())
            return {
                "error": f"bud has no setup for '{capability}'. Capabilities that can be "
                f"set up now: {known}. Call setup_capability with one of those, or say "
                "plainly that the capability is unavailable today."
            }
        key = f"{ctx.run_id}:setup:{ctx.tool_call_id}"
        card = journal.pending(session).get(capability)
        if card is not None and card.status == "waiting":
            # The card is up: a new call rechecks it, never hands out a second link.
            return check_setup(entry, journal, session, capability, key=key, refresh=refresh)
        setup_id = uuid4().hex
        origin = (ctx.metadata or {}).get("bud_origin")
        origin_data = {"origin": origin} if isinstance(origin, dict) else {}
        try:
            initiation = entry.initiate()
        except ConnectionError as exc:
            reason = str(exc) or "bud could not start the sign-in. Try again."
            journal.publish(
                session,
                "capability.setup",
                {
                    "setup_id": setup_id,
                    "capability": capability,
                    "label": entry.label,
                    "kind": entry.kind,
                    "status": "failed",
                    "reason": reason,
                    **origin_data,
                },
                key=key,
            )
            return {"error": reason, "capability": capability, "label": entry.label}
        data: dict[str, Any] = {
            "setup_id": setup_id,
            "capability": capability,
            "label": entry.label,
            "kind": initiation.kind,
        }
        if initiation.kind == "url":
            data["url"] = initiation.url
        else:
            data["steps"] = list(initiation.steps)
        data["status"] = "waiting"
        # The sign-in link is single-use and grants access to an account, so it never enters
        # the journal, the model's input, or status metadata. The journaled card says a link
        # is waiting; the link itself goes once, live, to the owner's open streams. A client
        # that connects later gets the card without it, and /connect issues a fresh link.
        link = data.pop("url", None)
        journal.publish(session, "capability.setup", {**data, **origin_data}, key=key)
        if link is not None:
            journal.show_live(session, "capability.setup", {**data, "url": link})
        note = (
            "The person's chat shows a setup card with the sign-in link. Ask them to "
            "finish the sign-in in their browser, then check again."
            if initiation.kind == "url"
            else "The person's chat shows a setup card with the steps. Ask them to "
            "finish them, then check again."
        )
        return {
            "capability": capability,
            "label": entry.label,
            "kind": initiation.kind,
            "status": "waiting",
            "note": note,
        }

    return setup_capability


def build_setup_toolset(
    registry: SetupRegistry, journal: SetupJournal, *, refresh: Callable[[], None] | None = None
) -> FunctionToolset[None]:
    """Registration for the harness: the setup tool as one toolset.

    ``refresh`` runs when a card settles as connected, so the new app's tools load without
    a restart.
    """
    return FunctionToolset([setup_tool(registry, journal, refresh=refresh)])


# Remote statuses a card reads as still waiting on the person.
_REMOTE_WAITING = frozenset({"CONNECT_REQUESTED", "INITIATED", "INITIALIZING", "NOT_CONNECTED"})
# Every failure sentence ends in the recovery move the person can take.
_REMOTE_FAILED = {
    "FAILED": "The {label} sign-in failed. Connect {label} again to give bud access.",
    "EXPIRED": "The {label} connection expired. Connect {label} again to give bud access.",
    "REVOKED": "{label} access was revoked. Connect {label} again to give bud access.",
    "DISABLED": "The {label} account is disabled. Connect {label} again to give bud access.",
    "INACTIVE": "The {label} connection is inactive. Connect {label} again to give bud access.",
}
_UNAVAILABLE = (
    "The {label} connection could not be checked. Inspect it with /connections, "
    "then connect {label} again to give bud access."
)


def _composio_entry(connections: Connections, toolkit: str, label: str) -> SetupEntry:
    """One account capability on the existing Connections surface.

    The initiation opens the sign-in session only when actually called — the
    human authorizes in the browser, never in chat.
    """

    def initiate() -> SetupInitiation:
        return SetupInitiation(kind="url", url=connections.connect(toolkit))

    def status() -> SetupStatus:
        remote = connections.statuses().get(toolkit, "NOT_CONNECTED")
        if remote == "ACTIVE":
            return SetupStatus(state="connected")
        if remote in _REMOTE_WAITING:
            key = connections.settings.composio_api_key
            if key is None or not key.get_secret_value().strip():
                return SetupStatus(
                    state="failed",
                    reason="Add COMPOSIO_API_KEY in Settings → Integrations, then try again.",
                )
            return SetupStatus(state="waiting")
        reason = (_REMOTE_FAILED.get(remote, _UNAVAILABLE)).format(label=label)
        return SetupStatus(state="failed", reason=reason)

    return SetupEntry(label=label, kind="url", initiate=initiate, status=status)


def _discovered_entry(connections: Connections, slug: str) -> SetupEntry | None:
    """One app from Composio's catalog, set up exactly like the shipped ones."""
    if not valid_toolkit(slug):
        return None
    return _composio_entry(connections, slug, slug.replace("_", " ").title())


def setup_registry(connections: Connections) -> SetupRegistry:
    """The capabilities bud can set up today, plus any app the model discovers."""
    registry = SetupRegistry(fallback=lambda slug: _discovered_entry(connections, slug))
    registry.register("gmail", _composio_entry(connections, "gmail", "Gmail"))
    registry.register("calendar", _composio_entry(connections, "googlecalendar", "Calendar"))
    return registry
