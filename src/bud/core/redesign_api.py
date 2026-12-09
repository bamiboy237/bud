"""Owner-authenticated Mac companion routes, using the server's existing stores."""

from __future__ import annotations

import asyncio
import json
import logging
import os
import platform
import pwd
import re
import secrets
import socket
import subprocess
import time
from collections.abc import Callable
from contextlib import suppress
from dataclasses import dataclass, field
from datetime import UTC, date, datetime, timedelta
from datetime import time as wall_time
from functools import lru_cache
from hashlib import sha256
from pathlib import Path
from typing import Any, Literal
from urllib.parse import urlunsplit
from uuid import uuid4
from zoneinfo import ZoneInfo

from fastapi import FastAPI, HTTPException, Request
from pydantic import BaseModel, ConfigDict, Field, ValidationError
from pydantic_ai_harness.memory import MemoryConflictError

from bud import browser
from bud.composio.calendar import LIST, MAX_PAGES
from bud.composio.connection import Connections
from bud.config import Settings
from bud.core.io import write_json_atomic
from bud.core.profiles import Mode, ProfileStore
from bud.core.routines import RoutineDefinition
from bud.core.runner import Runner
from bud.harness.ask import questions_of
from bud.harness.preferences import MAX_MEMORY_CHARS, render_memory_document, split_memory_sections

type JSON = dict[str, Any]

logger = logging.getLogger(__name__)

_STATIC_HOME_SUGGESTIONS = (
    {
        "id": "read-project-file",
        "title": "Read a project file",
        "prompt": "Summarize the key files in my workspace.",
    },
    {
        "id": "set-timer",
        "title": "Set a timer",
        "prompt": "Remind me in 15 minutes to check back in.",
    },
)
_STATIC_INTENTS = (
    ("Draft email", "envelope"),
    ("Schedule meeting", "calendar"),
    ("Set a timer", "clock"),
    ("Read a file", "doc.text"),
    ("Create routine", "clock"),
    ("Search web", "magnifyingglass"),
)


class Appearance(BaseModel):
    model_config = ConfigDict(extra="forbid")

    theme: Literal["stone", "studio", "paper"] = "stone"
    mode: Literal["system", "light", "dark"] = "dark"
    font_family: Literal["sfPro", "inter", "editorial"] = "sfPro"
    texture_strength: Literal["off", "subtle", "medium"] = "subtle"
    tint_window_chrome: bool = True
    texture_preset: Literal["cedarSmoke", "warmLinen", "fogPaper", "basaltWash"] = "cedarSmoke"
    show_pet: bool = True


class UISettings(BaseModel):
    model_config = ConfigDict(extra="forbid")

    owner_name: str = ""
    sounds_enabled: bool = True
    default_model: str | None = None
    approval_mode: Mode = "auto"
    appearance: Appearance = Field(default_factory=Appearance)


class MemoryInput(BaseModel):
    title: str = Field(min_length=1, max_length=200)
    body: str = Field(min_length=1, max_length=MAX_MEMORY_CHARS - 202)
    scope: str = "global"


class CalendarInput(BaseModel):
    title: str = Field(min_length=1, max_length=500)
    start_iso: datetime
    end_iso: datetime
    location: str = ""
    calendar: str = "Local"


def _read(path: Path) -> JSON:
    try:
        return json.loads(path.read_text())
    except FileNotFoundError:
        return {}


def _write(path: Path, data: JSON) -> None:
    write_json_atomic(path, data, indent=None, ensure_ascii=False)


def _stat_sig(path: Path) -> tuple[int, int] | None:
    try:
        info = os.stat(path)
    except FileNotFoundError:
        return None
    return (info.st_mtime_ns, info.st_size)


def _instant(value: str) -> datetime:
    return datetime.fromisoformat(value).astimezone()


def _owner_name(config: UISettings) -> str:
    if name := config.owner_name.strip():
        return name
    try:
        names = pwd.getpwuid(os.getuid()).pw_gecos.split(",", 1)[0].split()
        return names[0] if names else ""
    except KeyError:
        return ""


@lru_cache(maxsize=1)
def _mac_name() -> str:
    if platform.system() == "Darwin":
        try:
            name = subprocess.check_output(
                ["/usr/sbin/sysctl", "-n", "hw.model"],
                text=True,
                stderr=subprocess.DEVNULL,
                timeout=1,
            ).strip()
            if name:
                return name
        except (OSError, subprocess.SubprocessError):
            pass
    return "This Mac"


def _google_events(connections: Connections, begin: datetime, end: datetime) -> list[JSON]:
    binding = connections.capture_binding()
    account = binding.accounts.get("googlecalendar")
    if account is None:
        return []
    client = connections.client().client
    events = []
    args: JSON = {
        "calendarId": "primary",
        "timeMin": begin.isoformat(),
        "timeMax": end.isoformat(),
        "singleEvents": True,
        "maxResults": 250,
    }
    for _ in range(MAX_PAGES):
        if connections.stored() != binding:
            raise RuntimeError("Calendar account changed.")
        response = client.tools.execute(
            LIST, arguments=args, user_id=binding.owner, connected_account_id=account
        ).model_dump()
        if not response.get("successful"):
            raise RuntimeError("Calendar read failed.")
        data = response["data"]
        zone = ZoneInfo(data.get("timeZone") or "UTC")
        for item in data.get("items", []):
            if item.get("status") == "cancelled":
                continue
            start = item["start"]
            finish = item["end"]
            events.append(
                {
                    "id": "google:" + item["id"],
                    "title": item.get("summary") or "Untitled event",
                    "start_iso": start.get("dateTime")
                    or datetime.combine(
                        date.fromisoformat(start["date"]), wall_time.min, zone
                    ).isoformat(),
                    "end_iso": finish.get("dateTime")
                    or datetime.combine(
                        date.fromisoformat(finish["date"]), wall_time.min, zone
                    ).isoformat(),
                    "calendar": "Google Calendar",
                    "location": item.get("location") or "",
                }
            )
        if not (token := data.get("nextPageToken")):
            break
        args["pageToken"] = token
    if connections.stored() != binding:
        raise RuntimeError("Calendar account changed.")
    return events


def _memory_item(
    item_id: str,
    title: str,
    body: str,
    scope: str,
    source: str,
    updated: str,
    history: JSON,
) -> JSON:
    changes = history.get(item_id, {}).get("changelog", [])
    return {
        "id": item_id,
        "title": title,
        "body": body,
        "scope": scope,
        "source": source,
        "updated_at": changes[-1]["at"] if changes else updated,
        "status": "active",
        "changelog": changes,
    }


def _record_memory(memory_path: Path, history: JSON, item: JSON, action: str) -> JSON:
    at = datetime.now(UTC).isoformat()
    entry = {
        **item,
        "updated_at": at,
        "changelog": [*item["changelog"], {"at": at, "action": action, "detail": ""}],
    }
    if action == "retracted":
        entry.update(status="retracted", body="")
    history[item["id"]] = {**entry, "body": ""}
    _write(memory_path, history)
    return entry


def _suggestion(kind: str, label: str, icon: str, detail: str = "", key: str = "") -> JSON:
    return {
        "id": f"{kind}:{key or label.lower().replace(' ', '-')}",
        "kind": kind,
        "icon": icon,
        "label": label,
        "detail": detail,
        "chip_text": label,
        "insert_text": label + " ",
    }


def _question_subtitle(item: Any) -> str:
    subtitle = item.reference
    if item.tool == "ask_user" and ("questions" in item.args or "question" in item.args):
        with suppress(TypeError, ValueError):
            return questions_of(item.args)[0].question
    return subtitle


@dataclass
class _CompanionContext:
    settings: Settings
    runner: Runner
    connections: Connections | None
    profiles: ProfileStore
    switch_mode: Callable[[Mode], object]
    memory_lock: asyncio.Lock = field(default_factory=asyncio.Lock)
    pairing_code: str = ""
    pairing_deadline: float = 0.0
    _cached_settings: UISettings | None = None
    _cached_settings_sig: tuple[tuple[int, int] | None, tuple[int, int] | None] | None = None

    @property
    def log(self):
        return self.runner.hub.log

    @property
    def preferences(self):
        pref = self.runner.harness.preferences
        assert pref is not None
        return pref

    @property
    def memory(self):
        mem = self.runner.harness.memory
        assert mem is not None
        return mem

    @property
    def store(self):
        store = self.memory.store
        assert not callable(store)
        return store

    @property
    def settings_path(self) -> Path:
        return self.settings.data_dir / "ui_settings.json"

    @property
    def memory_path(self) -> Path:
        return self.settings.data_dir / "about_you_log.json"

    @property
    def calendar_path(self) -> Path:
        return self.settings.data_dir / "local_calendar.json"

    def apply_saved_default_model(self) -> None:
        try:
            model = _read(self.settings_path).get("default_model")
        except (OSError, ValueError):
            logger.warning("Could not read the saved companion model.")
            model = None
        if isinstance(model, str) and any(
            spec.id == model for spec in self.runner.gateway.registry.models
        ):
            self.runner.set_model(self.log.primary_session(), model)

    def _settings_sig(self) -> tuple[tuple[int, int] | None, tuple[int, int] | None]:
        return (_stat_sig(self.settings_path), _stat_sig(self.profiles.path))

    def settings_view(self) -> UISettings:
        sig = self._settings_sig()
        if self._cached_settings is not None and self._cached_settings_sig == sig:
            return self._cached_settings
        loaded = UISettings.model_validate(
            {**_read(self.settings_path), "approval_mode": self.profiles.load()}
        )
        self._cached_settings = loaded
        self._cached_settings_sig = sig
        return loaded

    def patch_settings(self, patch: JSON) -> UISettings:
        current = self.settings_view()
        merged = {**current.model_dump(), **patch}
        if isinstance(patch.get("appearance"), dict):
            merged["appearance"] = {**current.appearance.model_dump(), **patch["appearance"]}
        try:
            updated = UISettings.model_validate(merged)
            if "default_model" in patch:
                self.runner.set_model(self.log.primary_session(), updated.default_model)
        except (ValidationError, ValueError) as exc:
            raise HTTPException(422, str(exc)) from None
        if "approval_mode" in patch:
            self.switch_mode(updated.approval_mode)
        _write(self.settings_path, updated.model_dump())
        self._cached_settings = updated
        self._cached_settings_sig = self._settings_sig()
        return updated

    def active_routines(self) -> list[RoutineDefinition]:
        if self.runner.routines is None:
            return []
        return [item for item in self.runner.routines.list_routines() if item.status == "active"]

    def day_events(self, day: date, *, live: bool) -> tuple[list[JSON], str]:
        begin = datetime.combine(day, wall_time.min).astimezone()
        end = datetime.combine(day + timedelta(days=1), wall_time.min).astimezone()
        events = [
            event
            for event in _read(self.calendar_path).get("events", [])
            if _instant(event["start_iso"]) < end and _instant(event["end_iso"]) > begin
        ]
        source = "local" if self.calendar_path.exists() else "not_connected"
        if live and self.connections is not None:
            try:
                if "googlecalendar" in self.connections.accounts():
                    events.extend(_google_events(self.connections, begin, end))
                    source = "google"
            except (ConnectionError, RuntimeError, KeyError, ValueError) as exc:
                logger.warning("Connected calendar unavailable (%s)", type(exc).__name__)
        return sorted(events, key=lambda event: _instant(event["start_iso"])), source

    async def active_memory(self, history: JSON) -> dict[str, tuple[JSON, str, str]]:
        items: dict[str, tuple[JSON, str, str]] = {}
        for pref in self.preferences.list_preferences():
            suffix = pref.key if pref.scope == "global" else f"{pref.scope}:{pref.key}"
            item_id = f"pref:{suffix}"
            item = _memory_item(
                item_id,
                pref.key.replace("-", " ").replace("_", " "),
                pref.value or "",
                pref.scope,
                "Conversation" if pref.source == "learned" else "Saved preference",
                pref.updated_at,
                history,
            )
            items[item_id] = (item, pref.scope, pref.key)
        prefix = self.preferences.memory_scope + "/"
        for path in await self.store.list_paths(prefix, limit=10000):
            note = await self.store.read(path, max_chars=MAX_MEMORY_CHARS)
            if note is None:
                continue
            saved_at = (note.metadata or {}).get("updated_at", "")
            if path == self.preferences.memory_path:
                body = "\n".join(split_memory_sections(note.content))
                title = "Facts"
            else:
                header, separator, remainder = note.content.partition("\n\n")
                has_title = bool(separator and header.startswith("# ") and "\n" not in header)
                title = header[2:] if has_title else Path(path).stem
                body = remainder if has_title else note.content
            if body.strip():
                item_id = f"fact:{sha256(path.encode()).hexdigest()[:32]}"
                scope = history.get(item_id, {}).get("scope", "fact")
                item = _memory_item(item_id, title, body, scope, "Memory note", saved_at, history)
                items[item_id] = (item, path, note.version)
        return items

    def pairing(self, rotate: bool = False) -> JSON:
        now = time.monotonic()
        if rotate or now >= self.pairing_deadline:
            previous = self.pairing_code
            while self.pairing_code == previous:
                digits = f"{secrets.randbelow(1_000_000):06d}"
                self.pairing_code = f"{digits[:3]}-{digits[3:]}"
            self.pairing_deadline = now + 600
        return {
            "code": self.pairing_code,
            "expires_in_seconds": min(600, int(self.pairing_deadline - now + 0.999)),
        }

    def get_calendar_payload(self, day: date | None) -> JSON:
        resolved_day = day or datetime.now().astimezone().date()
        events, source = self.day_events(resolved_day, live=True)
        return {
            "date": resolved_day.isoformat(),
            "calendar_name": "All calendars",
            "connected": source != "not_connected",
            "events": events,
            "source": source,
        }

    def add_calendar_event(self, body: CalendarInput) -> JSON:
        start, end = body.start_iso, body.end_iso
        if (
            not body.title.strip()
            or start.utcoffset() is None
            or end.utcoffset() is None
            or end <= start
        ):
            raise HTTPException(422, "Enter a title and an increasing range with timezone offsets.")
        event = {
            **body.model_dump(mode="json"),
            "title": body.title.strip(),
            "id": f"local:{uuid4().hex}",
            "start_iso": start.astimezone().isoformat(),
            "end_iso": end.astimezone().isoformat(),
        }
        events = _read(self.calendar_path).get("events", [])
        _write(self.calendar_path, {"events": [*events, event]})
        return event

    def home_payload(self) -> JSON:
        now = datetime.now().astimezone()
        name = _owner_name(self.settings_view())
        if (
            not name
            and (owner := self.preferences.get("global", "owner_name"))
            and owner.status == "active"
        ):
            name = owner.value or ""
        period = "morning" if now.hour < 12 else "afternoon" if now.hour < 18 else "evening"
        snap = self.runner.snapshot(self.log.primary_session())
        attention: list[JSON] = [
            {
                "id": f"{'question' if item.tool == 'ask_user' else 'approval'}:{item.approval_id}",
                "kind": "question" if item.tool == "ask_user" else "approval",
                "ref_id": item.approval_id,
                "title": (
                    "Bud has a question"
                    if item.tool == "ask_user"
                    else item.tool.replace("_", " ").capitalize()
                ),
                "subtitle": _question_subtitle(item),
                "icon": "envelope" if item.preview else "exclamationmark.circle",
            }
            for item in snap.pending_approvals
        ]
        attention.extend(
            {
                "id": f"setup:{item.capability}",
                "kind": "setup",
                "ref_id": item.capability,
                "title": item.label,
                "subtitle": item.reason,
                "icon": "exclamationmark.circle",
            }
            for item in snap.pending_setup
        )
        events, _ = self.day_events(now.date(), live=False)
        return {
            "owner_name": name,
            "greeting": f"Good {period}, {name}." if name else "Good afternoon.",
            "now_iso": now.isoformat(),
            "needs_you": attention,
            "next_event": next(
                (item for item in events if _instant(item["start_iso"]) >= now), None
            ),
            "suggested": [
                *_STATIC_HOME_SUGGESTIONS,
                *[
                    {"id": f"routine:{item.routine_id}", "title": item.title, "prompt": item.prompt}
                    for item in self.active_routines()
                ],
            ],
        }

    async def get_memory_payload(self) -> JSON:
        async with self.memory_lock:
            history = _read(self.memory_path)
            active = await self.active_memory(history)
            return {
                "items": [item for item, _, _ in active.values()]
                + [
                    item
                    for key, item in history.items()
                    if key not in active and item["status"] == "retracted"
                ]
            }

    async def add_memory_note(self, body: MemoryInput) -> JSON:
        title, content = body.title.strip(), body.body.strip()
        if not title or not content or len(title.splitlines()) != 1:
            raise HTTPException(422, "Enter a single-line title and a note.")
        if body.scope not in ("global", "fact") and not re.fullmatch(
            r"skill:[a-z0-9-]{1,64}", body.scope
        ):
            raise HTTPException(422, "Unknown memory scope.")
        text = f"# {title}\n\n{content}"
        if (
            self.memory.scanner
            and self.memory.scanner.scan(text, source="memory:about-you").findings
        ):
            raise HTTPException(422, "The note did not pass Bud's memory scan.")
        async with self.memory_lock:
            history = _read(self.memory_path)
            path = f"{self.preferences.memory_scope}/about-you-{uuid4().hex}.md"
            item_id = f"fact:{sha256(path.encode()).hexdigest()[:32]}"
            await self.store.write(path, text, expected_version=None)
            item = _memory_item(item_id, title, content, body.scope, "Memory note", "", history)
            return _record_memory(self.memory_path, history, item, "saved")

    async def delete_memory_note(self, item_id: str) -> JSON:
        async with self.memory_lock:
            history = _read(self.memory_path)
            active = await self.active_memory(history)
            if item_id in active:
                item, key, version = active[item_id]
                try:
                    if item_id.startswith("pref:"):
                        await self.preferences.forget(key, version)
                    elif key == self.preferences.memory_path:
                        note = await self.store.read(key, max_chars=MAX_MEMORY_CHARS)
                        if note is None or note.version != version or note.truncated:
                            raise MemoryConflictError("Memory changed.")
                        records = self.preferences.list_preferences(include_forgotten=True)
                        retained = render_memory_document(
                            [rec for rec in records if rec.status == "active"],
                            [rec for rec in records if rec.status == "forgotten"],
                            [],
                        )
                        await self.store.write(key, retained, expected_version=version)
                    else:
                        await self.store.delete(key, expected_version=version)
                except MemoryConflictError:
                    raise HTTPException(409, "Memory changed. Refresh and try again.") from None
                _record_memory(self.memory_path, history, item, "retracted")
            elif history.get(item_id, {}).get("status") != "retracted":
                raise HTTPException(404, "Unknown memory item.")
            return {"status": "retracted", "id": item_id}

    async def suggest_intents(self, q: str) -> JSON:
        query = q.strip().casefold()
        suggestions = [_suggestion("action", label, icon) for label, icon in _STATIC_INTENTS]
        suggestions.extend(
            _suggestion("routine", r.title, "clock", r.prompt, r.routine_id)
            for r in self.active_routines()
        )
        suggestions.extend(
            _suggestion("time", label, "calendar") for label in ("Today", "Tomorrow", "Next week")
        )
        slot = query.rsplit(maxsplit=1)[-1] if query else ""
        people_slot = slot in {"with", "to"}
        time_slot = slot in {"at", "on", "when"}
        if slot:
            prefix = self.preferences.memory_scope + "/contacts/"
            for path in await self.store.list_paths(prefix, limit=20):
                note = await self.store.read(path, max_chars=1000)
                if note and (address := re.search(r"[\w.+-]+@[\w.-]+\.[a-zA-Z]{2,}", note.content)):
                    label = Path(path).stem.replace("-", " ")
                    suggestions.append(
                        _suggestion("person", label, "person", address[0], address[0])
                    )
        matches = [
            item
            for item in suggestions
            if query in item["label"].casefold()
            or (slot and slot in f"{item['label']} {item['detail']}".casefold())
            or (people_slot and item["kind"] in {"person", "time"})
            or (time_slot and item["kind"] == "time")
        ]
        return {
            "query": q,
            "slots": ["WHO?", "WHEN?"] if people_slot else ["WHEN?"] if time_slot else [],
            "suggestions": matches[:12],
        }

    def computers_payload(self, request: Request) -> JSON:
        host, port = request.scope.get("server") or (self.settings.host, self.settings.port)
        if ":" in host and not host.startswith("["):
            host = f"[{host}]"
        return {
            "machines": [
                {
                    "id": "this-mac",
                    "name": _mac_name(),
                    "subtitle": socket.gethostname(),
                    "kind": "mac",
                    "connected": True,
                },
                {
                    "id": "local-browser",
                    "name": "Browser on this Mac",
                    "subtitle": "Browse helper",
                    "kind": "browser",
                    "connected": browser.executable() is not None,
                },
            ],
            "pairing": self.pairing(),
            "relay_address": urlunsplit(("http", f"{host}:{port}", "", "", "")),
            "data_dir": str(self.settings.data_dir),
        }


def register_redesign_routes(
    app: FastAPI,
    *,
    settings: Settings,
    runner: Runner,
    connections: Connections | None,
    profiles: ProfileStore,
    switch_mode: Callable[[Mode], object],
) -> None:
    ctx = _CompanionContext(
        settings=settings,
        runner=runner,
        connections=connections,
        profiles=profiles,
        switch_mode=switch_mode,
    )
    ctx.apply_saved_default_model()

    @app.get("/settings")
    async def get_ui_settings() -> UISettings:
        return ctx.settings_view()

    @app.patch("/settings")
    async def patch_ui_settings(patch: JSON) -> UISettings:
        return ctx.patch_settings(patch)

    @app.get("/calendar/events")
    def get_calendar(date: date | None = None) -> JSON:
        return ctx.get_calendar_payload(date)

    @app.post("/calendar/events", status_code=201)
    async def add_calendar(body: CalendarInput) -> JSON:
        return ctx.add_calendar_event(body)

    @app.get("/home")
    def home() -> JSON:
        return ctx.home_payload()

    @app.get("/memory")
    async def get_memory() -> JSON:
        return await ctx.get_memory_payload()

    @app.post("/memory", status_code=201)
    async def add_memory(body: MemoryInput) -> JSON:
        return await ctx.add_memory_note(body)

    @app.delete("/memory/{item_id}")
    async def delete_memory(item_id: str) -> JSON:
        return await ctx.delete_memory_note(item_id)

    @app.get("/intent/suggest")
    async def suggest(q: str = "") -> JSON:
        return await ctx.suggest_intents(q)

    @app.get("/computers")
    async def computers(request: Request) -> JSON:
        return ctx.computers_payload(request)

    @app.post("/computers/pair")
    async def rotate_pairing() -> JSON:
        return ctx.pairing(rotate=True)
