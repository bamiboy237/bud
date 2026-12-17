"""Safe config.env key management, ChatGPT browser OAuth state, and onboarding snapshots."""

from __future__ import annotations

import asyncio
import json
import os
import re
import tempfile
from collections.abc import Awaitable, Callable, Mapping
from contextlib import AbstractContextManager, nullcontext, suppress
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any, Literal
from uuid import uuid4

from dotenv import dotenv_values
from pydantic import SecretStr
from pydantic_ai.providers.openai_chatgpt import OpenAIChatGPTOAuthFlow

from bud.config import MOVE_FENCE, Settings, get_settings
from bud.gateway import Gateway
from bud.gateway.chatgpt import (
    LOGIN_TIMEOUT_SECONDS,
    ChatGPTError,
    ChatGPTStore,
    _wait_for_listener,
    refresh_models,
)
from bud.release.backup import _atomic_write_bytes

_ENV_LINE = re.compile(r"^\s*(?:export\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*=.*$")


class OnboardingError(Exception):
    """A safe, credential-free onboarding or configuration error."""


@dataclass(frozen=True)
class DefaultModelChoice:
    path: Path

    def read(self) -> str | None:
        if not self.path.is_file():
            return None
        return self.path.read_text(encoding="utf-8").strip() or None

    def write(self, model: str | None) -> None:
        _atomic_write_bytes(self.path, (model or "").encode("utf-8"))


def selectable_models(gateway: Gateway) -> list[str]:
    return gateway.selectable_models(require_tools=True)


@dataclass(frozen=True)
class ManagedKeySpec:
    env_name: str
    field_name: str
    group: Literal["model", "integration"]
    label: str
    description: str


MANAGED_KEYS: tuple[ManagedKeySpec, ...] = (
    ManagedKeySpec(
        env_name="OPENAI_API_KEY",
        field_name="openai_api_key",
        group="model",
        label="OpenAI",
        description="GPT models and approval review",
    ),
    ManagedKeySpec(
        env_name="DEEPSEEK_API_KEY",
        field_name="deepseek_api_key",
        group="model",
        label="DeepSeek",
        description="DeepSeek chat and reasoning models",
    ),
    ManagedKeySpec(
        env_name="MISTRAL_API_KEY",
        field_name="mistral_api_key",
        group="model",
        label="Mistral",
        description="Mistral models",
    ),
    ManagedKeySpec(
        env_name="MUSE_API_KEY",
        field_name="muse_api_key",
        group="model",
        label="Meta (Muse)",
        description="Llama models via Muse",
    ),
    ManagedKeySpec(
        env_name="EXA_API_KEY",
        field_name="exa_api_key",
        group="integration",
        label="Exa",
        description="Web search and webpage reading",
    ),
    ManagedKeySpec(
        env_name="COMPOSIO_API_KEY",
        field_name="composio_api_key",
        group="integration",
        label="Composio",
        description="Gmail, Google Calendar, and app integrations",
    ),
)

_KEY_SPECS: dict[str, ManagedKeySpec] = {spec.env_name: spec for spec in MANAGED_KEYS}


def resolve_config_env_path(settings: Settings) -> Path:
    """Resolve the writable env file anchored next to ``settings.data_dir``."""
    base = settings.data_dir.expanduser().resolve().parent
    config_env = base / "config.env"
    if config_env.exists():
        return config_env
    dot_env = base / ".env"
    if dot_env.is_file():
        return dot_env
    return config_env


def _format_env_value(value: str) -> str:
    if any(ch.isspace() or ch in "#\"'$\\" for ch in value):
        escaped = value.replace("\\", "\\\\").replace('"', '\\"').replace("$", "\\$")
        return f'"{escaped}"'
    return value


def write_env_updates(env_path: Path, updates: Mapping[str, str | None]) -> set[str]:
    """Atomically apply managed key updates to ``env_path`` with 0600 permissions.

    Existing comments, blank lines, and unrelated variables are preserved.
    Passing ``None`` or an empty/whitespace string removes that key.
    """
    if env_path.is_symlink():
        raise OnboardingError("Configuration file must not be a symbolic link.")

    cleaned: dict[str, str | None] = {}
    cleared: set[str] = set()
    for raw_key, raw_value in updates.items():
        if raw_key not in _KEY_SPECS:
            raise OnboardingError(f"Unsupported configuration key: {raw_key}.")
        if raw_value is None:
            cleaned[raw_key] = None
            cleared.add(raw_key)
            continue
        if not isinstance(raw_value, str):
            raise OnboardingError(f"Invalid value for {raw_key}.")
        if any(bad in raw_value for bad in ("\r", "\n", "\x00")):
            raise OnboardingError(f"Value for {raw_key} must be a single line.")
        trimmed = raw_value.strip()
        if not trimmed:
            cleaned[raw_key] = None
            cleared.add(raw_key)
        else:
            cleaned[raw_key] = trimmed

    existing_lines: list[str] = []
    if env_path.exists():
        if not env_path.is_file():
            raise OnboardingError("Configuration path is not a regular file.")
        existing_lines = env_path.read_text(encoding="utf-8").splitlines()

    handled: set[str] = set()
    out_lines: list[str] = []
    for line in existing_lines:
        match = _ENV_LINE.match(line)
        if match and match.group(1) in cleaned:
            key = match.group(1)
            new_val = cleaned[key]
            if key not in handled:
                handled.add(key)
                if new_val is not None:
                    out_lines.append(f"{key}={_format_env_value(new_val)}")
            continue
        out_lines.append(line)

    for key, new_val in cleaned.items():
        if key not in handled and new_val is not None:
            out_lines.append(f"{key}={_format_env_value(new_val)}")

    payload = "\n".join(out_lines) + ("\n" if out_lines else "")
    env_path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    fd, temp_name = tempfile.mkstemp(dir=env_path.parent, prefix=".config-", suffix=".tmp")
    temp_path = Path(temp_name)
    try:
        os.fchmod(fd, 0o600)
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            handle.write(payload)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temp_path, env_path)
    finally:
        temp_path.unlink(missing_ok=True)
    return cleared


def reload_settings(
    current: Settings,
    env_path: Path,
    *,
    cleared_keys: set[str] | None = None,
) -> Settings:
    """Reload managed API keys onto ``current`` while keeping server paths pinned."""
    get_settings.cache_clear()
    cleared = cleared_keys or set()
    parsed = dotenv_values(env_path) if env_path.is_file() else {}
    updates: dict[str, object] = {}
    for spec in MANAGED_KEYS:
        if spec.env_name in cleared:
            updates[spec.field_name] = None
            continue
        raw = parsed.get(spec.env_name)
        if isinstance(raw, str) and raw.strip():
            updates[spec.field_name] = SecretStr(raw.strip())
    return current.model_copy(update=updates) if updates else current


class ChatGPTLoginManager:
    """Coordinate browser-based ChatGPT OAuth for the running server process."""

    def __init__(
        self,
        data_dir: Path,
        *,
        on_before_auth: Callable[[], None] | None = None,
        on_complete: Callable[[], None] | None = None,
        activation_lock: AbstractContextManager[object] | None = None,
        flow_factory: Callable[..., Any] | None = None,
        wait_listener: Callable[[asyncio.Task[Any]], Awaitable[None]] | None = None,
        refresh_fn: Callable[[ChatGPTStore], Awaitable[list[dict[str, str]]]] | None = None,
    ) -> None:
        self.data_dir = data_dir
        self._on_before_auth = on_before_auth
        self._on_complete = on_complete
        self._activation_lock = activation_lock or nullcontext()
        self._flow_factory = flow_factory
        self._wait_listener = wait_listener
        self._refresh_fn = refresh_fn

        self._status: Literal["idle", "waiting", "connecting", "connected", "error"] = "idle"
        self._url: str | None = None
        self._error: str | None = None
        self._auth_task: asyncio.Task[None] | None = None
        self._callback_task: asyncio.Task[Any] | None = None
        self._actions = asyncio.Lock()

    def _pending_store(self) -> ChatGPTStore:
        # Keep a completed OAuth exchange separate until its catalog can be activated.
        # A failed catalog request or a relaunch must not destroy the previous account.
        return ChatGPTStore(self.data_dir / "chatgpt-pending")

    def snapshot(self) -> dict[str, Any]:
        """Return current ChatGPT sign-in state without exposing tokens."""
        store = ChatGPTStore(self.data_dir)
        try:
            state = store.state() if store.connected else {}
        except ChatGPTError:
            state = {}
        raw_models = state.get("models")
        models = (
            [
                entry["slug"]
                for entry in raw_models
                if isinstance(entry, dict) and isinstance(entry.get("slug"), str)
            ]
            if isinstance(raw_models, list)
            else []
        )
        connected = bool(models) and store.connected
        pending = self._pending_store().connected
        status = self._status
        error = self._error
        if status == "idle":
            if pending:
                status = "error"
                error = "Finish connecting ChatGPT."
            elif connected:
                status = "connected"
        selected = state.get("selected_model")
        return {
            "connected": connected and status != "connecting",
            "status": status,
            "url": self._url if status == "waiting" else None,
            "error": error if status == "error" else None,
            "retry_available": pending and status == "error",
            "selected_model": selected if connected and isinstance(selected, str) else None,
            "models": models if connected else [],
        }

    async def start(self) -> dict[str, Any]:
        """Start the browser listener without replacing the active account."""
        async with self._actions:
            if self._auth_task is not None and not self._auth_task.done():
                return self.snapshot()
            callback: asyncio.Task[Any] | None = None
            try:
                if (self.data_dir / MOVE_FENCE).exists():
                    raise OnboardingError("This Bud runtime is stopped for a move.")
                self._clear_pending()
                store = ChatGPTStore(self.data_dir)
                state = store.state()
                host_id = state.get("host_id") or uuid4().urn
                factory = self._flow_factory or OpenAIChatGPTOAuthFlow
                flow = factory(app_name="bud", host_id=host_id, client_id=state.get("client_id"))
                callback = asyncio.create_task(flow.exchange_code_from_callback())
                wait_fn = self._wait_listener or _wait_for_listener
                await wait_fn(callback)
                url = flow.authorization_url(extra_params={"prompt": "consent"})
                if not isinstance(url, str) or not url.startswith("https://"):
                    raise OnboardingError("Invalid sign-in URL.")
            except asyncio.CancelledError:
                await self._cancel_task(callback)
                raise
            except Exception:
                await self._cancel_task(callback)
                self._status = "error"
                self._url = None
                self._error = "Couldn’t open ChatGPT sign-in. Try again."
                return self.snapshot()

            self._url = url
            self._error = None
            self._status = "waiting"
            self._callback_task = callback
            self._auth_task = asyncio.create_task(self._exchange(host_id, callback))
            return self.snapshot()

    @staticmethod
    async def _cancel_task(task: asyncio.Task[Any] | None) -> None:
        if task is not None:
            if not task.done():
                task.cancel()
            await asyncio.gather(task, return_exceptions=True)

    async def _exchange(self, host_id: str, callback: asyncio.Task[Any]) -> None:
        pending = self._pending_store()
        try:
            async with asyncio.timeout(LOGIN_TIMEOUT_SECONDS):
                credentials = await callback
            if not getattr(credentials, "plan_usage_granted", True):
                self._status = "error"
                self._error = "Sign in again and allow ChatGPT plan usage in your browser."
                return
            pending.save_state({"host_id": host_id, "client_id": credentials.client_id})
            await pending.save(credentials)
            pending.close()
            await self._activate_pending()
        except TimeoutError:
            self._status = "error"
            self._error = "ChatGPT sign-in timed out. Try again."
        except Exception:
            self._status = "error"
            self._error = "ChatGPT sign-in didn’t finish. Try again."
        finally:
            pending.close()
            self._url = None
            await self._cancel_task(callback)

    async def _activate_pending(self) -> None:
        self._status = "connecting"
        self._error = None
        self._url = None
        pending = self._pending_store()
        try:
            if (self.data_dir / MOVE_FENCE).exists():
                raise OnboardingError("This Bud runtime is stopped for a move.")
            refresh_fn = self._refresh_fn or refresh_models
            async with asyncio.timeout(25):
                await refresh_fn(pending)
            state = pending.state()
            if not state.get("models"):
                raise OnboardingError("ChatGPT returned no models.")
            credentials = await pending.load()
            pending.close()
            credentials_bytes = json.dumps(asdict(credentials)).encode()
            with self._activation_lock:
                self._promote(state, credentials_bytes)
        except Exception:
            self._status = "error"
            self._error = "Couldn’t load ChatGPT models. Try connecting again."
        else:
            # The active account is already usable. Failure to clean stale staging
            # must neither hide that success nor advance to a different account.
            with suppress(ChatGPTError, OSError):
                self._clear_pending()
            self._status = "connected"
        finally:
            pending.close()

    def _promote(self, state: dict[str, Any], credentials_bytes: bytes | None) -> None:
        if self._on_before_auth is not None:
            self._on_before_auth()
        store = ChatGPTStore(self.data_dir)
        store.acquire()
        try:
            previous_state = store.state()
            if store.path.is_symlink():
                raise OnboardingError("ChatGPT credentials must not be a symbolic link.")
            previous = store.path.read_bytes() if store.connected else None
            try:
                store.save_state(state)
                if credentials_bytes is None:
                    store.path.unlink(missing_ok=True)
                else:
                    _atomic_write_bytes(store.path, credentials_bytes)
                store.close()
                if self._on_complete is not None:
                    self._on_complete()
            except Exception:
                if self._on_before_auth is not None:
                    self._on_before_auth()
                store.save_state(previous_state)
                if previous is None:
                    store.path.unlink(missing_ok=True)
                else:
                    _atomic_write_bytes(store.path, previous)
                store.close()
                if self._on_complete is not None:
                    with suppress(Exception):
                        self._on_complete()
                raise
        finally:
            store.close()

    async def retry(self) -> dict[str, Any]:
        """Retry catalog activation without another browser sign-in."""
        async with self._actions:
            if self._auth_task is not None and not self._auth_task.done():
                return self.snapshot()
            if self._pending_store().connected:
                self._status = "connecting"
                self._auth_task = asyncio.create_task(self._activate_pending())
            return self.snapshot()

    def _clear_pending(self) -> None:
        pending = self._pending_store()
        if pending.connected:
            pending.logout()

    async def _cancel(self, *, discard: bool) -> dict[str, Any]:
        await self._cancel_task(self._auth_task)
        self._auth_task = None
        await self._cancel_task(self._callback_task)
        self._callback_task = None
        if discard:
            self._clear_pending()
        self._url = None
        self._error = None
        self._status = "idle"
        return self.snapshot()

    async def cancel(self) -> dict[str, Any]:
        """Cancel setup without changing the active account."""
        async with self._actions:
            return await self._cancel(discard=True)

    async def logout(self) -> dict[str, Any]:
        """Disconnect the local ChatGPT session and refresh the live gateway."""
        async with self._actions:
            await self._cancel(discard=True)
            with self._activation_lock:
                state = ChatGPTStore(self.data_dir).state()
                state.pop("models", None)
                state.pop("selected_model", None)
                self._promote(state, None)
            return self.snapshot()

    async def shutdown(self) -> None:
        """Stop login callbacks without losing an exchange waiting for activation."""
        async with self._actions:
            await self._cancel(discard=False)


def onboarding_snapshot(
    settings: Settings,
    gateway: Gateway,
    chatgpt_login: ChatGPTLoginManager,
    *,
    has_model: bool,
    simulate: bool,
    active_model: str | None,
    default_model: str | None,
    model_locked: bool,
) -> dict[str, Any]:
    """Return owner-safe setup status for the Mac onboarding and Settings views."""
    keys: dict[str, dict[str, Any]] = {}
    for spec in MANAGED_KEYS:
        secret = getattr(settings, spec.field_name, None)
        configured = bool(secret is not None and secret.get_secret_value().strip())
        keys[spec.env_name] = {
            "configured": configured,
            "group": spec.group,
            "label": spec.label,
            "description": spec.description,
        }
    return {
        "has_model": has_model,
        "needs_onboarding": not simulate and not has_model,
        "active_model": active_model,
        "default_model": default_model,
        "models": selectable_models(gateway),
        "model_locked": model_locked,
        "config_path": str(resolve_config_env_path(settings)),
        "chatgpt": chatgpt_login.snapshot(),
        "keys": keys,
    }
