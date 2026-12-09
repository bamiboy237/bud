"""FastAPI app for the core.
It creates sessions, accepts messages, and streams session events as server-sent events.
`create_app` wires the log, hub, runner, and gateway together.
"""

import asyncio
import contextlib
import fcntl
import logging
import os
import re
from collections.abc import AsyncGenerator, AsyncIterator, Callable, Sequence
from contextlib import asynccontextmanager
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta
from pathlib import Path
from threading import Lock
from typing import Annotated, Any, TextIO
from uuid import uuid4

from dbos import DBOS
from fastapi import FastAPI, Header, HTTPException, Request, Response
from fastapi.responses import JSONResponse, StreamingResponse
from pydantic import BaseModel, Field, SecretStr
from pydantic_ai import ModelRetry
from pydantic_ai.toolsets import AbstractToolset, CombinedToolset, FunctionToolset

from bud import __version__, browser
from bud.apps import CHANGES as APP_CHANGES
from bud.apps import GUIDANCE as APP_GUIDANCE
from bud.apps import OPEN_IN_APP, quiet_open
from bud.apps import READS as APP_READS
from bud.apps import available as apps_available
from bud.apps import build_tools as build_app_tools
from bud.composio.binding import AccountBinding, valid_toolkit
from bud.composio.connection import ConnectionError, Connections
from bud.config import Settings, get_settings
from bud.core.auth import OwnerAuthentication, owner_token
from bud.core.background import GUIDANCE as BACKGROUND_GUIDANCE
from bud.core.background import STARTS as BACKGROUND_STARTS
from bud.core.background import TOOLS as BACKGROUND_TOOLS
from bud.core.background import Background
from bud.core.browser_delivery import local_routes
from bud.core.browser_view import BrowserView
from bud.core.composition import compose_runner
from bud.core.events import MAX_MESSAGE_CHARS, Event, MessageOrigin
from bud.core.handoff import DesktopHandoffs
from bud.core.hub import Hub
from bud.core.log import EventLog, QueueFull
from bud.core.onboarding import (
    ChatGPTLoginManager,
    OnboardingError,
    onboarding_snapshot,
    reload_settings,
    resolve_config_env_path,
    write_env_updates,
)
from bud.core.profiles import Mode, ProfileStore, apply_mode, as_mode, mode_summary
from bud.core.projection import (
    Attachment,
    RoutineBudget,
    RoutineDestination,
    Snapshot,
    parked_approvals,
    undecided_approvals,
)
from bud.core.redesign_api import register_redesign_routes
from bud.core.routines import (
    DEFAULT_APPROVAL_EXPIRY_SECONDS,
    MissedRunPolicy,
    OverlapPolicy,
    RoutineConflictError,
    RoutineNotFoundError,
    RoutineValidationError,
)
from bud.core.runner import (
    ACCOUNT_CHANGE,
    ApprovalExpired,
    DecisionRejected,
    Runner,
    StaleApproval,
    UnknownApproval,
)
from bud.core.setup import (
    SetupJournal,
    SetupRegistry,
    build_setup_toolset,
    check_setup,
    setup_registry,
)
from bud.gateway import NoModelAvailable, build_gateway
from bud.gateway.chatgpt import ChatGPTError
from bud.harness.actions import Policy
from bud.harness.agent import Harness
from bud.harness.ask import MAX_QUESTIONS, AskAnswer
from bud.harness.grants import Grants
from bud.harness.memory import build_memory
from bud.harness.operating_profile import (
    OperatingProfile,
    OperatingProfileStore,
    resolve_operating_profile,
)
from bud.harness.preferences import PreferenceStore
from bud.harness.review import ToolReviewer, build_reviewer
from bud.harness.taint import KnownAddresses
from bud.logs import guard_logs
from bud.shell import GUIDANCE as SHELL_GUIDANCE
from bud.shell import NETWORK_TOOL, SHELL_TOOLS, NetworkGrants
from bud.shell import available as shell_available
from bud.shell import build_tools as build_shell_tools
from bud.shell import runner as shell_runner
from bud.web import GUIDANCE as WEB_GUIDANCE
from bud.web import READ_TOOLS as WEB_READ_TOOLS
from bud.web import build_tools as build_web_tools
from bud.workspace import (
    ATTACHMENT_BYTES,
    DOCUMENT_TOOL,
    LOCAL_GUIDANCE,
    LOCAL_TOOLS,
    describe_local,
    document_tool,
    local_blocked,
    local_refusal,
    local_tools,
    preview_document,
    read_workspace_bytes,
    read_workspace_text,
    save_attachment,
)
from bud.workspace import GUIDANCE as WORKSPACE_GUIDANCE
from bud.workspace import READ_TOOLS as WORKSPACE_READ_TOOLS
from bud.workspace import WRITE_TOOLS as WORKSPACE_WRITE_TOOLS
from bud.workspace import build_tools as build_workspace_tools
from bud.workspace import read_capabilities as workspace_read_capabilities

logger = logging.getLogger(__name__)
# Workspace reads that never ask: the harness FileSystem tools and read_document.
FILE_READS = WORKSPACE_READ_TOOLS | {DOCUMENT_TOOL}


def _noop() -> None:
    return None


def workspace_home(settings: Settings) -> Path:
    """The folder Bud reads and writes on the owner's behalf, created on first use."""
    # An empty WORKSPACE_DIR means unset, not the current directory.
    configured = settings.workspace_dir
    if configured is None or str(configured) in ("", "."):
        configured = Path.home() / ".bud" / "workspace"
    target = configured.expanduser()
    target.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    # The parent is resolved because /tmp and /var are symlinks on macOS. The home itself is
    # not, so a symlink swapped in at that level is still refused by the workspace tools.
    home = target.parent.resolve() / target.name
    home.mkdir(exist_ok=True, mode=0o700)
    return home


def display_path(path: Path) -> str:
    """The path as the owner would type it, with ~ for their home folder."""
    try:
        return f"~/{path.relative_to(Path.home().resolve())}"
    except ValueError:
        return str(path)


class ModeRequest(BaseModel):
    mode: str


class OnboardingKeysRequest(BaseModel):
    keys: dict[str, str | None] = Field(default_factory=dict)


class NewMessage(BaseModel):
    text: str = Field(max_length=MAX_MESSAGE_CHARS)
    attachments: list[Attachment] = Field(default_factory=list, max_length=5)
    origin: MessageOrigin = Field(default_factory=MessageOrigin)
    message_id: str | None = Field(
        default=None, min_length=1, max_length=128, pattern=r"^[A-Za-z0-9_-]+$"
    )


class NewSession(BaseModel):
    session_id: str | None = Field(default=None, pattern=r"^[a-f0-9]{32}$")
    model: str | None = None


class EditMessage(BaseModel):
    text: str = Field(min_length=1, max_length=MAX_MESSAGE_CHARS)


class Decision(BaseModel):
    approved: bool
    origin: MessageOrigin = Field(default_factory=MessageOrigin)
    # Also record a standing permission for this tool, so later calls do not ask.
    remember: bool = False


class Answer(BaseModel):
    """A typed reply (`text`), or one answer per question from a card (`answers`)."""

    text: str | None = Field(default=None, min_length=1, max_length=MAX_MESSAGE_CHARS)
    answers: list[AskAnswer] | None = Field(default=None, min_length=1, max_length=MAX_QUESTIONS)
    origin: MessageOrigin = Field(default_factory=MessageOrigin)


class ConnectRequest(BaseModel):
    resume: bool = False


class NewRoutine(BaseModel):
    feed_id: str = Field(min_length=1, max_length=128)
    title: str = Field(min_length=1, max_length=120)
    skill: str = Field(min_length=1, max_length=64)
    prompt: str = Field(min_length=1, max_length=10_000)
    cron: str = Field(min_length=1, max_length=120)
    timezone: str = "UTC"
    missed_run_policy: MissedRunPolicy = "run_once"
    overlap_policy: OverlapPolicy = "skip"
    approval_expiry_seconds: int | None = Field(default=DEFAULT_APPROVAL_EXPIRY_SECONDS, ge=1)
    budget: RoutineBudget = Field(default_factory=RoutineBudget)
    destination: RoutineDestination | None = None
    source_id: str | None = Field(default=None, min_length=1, max_length=128)


class EditRoutine(BaseModel):
    title: str | None = Field(default=None, min_length=1, max_length=120)
    skill: str | None = Field(default=None, min_length=1, max_length=64)
    prompt: str | None = Field(default=None, min_length=1, max_length=10_000)
    cron: str | None = Field(default=None, min_length=1, max_length=120)
    timezone: str | None = None
    missed_run_policy: MissedRunPolicy | None = None
    overlap_policy: OverlapPolicy | None = None
    approval_expiry_seconds: int | None = Field(default=None, ge=1)
    clear_approval_expiry: bool = False
    budget: RoutineBudget | None = None
    destination: RoutineDestination | None = None


class RunNowRequest(BaseModel):
    trigger_id: str | None = Field(default=None, min_length=1, max_length=128)


class ResumeRoutineRequest(BaseModel):
    acknowledge_uncertain: bool = False


class ConfirmDeliveryRequest(BaseModel):
    receipt: str | None = Field(default=None, max_length=256)


def sse_frame(event: Event) -> str:
    # Live text has no stored position; only stored events move the reconnect cursor.
    cursor = "" if event.live else f"id: {event.seq}\n"
    return f"{cursor}event: {event.type}\ndata: {event.model_dump_json()}\n\n"


def hold_single_server_lock(path: Path) -> TextIO:
    """One server owns recovery and approval dispatch for this session database."""
    lock = path.open("w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        lock.close()
        raise SystemExit(f"Another bud server is already using {path.parent}.") from None
    except OSError:
        lock.close()
        raise
    return lock


def workspace_root(directory: Path) -> Path:
    # The data folder is resolved once, here, because /tmp and /var are symlinks on macOS and
    # the workspace walk refuses symlinks. The workspace root below it is not resolved, so a
    # symlink swapped in at that level is still refused.
    root = directory.resolve() / "workspace"
    root.mkdir(exist_ok=True, mode=0o700)
    return root


def workspace_tools(
    root: Path,
    state_dir: Path,
    reviewer: Callable[[], ToolReviewer | None],
    private: Sequence[Path] = (),
    background: Background | None = None,
) -> FunctionToolset[None]:
    """File tools, and on macOS the sandboxed shell, whose network checks use `reviewer`.
    Shell commands cannot read `private` folders, such as Bud's data and its .env."""
    grants = NetworkGrants(state_dir / "network-grants.json")
    shell = build_shell_tools(root, grants, reviewer, private) if shell_available() else []
    return FunctionToolset(
        [
            *build_workspace_tools(root, state_dir / "workspace-dispatches.jsonl"),
            document_tool(root),
            *local_tools(local_blocked(Path.home(), list(private), root)),
            *shell,
            *(background.tools() if background is not None else []),
            *(build_app_tools(root, state_dir / "open-copies") if apps_available() else []),
        ]
    )


def build_background(root: Path, state_dir: Path, private: Sequence[Path] = ()) -> Background:
    """Reminders and long commands, run by the server in run_command's sandbox. A command
    that runs for hours gets no reviewer to allow new sites: only package sites and sites the
    owner allowed. Any other site is blocked and listed in its result."""
    grants = NetworkGrants(state_dir / "network-grants.json")
    run = shell_runner(root, grants, lambda: None, private) if shell_available() else None
    return Background(state_dir / "background.db", root, run)


def deny_stale(
    log: EventLog, decide: Callable[[str, str, bool, dict], bool], generation: int
) -> list[str]:
    """Deny every waiting approval card asked under another account generation, in every chat
    and job. The cards close; the account tools also refuse such an approval at dispatch
    (bud.composio.tools.stale_approval), whether it was granted, parked, or recovered after a
    restart. An account card with no stamp, from before stamps existed, is denied too: its
    account is unknown. Returns the denied approval ids."""
    origin = {"channel": "api", "client_id": ACCOUNT_CHANGE}
    denied = []
    for session_id in log.sessions_with_requests():
        events = log.read(session_id)
        for request in undecided_approvals(events) + parked_approvals(events):
            review = request.get("review")
            stamp = review.get("account_generation") if isinstance(review, dict) else None
            if stamp == generation:
                continue
            if not isinstance(stamp, int) and not ACCOUNT_TOOL.match(str(request.get("tool"))):
                continue  # not an account tool: no account to go stale
            with contextlib.suppress(UnknownApproval, DecisionRejected):
                if decide(session_id, request["approval_id"], False, origin):
                    denied.append(request["approval_id"])
    return denied


# Account tools are named TOOLKIT_ACTION in capitals, such as GMAIL_SEND_EMAIL.
ACCOUNT_TOOL = re.compile(r"[A-Z][A-Z0-9]*_[A-Z0-9_]+")


def private_folders(settings: Settings) -> list[Path]:
    """Folders a shell command must never read: Bud's data and the folder holding its .env."""
    folders: list[Path] = [settings.data_dir]
    home = Path.home().resolve()
    cwd = Path.cwd()
    cwd_resolved = cwd.resolve()
    if cwd_resolved != home and not home.is_relative_to(cwd_resolved):
        folders.append(cwd)
    bud_home = os.environ.get("BUD_HOME", "").strip()
    if bud_home:
        candidate = Path(bud_home).expanduser()
        candidate_resolved = candidate.resolve()
        if (
            candidate_resolved != home
            and not home.is_relative_to(candidate_resolved)
            and candidate_resolved not in {path.resolve() for path in folders}
        ):
            folders.append(candidate)
    return folders


def file_guidance() -> str:
    return (
        WORKSPACE_GUIDANCE
        + LOCAL_GUIDANCE
        + (SHELL_GUIDANCE if shell_available() else "")
        + (APP_GUIDANCE if apps_available() else "")
        + BACKGROUND_GUIDANCE
    )


def allow_file_tools(policy: Policy) -> None:
    """Reads, writes in Bud's own workspace, and sandboxed commands run unasked; each new
    network site asks. Strict mode makes workspace writes ask (bud.core.profiles)."""
    policy.tools.update(dict.fromkeys(FILE_READS | SHELL_TOOLS | WORKSPACE_WRITE_TOOLS, "allow"))
    # Starting a reminder or a background command asks; auto mode hands it to the reviewer
    # (bud.core.profiles). Listing and cancelling only touch the owner's own items.
    policy.tools.update(dict.fromkeys(BACKGROUND_TOOLS - BACKGROUND_STARTS, "allow"))
    policy.tools.update(dict.fromkeys(BACKGROUND_STARTS, "ask"))
    # No "always allow": one click must not let every later start skip approval.
    policy.no_grants = policy.no_grants | BACKGROUND_STARTS
    # Mac apps: reads run unasked; changes ask, or go to the reviewer in auto mode.
    policy.tools.update(dict.fromkeys(APP_READS, "allow"))
    policy.tools.update(dict.fromkeys(APP_CHANGES, "ask"))
    # A quiet document opens unasked (harness.harmless); one whose app can reach the network
    # asks every time.
    policy.tools[OPEN_IN_APP] = "ask"
    policy.no_grants = policy.no_grants | {OPEN_IN_APP}
    policy.tools[NETWORK_TOOL] = "ask"
    # Each read outside the workspace asks, in every mode, and offers no "always allow".
    policy.tools.update(dict.fromkeys(LOCAL_TOOLS, "ask"))
    # Each new site needs its own yes: "always allow" would let Bud add any site unasked.
    policy.no_grants = policy.no_grants | {NETWORK_TOOL} | LOCAL_TOOLS


def create_app(
    *,
    model_id: str | None = None,
    operating_profile: OperatingProfile | None = None,
) -> FastAPI:
    settings = get_settings()
    token = owner_token(settings)
    settings.data_dir.mkdir(parents=True, exist_ok=True, mode=0o700)
    # This lock spans all account generations, before any live sessions, tools,
    # recovery or runners can be constructed. A scoped DB lock alone is too late.
    live_lock = hold_single_server_lock(settings.data_dir / "live-server.lock")
    try:
        return _create_app(
            settings,
            token,
            live_lock,
            model_id=model_id,
            operating_profile=operating_profile,
        )
    except BaseException:
        live_lock.close()
        raise


@dataclass
class _ServerRuntime:
    settings: Settings
    token: SecretStr
    live_lock: TextIO | None
    model_id: str | None
    active_profile: OperatingProfile
    profile_store: ProfileStore
    connections: Connections
    account_scope: str
    session_dir: Path
    db_path: Path
    workspace: Path
    relay: browser.Relay
    pairing: browser.Pairing
    browsing: bool
    consent: browser.Consent
    browser_view: BrowserView | None
    setup: SetupRegistry
    setup_journal: SetupJournal
    loaded: dict[str, Any]
    refresh_lock: Lock
    background: Background
    gateway: Any
    harness: Harness
    has_reviewer: bool
    grants: Grants
    live_mode: dict[str, Mode]
    log: EventLog
    hub: Hub
    runner: Runner
    config_env_path: Path
    chatgpt_login: ChatGPTLoginManager
    routine_wake: asyncio.Event

    def browser_toolsets(self, browse: Path | None) -> list[AbstractToolset[None]]:
        if browse is None:
            return []
        return [
            browser.toolset(browse, self.consent, self.relay, self.browser_view),
            FunctionToolset(
                browser.control_tools(self.consent, self.relay, view=self.browser_view)
            ),
        ]

    def account_toolset(
        self, binding: AccountBinding | None, browse: Path | None
    ) -> CombinedToolset[None]:
        from bud.composio.tools import build_toolset

        return CombinedToolset(
            [
                build_toolset(self.connections, binding, self.session_dir),
                build_web_tools(self.settings),
                workspace_tools(
                    self.workspace,
                    self.session_dir.expanduser().resolve(),
                    lambda: self.harness.reviewer,
                    private_folders(self.settings),
                    self.background,
                ),
                build_setup_toolset(self.setup, self.setup_journal, refresh=self.refresh_tools),
                *self.browser_toolsets(browse),
            ]
        )

    def refresh_tools(self) -> None:
        """Swap in the account tools after any change, in the same chat."""
        with self.refresh_lock:
            binding = self.connections.stored()
            browse = browser.executable() if self.browsing else None
            if (
                binding == self.loaded["binding"] == self.connections.binding
                and browse == self.loaded["browse"]
            ):
                return
            replacement = self.account_toolset(binding, browse)
            self.connections.adopt(binding)
            self.harness.swap_tools(replacement)
            previous = self.loaded["binding"]
            self.loaded.update(binding=binding, browse=browse, accounts=frozenset(binding.accounts))
            if previous is None or binding.generation != previous.generation:
                self.deny_stale_approvals(binding.generation)

    def reload_runtime_config(self, *, cleared_keys: set[str] | None = None) -> None:
        with self.refresh_lock:
            new_settings = reload_settings(
                self.settings, self.config_env_path, cleared_keys=cleared_keys
            )
            self.gateway.close()
            new_gateway = build_gateway(
                new_settings,
                providers={"openai-chatgpt", "openai", "meta", "mistral", "deepseek"},
                model_id=self.model_id,
            )
            new_reviewer = build_reviewer(new_settings)
            self.settings = new_settings
            self.gateway = new_gateway
            self.has_reviewer = new_reviewer is not None
            self.config_env_path = resolve_config_env_path(new_settings)
            self.runner.reload_gateway(new_gateway, reviewer=new_reviewer)
            apply_mode(self.harness.policy, self.live_mode["mode"], reviewer=self.has_reviewer)
            self.connections.settings = new_settings
            current_binding = self.connections.binding or self.connections.stored()
            self.harness.swap_tools(
                self.account_toolset(current_binding, self.loaded.get("browse"))
            )

    async def every_minute(self) -> None:
        loop = asyncio.get_running_loop()
        last_housekeeping = loop.time() - 60.0
        while True:
            self.routine_wake.clear()
            now_mono = loop.time()
            if now_mono - last_housekeeping >= 60.0:
                last_housekeeping = now_mono
                try:
                    deleted = await self.harness.results.prune()
                    if deleted:
                        logger.info("Removed %d expired temporary tool results", deleted)
                except Exception:
                    logger.exception("Temporary tool-result cleanup failed")
                try:
                    await asyncio.to_thread(self.runner.watch_jobs)
                except Exception:
                    logger.exception("Checking for stalled jobs failed")
            try:
                self.runner.tick_routines()
            except Exception:
                logger.exception("Routine tick failed")
            delay = min(self.runner.next_routine_delay(default_seconds=30.0), 30.0)
            with contextlib.suppress(TimeoutError):
                await asyncio.wait_for(self.routine_wake.wait(), timeout=delay)

    @asynccontextmanager
    async def lifespan(self, _: FastAPI) -> AsyncGenerator[None]:
        lock = self.live_lock or hold_single_server_lock(self.db_path.with_suffix(".lock"))
        cleanup = None
        try:
            self.hub.bind_loop()
            DBOS(
                config={
                    "name": "bud",
                    "system_database_url": "sqlite:///"
                    + str(self.db_path.with_name("runtime.db").resolve()),
                    "executor_id": "bud-core",
                    "application_version": self.runner.version,
                    "enable_otlp": False,
                    "log_level": "WARNING",
                }
            )
            guard_logs()
            DBOS.launch()
            if self.connections.restart_required():
                raise ConnectionError("Account binding changed during startup. Restart bud.")
            await self.background.resume()
            await self.runner.recover()
            if self.connections.binding is not None:
                self.deny_stale_approvals(self.connections.binding.generation)
            cleanup = asyncio.create_task(self.every_minute())
            yield
        finally:
            try:
                await self.chatgpt_login.shutdown()
                if cleanup is not None:
                    cleanup.cancel()
                    await asyncio.gather(cleanup, return_exceptions=True)
                await self.background.close()
                if self.browser_view is not None:
                    await self.browser_view.stop()
                await self.runner.stop()
                await asyncio.to_thread(DBOS.destroy, workflow_completion_timeout_sec=5)
            finally:
                try:
                    self.pairing.stop()
                    self.gateway.close()
                finally:
                    lock.close()

    def require_session(self, session_id: str) -> None:
        if not self.log.exists(session_id):
            raise HTTPException(404, "unknown session")

    def require_current_binding(self) -> None:
        """A changed account loads in place, in the same chat."""
        if self.connections.restart_required():
            try:
                self.refresh_tools()
            except ConnectionError as exc:
                raise HTTPException(409, str(exc)) from None

    def deny_stale_approvals(self, generation: int) -> None:
        deny_stale(self.log, self.runner.decide, generation)

    def onboarding_payload(self, manager: ChatGPTLoginManager | None = None) -> JSONResponse:
        return JSONResponse(
            onboarding_snapshot(
                self.settings,
                self.gateway,
                manager or self.chatgpt_login,
                has_model=self.runner.is_configured,
                active_model=self.runner.active_model_id,
            ),
            headers={"Cache-Control": "no-store"},
        )

    def switch_mode(self, mode: Mode | str) -> JSONResponse:
        target = as_mode(mode)
        if target is None:
            raise HTTPException(400, "Unknown mode; one of strict/auto.")
        self.profile_store.save(target)
        overlay = apply_mode(self.harness.policy, target, reviewer=self.has_reviewer)
        self.live_mode["mode"] = target
        auto = sum(1 for action in overlay.values() if action == "review")
        return JSONResponse(
            {
                "mode": target,
                "auto_writes": auto,
                "summary": mode_summary(target, reviewer=self.has_reviewer),
            },
            headers={"Cache-Control": "no-store"},
        )

    def cancel_capability(self, session_id: str, capability: str) -> JSONResponse:
        self.require_session(session_id)
        card = self.setup_journal.pending(session_id).get(capability)
        if card is None:
            return JSONResponse(
                {"capability": capability, "status": "cancelled"},
                headers={"Cache-Control": "no-store"},
            )
        version = self.setup_journal.status_version(session_id, capability)
        status = "cancelled"
        if capability == "browser":
            self.pairing.stop()
        name = {"calendar": "googlecalendar"}.get(capability, capability)
        removed = self.connections.store.cancel_connect(name)
        if not removed and name in self.connections.accounts():
            try:
                self.refresh_tools()
            except ConnectionError as exc:
                raise HTTPException(503, str(exc)) from None
            status = "connected"
        data = {"capability": capability, "label": card.label, "status": status}
        if not self.setup_journal.update_status(
            session_id, data, version, key=f"owner-setup-cancel:{uuid4().hex}"
        ):
            current = self.setup_journal.pending(session_id).get(capability)
            if current is not None:
                return JSONResponse(
                    {
                        "capability": capability,
                        "label": current.label,
                        "status": current.status,
                        **({"reason": current.reason} if current.reason else {}),
                    },
                    headers={"Cache-Control": "no-store"},
                )
            latest = next(
                (
                    event.data
                    for event in reversed(self.log.read(session_id))
                    if event.type == "capability.status"
                    and event.data.get("capability") == capability
                ),
                None,
            )
            if latest is not None:
                return JSONResponse(
                    {
                        "capability": capability,
                        "label": latest.get("label", card.label),
                        "status": latest.get("status", "cancelled"),
                    },
                    headers={"Cache-Control": "no-store"},
                )
        return JSONResponse(data, headers={"Cache-Control": "no-store"})

    def list_models_payload(self) -> list[dict]:
        keys = {
            "deepseek": self.settings.deepseek_api_key,
            "openai": self.settings.openai_api_key,
            "meta": self.settings.muse_api_key,
            "mistral": self.settings.mistral_api_key,
        }
        out: list[dict] = []
        seen: set[str] = set()
        for spec in self.gateway.registry.models:
            if spec.id in seen:
                continue
            seen.add(spec.id)
            ready = (
                spec.billing != "api"
                or self.settings.model_api_keys.get(spec.provider) is not None
                or keys.get(spec.provider) is not None
            )
            out.append(
                {
                    "id": spec.id,
                    "tier": spec.tier,
                    "billing": spec.billing,
                    "configured": bool(ready),
                }
            )
        return out

    def apply_model(self, session_id: str, request: NewSession | None) -> None:
        if request is None or request.model is None:
            return
        try:
            self.runner.set_model(session_id, request.model)
        except ValueError as exc:
            raise HTTPException(422, str(exc)) from None

    def decide_approval(
        self, session_id: str, approval_id: str, decision: Decision
    ) -> dict[str, bool]:
        self.require_session(session_id)
        if decision.approved:
            self.require_current_binding()
        grant_tool = None
        if decision.approved and decision.remember:
            grant_tool = next(
                (
                    request.tool
                    for request in self.runner.snapshot(session_id).pending_approvals
                    if request.approval_id == approval_id
                ),
                None,
            )
            if grant_tool is None:
                raise HTTPException(404, "unknown approval")
            if not self.runner.harness.policy.grantable(grant_tool):
                raise HTTPException(409, "This action can never run without asking.")
        try:
            applied = self.runner.decide(
                session_id, approval_id, decision.approved, decision.origin.model_dump()
            )
        except UnknownApproval:
            raise HTTPException(404, "unknown approval") from None
        except (DecisionRejected, ApprovalExpired, StaleApproval) as exc:
            raise HTTPException(409, str(exc)) from None
        if applied and grant_tool is not None and self.grants.add(grant_tool):
            self.runner.harness.policy.grants = self.grants.tools
        return {"applied": applied}

    def primary_session(self, request: NewSession | None = None) -> dict[str, str]:
        self.require_current_binding()
        try:
            session_id = self.log.primary_session(request.session_id if request else None)
        except ValueError as exc:
            raise HTTPException(409, str(exc)) from None
        self.apply_model(session_id, request)
        self.hub.wake(session_id)
        return {"session_id": session_id}

    def create_session(self, request: NewSession | None = None) -> dict[str, str]:
        self.require_current_binding()
        session_id = (request.session_id if request else None) or uuid4().hex
        if (
            self.log.append_once(session_id, "session.created", key=f"session-created:{session_id}")
            is not None
        ):
            self.hub.wake(session_id)
        self.apply_model(session_id, request)
        return {"session_id": session_id}

    def set_session_model(self, session_id: str, request: NewSession) -> dict[str, str]:
        self.require_session(session_id)
        self.apply_model(session_id, request)
        self.hub.wake(session_id)
        return {"session_id": session_id, "model": request.model or ""}

    def get_session(self, session_id: str) -> Snapshot:
        self.require_session(session_id)
        return self.runner.snapshot(session_id)

    def get_source(self, session_id: str, seq: int) -> dict:
        self.require_session(session_id)
        events = self.log.read(session_id)
        chat = [
            turn
            for turn in self.log.snapshot(session_id, events).transcript
            if turn.task_id is None
        ]
        if not any(turn.seq == seq for turn in chat):
            raise HTTPException(404, "unknown source")
        cited = next(event for event in events if event.seq == seq)
        return {
            "session_id": session_id,
            "seq": seq,
            "date": cited.created_at.date().isoformat(),
            "turns": [turn.model_dump() for turn in chat],
        }

    def get_workspace_source(self, path: str) -> dict:
        found = read_workspace_text(self.workspace, path)
        if found is None:
            raise HTTPException(404, "unknown source")
        content, info = found
        return {
            "kind": "workspace",
            "path": path,
            "date": datetime.fromtimestamp(info.st_mtime_ns / 1e9, tz=UTC).date().isoformat(),
            "content": content,
        }

    def get_task(self, session_id: str, task_id: int) -> dict:
        self.require_session(session_id)
        assert self.runner.work_items is not None
        try:
            item = self.runner.work_items.get(session_id, task_id)
        except ModelRetry:
            raise HTTPException(404, "unknown task") from None
        return {
            "brief": item.brief.model_dump(),
            "task": self.runner.work_items.view(item).model_dump(),
            "conversation": self.runner.snapshot(item.session_id).model_dump(),
        }

    async def upload_attachment(
        self, session_id: str, attachment_id: str, name: str, request: Request
    ) -> Response:
        self.require_session(session_id)
        self.require_current_binding()
        try:
            attachment = Attachment(id=attachment_id, name=name)
        except ValueError as exc:
            raise HTTPException(422, "Invalid attachment ID or filename.") from exc
        content = bytearray()
        async for chunk in request.stream():
            if len(content) + len(chunk) > ATTACHMENT_BYTES:
                raise HTTPException(413, "Attachments are limited to 25 MiB each.")
            content.extend(chunk)
        try:
            await asyncio.to_thread(
                save_attachment, self.workspace, attachment.path(session_id), bytes(content)
            )
        except ValueError as exc:
            raise HTTPException(409, str(exc)) from None
        return Response(status_code=204)

    def get_attachment(
        self, session_id: str, attachment_id: str, name: str, preview: bool = False
    ) -> Response:
        self.require_session(session_id)
        try:
            attachment = Attachment(id=attachment_id, name=name)
        except ValueError as exc:
            raise HTTPException(404, "Unknown attachment.") from exc
        data = read_workspace_bytes(
            self.workspace, attachment.path(session_id), limit=ATTACHMENT_BYTES
        )
        if data is None:
            raise HTTPException(404, "Unknown attachment.")
        if preview:
            converted = preview_document(data, name)
            if not converted["ok"]:
                raise HTTPException(422, converted["error"])
            return JSONResponse(converted)
        return Response(
            data,
            media_type="application/octet-stream",
            headers={"Cache-Control": "no-store", "X-Content-Type-Options": "nosniff"},
        )

    def post_message(self, session_id: str, message: NewMessage) -> dict[str, bool]:
        self.require_session(session_id)
        self.require_current_binding()
        if any(
            read_workspace_bytes(self.workspace, file.path(session_id), limit=ATTACHMENT_BYTES)
            is None
            for file in message.attachments
        ):
            raise HTTPException(422, "An attachment is unavailable in this conversation.")
        try:
            event = self.runner.start(
                session_id,
                message.text,
                message.message_id or uuid4().hex,
                message.origin.model_dump(),
                attachments=message.attachments,
            )
        except QueueFull as exc:
            raise HTTPException(429, str(exc)) from None
        except ValueError as exc:
            raise HTTPException(422, str(exc)) from None
        return {"duplicate": event is None}

    def edit_queued_message(self, session_id: str, message_id: str, message: EditMessage) -> dict:
        self.require_session(session_id)
        try:
            self.runner.edit_message(session_id, message_id, message.text)
        except ValueError as exc:
            raise HTTPException(409, str(exc)) from None
        return {"edited": True}

    def cancel_queued_message(self, session_id: str, message_id: str) -> dict:
        self.require_session(session_id)
        return {"cancelled": self.runner.cancel_message(session_id, message_id)}

    def pause_queue(self, session_id: str) -> dict:
        self.require_session(session_id)
        return {"changed": self.runner.pause_queue(session_id, True), "queue_paused": True}

    def resume_queue(self, session_id: str) -> dict:
        self.require_session(session_id)
        self.require_current_binding()
        return {"changed": self.runner.pause_queue(session_id, False), "queue_paused": False}

    async def stop_session(self, session_id: str) -> dict:
        self.require_session(session_id)
        self.background.stop_commands(session_id)
        return await self.runner.stop_session(session_id)

    async def stream_events(
        self,
        session_id: str,
        last_event_id: Annotated[int, Header()] = 0,
    ) -> StreamingResponse:
        self.require_session(session_id)

        async def frames() -> AsyncIterator[str]:
            yield ": connected\n\n"
            async for event in self.hub.subscribe(session_id, after=last_event_id):
                yield ": keep-alive\n\n" if event is None else sse_frame(event)

        return StreamingResponse(
            frames(),
            media_type="text/event-stream",
            headers={"Cache-Control": "no-store", "X-Accel-Buffering": "no"},
        )

    def _require_routines(self) -> Any:
        if self.runner.routines is None:
            raise HTTPException(409, "Routines are disabled on this server.")
        return self.runner.routines

    def create_routine(self, body: NewRoutine) -> dict[str, Any]:
        store = self._require_routines()
        self.require_current_binding()
        try:
            routine = self.runner.create_routine(
                feed_id=body.feed_id,
                title=body.title,
                skill=body.skill,
                prompt=body.prompt,
                cron=body.cron,
                timezone=body.timezone,
                missed_run_policy=body.missed_run_policy,
                overlap_policy=body.overlap_policy,
                approval_expiry_seconds=body.approval_expiry_seconds,
                budget=body.budget,
                destination=body.destination,
                source_id=body.source_id,
            )
        except RoutineValidationError as exc:
            raise HTTPException(422, str(exc)) from None
        except RoutineConflictError as exc:
            raise HTTPException(409, str(exc)) from None
        return store.view(routine).model_dump()

    def list_routines(self, feed_id: str | None = None) -> dict[str, list[dict[str, Any]]]:
        store = self._require_routines()
        return {"routines": [view.model_dump() for view in store.views(feed_id)]}

    def get_routine(self, routine_id: str) -> dict[str, Any]:
        store = self._require_routines()
        try:
            routine = store.get(routine_id)
        except RoutineNotFoundError as exc:
            raise HTTPException(404, str(exc)) from None
        return store.view(routine).model_dump()

    def get_routine_report(self, routine_id: str, occurrence_id: str) -> dict[str, str]:
        store = self._require_routines()
        try:
            occurrence = store.occurrence(occurrence_id)
        except RoutineNotFoundError:
            raise HTTPException(404, "Unknown routine run.") from None
        if occurrence.routine_id != routine_id or not occurrence.report_path:
            raise HTTPException(404, "No report for this routine run.")
        try:
            relative = Path(occurrence.report_path).relative_to(self.workspace)
        except ValueError:
            raise HTTPException(404, "Report is outside Bud's workspace.") from None
        found = read_workspace_text(self.workspace, relative.as_posix())
        if found is None:
            raise HTTPException(404, "The saved report is unavailable.")
        return {"title": relative.name, "content": found[0]}

    def edit_routine(self, routine_id: str, body: EditRoutine) -> dict[str, Any]:
        store = self._require_routines()
        self.require_current_binding()
        changes = body.model_dump(exclude_unset=True)
        try:
            routine = self.runner.edit_routine(routine_id, **changes)
        except RoutineNotFoundError as exc:
            raise HTTPException(404, str(exc)) from None
        except RoutineValidationError as exc:
            raise HTTPException(422, str(exc)) from None
        except RoutineConflictError as exc:
            raise HTTPException(409, str(exc)) from None
        return store.view(routine).model_dump()

    def run_routine_now(self, routine_id: str, body: RunNowRequest | None = None) -> dict[str, Any]:
        self._require_routines()
        self.require_current_binding()
        try:
            occ = self.runner.run_routine_now(
                routine_id, trigger_id=body.trigger_id if body else None
            )
        except RoutineNotFoundError as exc:
            raise HTTPException(404, str(exc)) from None
        except RoutineConflictError as exc:
            raise HTTPException(409, str(exc)) from None
        return occ.to_view().model_dump()

    def pause_routine(self, routine_id: str) -> dict[str, Any]:
        store = self._require_routines()
        try:
            routine = self.runner.pause_routine(routine_id)
        except RoutineNotFoundError as exc:
            raise HTTPException(404, str(exc)) from None
        return store.view(routine).model_dump()

    def resume_routine(
        self, routine_id: str, body: ResumeRoutineRequest | None = None
    ) -> dict[str, Any]:
        store = self._require_routines()
        self.require_current_binding()
        try:
            routine = self.runner.resume_routine(
                routine_id,
                acknowledge_uncertain=bool(body and body.acknowledge_uncertain),
            )
        except RoutineNotFoundError as exc:
            raise HTTPException(404, str(exc)) from None
        except RoutineConflictError as exc:
            raise HTTPException(409, str(exc)) from None
        return store.view(routine).model_dump()

    async def stop_routine(self, routine_id: str) -> dict[str, Any]:
        self._require_routines()
        try:
            return await self.runner.stop_routine(routine_id)
        except RoutineNotFoundError as exc:
            raise HTTPException(404, str(exc)) from None

    def confirm_routine_delivery(
        self,
        routine_id: str,
        occurrence_id: str,
        body: ConfirmDeliveryRequest | None = None,
    ) -> dict[str, Any]:
        store = self._require_routines()
        try:
            occ = store.occurrence(occurrence_id)
            if occ.routine_id != routine_id:
                raise HTTPException(404, "unknown occurrence for routine")
            updated = self.runner.confirm_routine_delivery(
                occurrence_id, receipt=body.receipt if body else None
            )
        except RoutineNotFoundError as exc:
            raise HTTPException(404, str(exc)) from None
        return updated.to_view().model_dump()


def _configure_harness_hooks(
    harness: Harness,
    settings: Settings,
    workspace: Path,
    browsing: bool,
    relay: browser.Relay,
    consent: browser.Consent,
    browser_view: BrowserView | None,
    loaded: dict[str, Any],
) -> None:
    if browsing:
        harness.describers.update(browser.describers(relay, view=browser_view))
        harness.harmless.update(browser.harmless(consent))
    harness.live_instructions.append(
        lambda: (
            "\nConnected apps: "
            + (
                ", ".join(sorted(loaded["accounts"]))
                or "none yet; setup_capability can connect a supported app"
            )
        )
    )
    harness.harmless[OPEN_IN_APP] = quiet_open
    outside = local_blocked(Path.home(), private_folders(settings), workspace)
    harness.describers.update(
        dict.fromkeys(LOCAL_TOOLS, lambda tool_args: describe_local(tool_args, outside))
    )
    harness.refuses.update(
        dict.fromkeys(LOCAL_TOOLS, lambda tool_args: local_refusal(tool_args, outside))
    )


def _probe_initial_model(
    gateway: Any, active_profile: OperatingProfile, *, allow_unconfigured: bool
) -> None:
    try:
        gateway.model(
            active_profile.model.tier,
            require_tools=True,
            selected=active_profile.model.model_id,
        )
    except NoModelAvailable:
        if not allow_unconfigured:
            raise
        logger.info("No model configured yet; starting server in onboarding mode.")


def _build_server_runtime(
    settings: Settings,
    token: SecretStr,
    live_lock: TextIO | None,
    *,
    model_id: str | None,
    operating_profile: OperatingProfile | None,
) -> _ServerRuntime:
    bud_home = os.environ.get("BUD_HOME", "").strip()
    default_browse_home = Path(bud_home).expanduser() / "browse" if bud_home else browser.RELAY_HOME
    browse_home = (
        settings.browse_home.expanduser()
        if settings.browse_home is not None
        else default_browse_home
    )
    relay = browser.Relay(browse_home, port=settings.browse_port)
    pairing = browser.Pairing(relay)
    profile_store = ProfileStore(settings.data_dir / "approval-mode.json")
    approval_mode = profile_store.load()
    active_profile = operating_profile or resolve_operating_profile(
        settings.operating_profile,
        store=OperatingProfileStore(settings.data_dir / "operating-profile.json"),
    )
    retention = (
        timedelta(hours=settings.tool_result_retention_hours)
        if settings.tool_result_retention_hours != 24
        else None
    )
    from bud.composio.tools import PROFILE, READ_TOOLS, build_toolset, policy

    connections = Connections(settings)
    binding = connections.capture_binding()
    account_scope = connections.store.session_scope(binding)
    session_dir = connections.folder / "sessions" / account_scope
    session_dir.mkdir(parents=True, exist_ok=True, mode=0o700)
    db_path = session_dir / "bud.db"
    workspace = workspace_home(settings)
    background = build_background(workspace, session_dir, private_folders(settings))
    gateway = build_gateway(
        settings,
        providers={"openai-chatgpt", "openai", "meta", "mistral", "deepseek"},
        model_id=model_id,
    )
    tools_policy = policy()
    tools_policy.tools.update(dict.fromkeys(WEB_READ_TOOLS, "allow"))
    allow_file_tools(tools_policy)
    tools_policy.tools["setup_capability"] = "allow"
    browsing = settings.browser_tools
    consent = browser.Consent(settings.data_dir / "browser-consent.json")
    browser_view = (
        BrowserView(settings.data_dir / "browser-private", consent, relay) if browsing else None
    )
    setup = setup_registry(connections)
    if browsing:
        browser.allow_tools(tools_policy)
        setup.register("browser", browser.setup_entry(pairing))
    setup_journal = SetupJournal()
    loaded: dict[str, Any] = {
        "binding": binding,
        "accounts": frozenset(binding.accounts),
        "browse": browser.executable() if browsing else None,
    }
    refresh_lock = Lock()
    memory_path = session_dir / "memory.db"
    memory = build_memory(memory_path, namespace="owner")
    instructions = (
        PROFILE + "\nComposio is your library of app integrations. Use discover_tools to check "
        "whether the library supports an app and whether it is connected. Use find_app_actions "
        "to load only the actions you need from a connected app. When no app is needed, "
        "answer without searching the library. To connect a supported app, call "
        "setup_capability with its slug: the person gets a sign-in card in chat and "
        "authorizes in their browser. Never send the person to a command line. The "
        "connection is ready on the next message; no restart is needed."
        + WEB_GUIDANCE
        + file_guidance()
        + (browser.GUIDANCE if browsing else "")
        + f"Your workspace is the folder {display_path(workspace)} on the machine running "
        "the Bud server. Local file paths resolve on that machine, even when the person "
        "chats from another device.\n"
    )
    # Placeholders replaced after state creation so closures can bind cleanly to `state`.
    placeholder_toolsets: list[AbstractToolset[None]] = [
        build_toolset(connections, binding, session_dir),
        build_web_tools(settings),
    ]
    placeholder_toolset = CombinedToolset(placeholder_toolsets)
    harness = Harness(
        placeholder_toolset,
        tools_policy,
        gateway.registry,
        instructions,
        memory=memory,
        preferences=PreferenceStore(memory_path, memory=memory),
        state_dir=session_dir,
        read_tools=READ_TOOLS
        | WEB_READ_TOOLS
        | WORKSPACE_READ_TOOLS
        | {DOCUMENT_TOOL, "current_time"},
        result_retention=retention,
        capabilities=workspace_read_capabilities(
            workspace, deferred=active_profile.harness.defer_capabilities
        ),
        operating_profile=active_profile,
    )
    harness.known = KnownAddresses(session_dir / "known-addresses")
    _configure_harness_hooks(
        harness, settings, workspace, browsing, relay, consent, browser_view, loaded
    )
    reviewer = build_reviewer(settings)
    grants = Grants(settings.data_dir / "grants.json")
    live_mode: dict[str, Mode] = {"mode": approval_mode}
    allow_unconfigured = model_id is None
    _probe_initial_model(gateway, active_profile, allow_unconfigured=allow_unconfigured)
    log = EventLog(db_path)
    hub = Hub(log)
    background.bind(hub)
    runner = compose_runner(
        hub,
        gateway,
        harness,
        log,
        settings,
        approval_mode=approval_mode,
        recall_path=db_path.parent / "recall.db",
        reviewer=reviewer,
        grants=grants.tools,
        durable=True,
        jobs=True,
        workspace=workspace,
        include_history_search=True,
        mode_holder=live_mode,
        runner_cls=Runner,
        allow_unconfigured=allow_unconfigured,
    )
    config_env_path = resolve_config_env_path(settings)
    routine_wake = asyncio.Event()
    runner.bind_routine_wake(routine_wake)
    chatgpt_login = ChatGPTLoginManager(settings.data_dir)
    state = _ServerRuntime(
        settings=settings,
        token=token,
        live_lock=live_lock,
        model_id=model_id,
        active_profile=active_profile,
        profile_store=profile_store,
        connections=connections,
        account_scope=account_scope,
        session_dir=session_dir,
        db_path=db_path,
        workspace=workspace,
        relay=relay,
        pairing=pairing,
        browsing=browsing,
        consent=consent,
        browser_view=browser_view,
        setup=setup,
        setup_journal=setup_journal,
        loaded=loaded,
        refresh_lock=refresh_lock,
        background=background,
        gateway=gateway,
        harness=harness,
        has_reviewer=reviewer is not None,
        grants=grants,
        live_mode=live_mode,
        log=log,
        hub=hub,
        runner=runner,
        config_env_path=config_env_path,
        chatgpt_login=chatgpt_login,
        routine_wake=routine_wake,
    )
    chatgpt_login._on_before_auth = lambda: state.gateway.close()
    chatgpt_login._on_complete = state.reload_runtime_config
    setup_journal.bind(hub, on_wakeup=runner.wake_setup)
    harness.swap_tools(state.account_toolset(binding, loaded["browse"]))
    return state


def _register_runtime_and_onboarding_routes(app: FastAPI, state: _ServerRuntime) -> None:
    @app.get("/runtime")
    def runtime() -> JSONResponse:
        """Authenticated transport handshake; no keys or account identifiers."""
        has_model = state.runner.is_configured
        return JSONResponse(
            {
                "version": __version__,
                "mode": "accounts",
                "scope": state.account_scope,
                "has_model": has_model,
                "needs_onboarding": not has_model,
                "restart_required": state.connections.restart_required(),
                "approval_mode": state.profile_store.load(),
                "operating_profile": state.active_profile.attribution(),
            },
            headers={"Cache-Control": "no-store"},
        )

    @app.get("/onboarding")
    def get_onboarding() -> JSONResponse:
        return state.onboarding_payload(app.state.chatgpt_login)

    @app.post("/onboarding/keys")
    def update_onboarding_keys(body: OnboardingKeysRequest) -> JSONResponse:
        if not body.keys:
            return state.onboarding_payload(app.state.chatgpt_login)
        try:
            cleared = write_env_updates(state.config_env_path, body.keys)
            state.reload_runtime_config(cleared_keys=cleared)
        except OnboardingError as exc:
            raise HTTPException(422, str(exc)) from None
        return state.onboarding_payload(app.state.chatgpt_login)

    @app.post("/onboarding/chatgpt/start")
    async def start_chatgpt_onboarding() -> JSONResponse:
        manager: ChatGPTLoginManager = app.state.chatgpt_login
        try:
            await manager.start()
        except (ChatGPTError, OnboardingError) as exc:
            raise HTTPException(503, str(exc)) from None
        return state.onboarding_payload(manager)

    @app.post("/onboarding/chatgpt/cancel")
    async def cancel_chatgpt_onboarding() -> JSONResponse:
        manager: ChatGPTLoginManager = app.state.chatgpt_login
        await manager.cancel()
        return state.onboarding_payload(manager)

    @app.post("/onboarding/chatgpt/logout")
    async def logout_chatgpt_onboarding() -> JSONResponse:
        manager: ChatGPTLoginManager = app.state.chatgpt_login
        try:
            await manager.logout()
        except (ChatGPTError, OnboardingError) as exc:
            raise HTTPException(503, str(exc)) from None
        return state.onboarding_payload(manager)

    @app.post("/mode")
    def switch_mode(body: ModeRequest) -> JSONResponse:
        return state.switch_mode(body.mode)


def _register_connection_and_setup_routes(app: FastAPI, state: _ServerRuntime) -> None:
    @app.get("/connections")
    @app.post("/connections/refresh")
    def connection_status() -> JSONResponse:
        try:
            statuses = state.connections.statuses()
            state.refresh_tools()
            restart_required = state.connections.restart_required()
        except ConnectionError as exc:
            raise HTTPException(503, str(exc)) from None
        return JSONResponse(
            {
                "statuses": {"gmail": statuses["gmail"], "calendar": statuses["googlecalendar"]},
                "restart_required": restart_required,
                "refresh_boundary": "process_restart" if restart_required else "next_message",
            },
            headers={"Cache-Control": "no-store"},
        )

    @app.post("/connections/{toolkit}/connect")
    def connect_account(toolkit: str, request: ConnectRequest | None = None) -> JSONResponse:
        name = {"calendar": "googlecalendar"}.get(toolkit, toolkit)
        if not valid_toolkit(name):
            raise HTTPException(400, "Use a valid app id.")
        try:
            url = (
                state.connections.pending_url(name)
                if request is not None and request.resume
                else None
            )
            if url is None:
                url = state.connections.connect(name)
            state.refresh_tools()
            restart_required = state.connections.restart_required()
        except ConnectionError as exc:
            raise HTTPException(503, str(exc)) from None
        return JSONResponse(
            {
                "url": url,
                "restart_required": restart_required,
                "refresh_boundary": "process_restart" if restart_required else "next_message",
            },
            headers={"Cache-Control": "no-store"},
        )

    @app.post("/sessions/{session_id}/setup/{capability}/check")
    def check_capability(session_id: str, capability: str) -> JSONResponse:
        state.require_session(session_id)
        state.require_current_binding()
        entry = state.setup.entry(capability)
        if entry is None or capability not in state.setup_journal.pending(session_id):
            raise HTTPException(404, "unknown setup card")
        result = check_setup(
            entry,
            state.setup_journal,
            session_id,
            capability,
            key=f"owner-setup-check:{uuid4().hex}",
            refresh=state.refresh_tools,
        )
        return JSONResponse(result, headers={"Cache-Control": "no-store"})

    @app.post("/sessions/{session_id}/setup/{capability}/cancel")
    def cancel_capability(session_id: str, capability: str) -> JSONResponse:
        return state.cancel_capability(session_id, capability)

    @app.get("/models")
    def list_models() -> list[dict]:
        return state.list_models_payload()


def _register_session_and_attachment_routes(app: FastAPI, state: _ServerRuntime) -> None:
    app.add_api_route("/sessions/primary", state.primary_session, methods=["POST"])
    app.add_api_route("/sessions", state.create_session, methods=["POST"], status_code=201)
    app.add_api_route("/sessions/{session_id}/model", state.set_session_model, methods=["POST"])
    app.add_api_route("/sessions/{session_id}", state.get_session, methods=["GET"])
    app.add_api_route("/sessions/{session_id}/source/{seq}", state.get_source, methods=["GET"])
    app.add_api_route("/workspace/source", state.get_workspace_source, methods=["GET"])
    app.add_api_route("/sessions/{session_id}/tasks/{task_id}", state.get_task, methods=["GET"])
    app.add_api_route(
        "/sessions/{session_id}/attachments/{attachment_id}",
        state.upload_attachment,
        methods=["PUT"],
        status_code=204,
    )
    app.add_api_route(
        "/sessions/{session_id}/attachments/{attachment_id}",
        state.get_attachment,
        methods=["GET"],
    )
    app.add_api_route(
        "/sessions/{session_id}/messages", state.post_message, methods=["POST"], status_code=202
    )
    app.add_api_route(
        "/sessions/{session_id}/queue/{message_id}", state.edit_queued_message, methods=["PATCH"]
    )
    app.add_api_route(
        "/sessions/{session_id}/queue/{message_id}", state.cancel_queued_message, methods=["DELETE"]
    )
    app.add_api_route("/sessions/{session_id}/queue/pause", state.pause_queue, methods=["POST"])
    app.add_api_route("/sessions/{session_id}/queue/resume", state.resume_queue, methods=["POST"])
    app.add_api_route(
        "/sessions/{session_id}/stop", state.stop_session, methods=["POST"], status_code=202
    )
    app.add_api_route("/sessions/{session_id}/events", state.stream_events, methods=["GET"])


def _register_approval_and_grant_routes(app: FastAPI, state: _ServerRuntime) -> None:
    @app.post("/sessions/{session_id}/approvals/{approval_id}")
    def decide(session_id: str, approval_id: str, decision: Decision) -> dict[str, bool]:
        return state.decide_approval(session_id, approval_id, decision)

    @app.get("/grants")
    def list_grants() -> dict[str, list[str]]:
        return {"tools": sorted(state.grants.tools)}

    @app.delete("/grants/{tool}")
    async def revoke_grant(tool: str) -> dict[str, bool]:
        removed = state.grants.remove(tool)
        state.runner.harness.policy.grants = state.grants.tools
        return {"removed": removed}

    @app.post("/sessions/{session_id}/approvals/{approval_id}/revise")
    def revise(session_id: str, approval_id: str, message: NewMessage) -> dict[str, bool]:
        state.require_session(session_id)
        state.require_current_binding()
        try:
            return {
                "applied": state.runner.revise(
                    session_id,
                    approval_id,
                    message.text,
                    message.message_id or uuid4().hex,
                    message.origin.model_dump(),
                )
            }
        except QueueFull as exc:
            raise HTTPException(429, str(exc)) from None
        except (DecisionRejected, ApprovalExpired, ValueError) as exc:
            raise HTTPException(409, str(exc)) from None

    @app.post("/sessions/{session_id}/approvals/{approval_id}/answer")
    def answer(session_id: str, approval_id: str, answer: Answer) -> dict[str, bool]:
        state.require_session(session_id)
        state.require_current_binding()
        try:
            return {
                "answered": state.runner.answer(
                    session_id,
                    approval_id,
                    answer.text,
                    answer.origin.model_dump(),
                    answer.answers,
                )
            }
        except UnknownApproval:
            raise HTTPException(404, "unknown approval") from None
        except (DecisionRejected, ApprovalExpired) as exc:
            raise HTTPException(409, str(exc)) from None
        except ValueError as exc:
            raise HTTPException(422, str(exc)) from None


def _register_routine_routes(app: FastAPI, state: _ServerRuntime) -> None:
    app.add_api_route("/routines", state.create_routine, methods=["POST"], status_code=201)
    app.add_api_route("/routines", state.list_routines, methods=["GET"])
    app.add_api_route("/routines/{routine_id}", state.get_routine, methods=["GET"])
    app.add_api_route(
        "/routines/{routine_id}/occurrences/{occurrence_id}/report",
        state.get_routine_report,
        methods=["GET"],
    )
    app.add_api_route("/routines/{routine_id}", state.edit_routine, methods=["PATCH"])
    app.add_api_route(
        "/routines/{routine_id}/run-now", state.run_routine_now, methods=["POST"], status_code=202
    )
    app.add_api_route("/routines/{routine_id}/pause", state.pause_routine, methods=["POST"])
    app.add_api_route("/routines/{routine_id}/resume", state.resume_routine, methods=["POST"])
    app.add_api_route(
        "/routines/{routine_id}/stop", state.stop_routine, methods=["POST"], status_code=202
    )
    app.add_api_route(
        "/routines/{routine_id}/occurrences/{occurrence_id}/confirm-delivery",
        state.confirm_routine_delivery,
        methods=["POST"],
    )


def _create_app(
    settings: Settings,
    token: SecretStr,
    live_lock: TextIO | None,
    *,
    model_id: str | None,
    operating_profile: OperatingProfile | None = None,
) -> FastAPI:
    state = _build_server_runtime(
        settings,
        token,
        live_lock,
        model_id=model_id,
        operating_profile=operating_profile,
    )
    app = FastAPI(title="bud core", lifespan=state.lifespan)
    app.state.chatgpt_login = state.chatgpt_login
    app.state.reload_runtime_config = state.reload_runtime_config
    if state.browser_view is not None:
        app.include_router(state.browser_view.routes())
        app.include_router(local_routes(state.browser_view))
    handoffs = DesktopHandoffs(state.db_path.with_suffix(".handoff.db"), state.workspace, state.hub)
    app.include_router(handoffs.routes())
    app.add_middleware(
        OwnerAuthentication,
        token=token,
        scope_id=state.account_scope,
        desktop_worker=handoffs.authorized,
    )
    _register_runtime_and_onboarding_routes(app, state)
    _register_connection_and_setup_routes(app, state)
    _register_session_and_attachment_routes(app, state)
    _register_approval_and_grant_routes(app, state)
    _register_routine_routes(app, state)
    register_redesign_routes(
        app,
        settings=state.settings,
        runner=state.runner,
        connections=state.connections,
        profiles=state.profile_store,
        switch_mode=state.switch_mode,
    )
    return app
