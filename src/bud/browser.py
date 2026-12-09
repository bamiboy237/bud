"""bud's browser: OpenCode Browse, which drives the person's own Chrome through an extension.

Bud runs its own Browse relay, with its own home folder in ~/.bud/browse and its own port,
so it can ask for Browse's small typed tools (navigate, snapshot, click, fill, ...) instead
of one tool that runs any JavaScript. The extension connects to one relay at a time:
pairing it with Bud's relay disconnects any other agent that used Browse.

Bud offers a chosen set of Browse's tools as `browser_*`, loaded only when the model searches
for them, and only after the owner turned the browser on. Reading a page runs unasked. Each
step that acts on a page (opening, clicking, typing) goes to the approval reviewer in auto
mode and to the owner in strict mode. Uploading a file always asks the owner. Running
arbitrary JavaScript, Browse's settings, and the other tools are never offered.

The owner turns the browser on once, after a caution that says what that allows
(enable_browser, which always asks and offers no standing grant).

The Mac app ships the `browse` program and copies it to ~/.bud/bin, where Browse keeps it up
to date with its own updater. A `browse` the owner installed is used when Bud's copy is
missing.
"""

import asyncio
import contextlib
import json
import logging
import os
import re
import shutil
import subprocess
import threading
from collections.abc import Callable
from dataclasses import dataclass, replace
from pathlib import Path
from typing import TYPE_CHECKING, Any
from urllib.parse import urlsplit

from pydantic_ai import RunContext, Tool
from pydantic_ai.exceptions import ToolFailed
from pydantic_ai.mcp import MCPToolset, StdioTransport
from pydantic_ai.tools import ToolDefinition
from pydantic_ai.toolsets import AbstractToolset, DeferredLoadingToolset
from pydantic_ai.toolsets.abstract import ToolsetTool

from bud.composio.binding import ConnectionError
from bud.core.io import write_json_atomic
from bud.core.setup import SetupEntry, SetupInitiation, SetupStatus
from bud.harness.actions import Policy

if TYPE_CHECKING:
    from bud.core.browser_view import BrowserView

logger = logging.getLogger(__name__)

PREFIX = "browser"
# Read the page or wait for the person: these change nothing, so they run unasked.
READS = frozenset(
    f"{PREFIX}_{name}" for name in ("status", "snapshot", "screenshot", "scroll", "wait_for")
) | {f"{PREFIX}_handoff"}
# Act on a page: reviewed in auto mode, asked in strict mode.
STEPS = frozenset(
    f"{PREFIX}_{name}"
    for name in (
        "tabs",
        "navigate",
        "click",
        "fill",
        "type",
        "press",
        "select",
        "hover",
        "drag",
        "dialog",
    )
)
# Hands a local file to a website: the owner always decides.
UPLOAD = f"{PREFIX}_upload"
TABS = f"{PREFIX}_tabs"
TOOLS = READS | STEPS | {UPLOAD}
ENABLE = "enable_browser"
DISABLE = "disable_browser"
OPEN_CHROME = "open_chrome"
# How long to wait for the extension after Chrome opens.
CONNECT_SECONDS = 30
# Bud's relay port. Browse's own default is 19988; another port keeps the two apart.
PORT = 19989
# Beside Bud's own copy of browse, outside the workspace, so shell commands cannot touch the
# relay's token or pairing.
RELAY_HOME = Path.home() / ".bud" / "browse"
EXTENSION_URL = "https://chromewebstore.google.com/detail/mfnicocicmmlkpjnaffgihfjhdgjkdjg"
INSTALL = "curl -fsSL https://opencode.ai/browse/install | bash"
CAUTION = (
    "Bud will use your own Chrome, signed in as you, including Gmail and Calendar: it can "
    "open pages, click, type, and submit forms. Risky steps, such as paying, sending, "
    "deleting, or typing a password, ask you first. A page can still try to trick Bud. Other "
    "apps lose the browse extension while Bud uses it. Turn it off at any time."
)
GUIDANCE = """browser_* tools use the person's own Chrome, with their tabs and sign-ins.
Never call enable_browser for plain web lookups or public pages before trying search_web and
read_webpage. Only fall back to enable_browser when search_web or read_webpage cannot do the
job (sign-ins, clicking/typing/forms, or when the person asks for their browser).
When the browser is needed, call enable_browser, which shows the person what that allows, then
call search_tools with "browser" in the same turn and continue the task. Do not stop to announce
that the browser is on.
- Use the browser only when the task needs the person's own Chrome: their sign-ins, a page you
  must click or type in, or when they ask for their browser. To read a public page, use
  read_webpage instead, and do not turn the browser on for it.
- Reuse tabs. Before opening a page, call browser_tabs with action "list"; if a tab you opened
  already shows the page, pass its id as tab. Pass the tab id from navigate to every later call.
- Do not set readOnly or allowedOrigins unless the person asks: a read-only tab cannot click.
- Work in small steps: one browser_snapshot to read a page, act on one element by its ref,
  then snapshot again to check. Take a screenshot only when the layout itself matters.
  The snapshot leaves out a heading that repeats the page title; navigate returns the title.
- When the task is done, close the tabs you opened with browser_tabs action "close".
- Use browser_handoff when only the person can act, such as signing in or paying.
- If browser_status says no browser is connected, call open_chrome; if Chrome is open and
  still not connected, call setup_capability with "browser".
- Call disable_browser when the person asks to stop.
"""


@dataclass(frozen=True)
class Relay:
    """Bud's own Browse relay: its home folder and port, passed to every browse process."""

    home: Path
    port: int = PORT

    def env(self) -> dict[str, str]:
        return {
            **os.environ,
            "OPENCODE_BROWSER_HOME": str(self.home),
            "OPENCODE_BROWSER_PORT": str(self.port),
            "OPENCODE_BROWSER_TOOLS": "plain",
        }

    def run(self, path: Path, *args: str, timeout: float) -> str:
        self.home.mkdir(parents=True, exist_ok=True, mode=0o700)
        return subprocess.run(
            [str(path), *args],
            capture_output=True,
            text=True,
            timeout=timeout,
            check=True,
            env=self.env(),
        ).stdout


class Consent:
    """Whether the owner turned the browser on, kept across restarts."""

    def __init__(self, path: Path) -> None:
        self.path = path

    def on(self) -> bool:
        try:
            return json.loads(self.path.read_text()).get("on") is True
        except (OSError, ValueError, AttributeError):
            return False

    def set(self, on: bool) -> None:
        write_json_atomic(self.path, {"on": on}, indent=None)


def allow_tools(policy: Policy) -> None:
    """Reads run unasked. Steps and uploads ask the owner; auto mode hands steps to the
    reviewer (bud.core.profiles). No standing grant covers a step, an upload, or turning the
    browser on. Opening Chrome asks, and may be always allowed. Turning it off never asks."""
    policy.tools.update(dict.fromkeys(READS | {DISABLE}, "allow"))
    policy.tools.update(dict.fromkeys(STEPS | {UPLOAD, ENABLE, OPEN_CHROME}, "ask"))
    policy.no_grants = policy.no_grants | STEPS | {UPLOAD, ENABLE}


def launch_chrome() -> None:
    """Opens Chrome, or brings it forward, the way the Dock does."""
    subprocess.run(["open", "-a", "Google Chrome"], check=True, capture_output=True, timeout=15)


def control_tools(
    consent: Consent,
    relay: Relay,
    find: Callable[[], Path | None] | None = None,
    launch: Callable[[], None] = launch_chrome,
    *,
    view: "BrowserView | None" = None,
) -> list[Tool[None]]:
    locate = find or executable

    def enable_browser(ctx: RunContext[None]) -> str:
        """Ask the person to let you use their own Chrome. Only call this as a fallback when
        search_web and read_webpage cannot do the job (sign-ins, clicking/typing/forms, or when
        the person explicitly asks for their browser). Never call this for plain public web
        lookups before trying search_web or read_webpage. While the browser is already on, it
        asks nothing and says so."""
        if consent.on():
            return 'The browser is already on. Call search_tools with "browser" and continue.'
        if not ctx.tool_call_approved:
            # Passed unasked because the browser was on, then turned off before this ran.
            return "The browser was turned off. Call enable_browser again to ask the person."
        consent.set(True)
        return 'The browser is on. Call search_tools with "browser" and continue the task.'

    def disable_browser() -> str:
        """Turn the browser off, when the person asks you to stop using it."""
        consent.set(False)
        return "The browser is off."

    async def open_chrome() -> str:
        """Open the person's Chrome when browser_status says no browser is connected, then
        wait for the browse extension to connect."""
        if view is not None and view.private:
            return "The owner is using private input. Wait for the browser handback."
        if not consent.on():
            return "The browser is off. Call enable_browser first."
        path = locate()
        if path is None:
            return 'Browse is not installed. Call setup_capability with "browser".'
        if await connected_now(path, relay):
            return "Chrome is already connected."
        try:
            await asyncio.to_thread(launch)
        except (OSError, subprocess.SubprocessError):
            return "Chrome could not be opened. Ask the person to open it."
        deadline = asyncio.get_running_loop().time() + CONNECT_SECONDS
        while asyncio.get_running_loop().time() < deadline:
            await asyncio.sleep(1)
            if await connected_now(path, relay):
                return "Chrome is open and connected. Continue with the browser tools."
        return (
            "Chrome is open, but the browse extension did not connect. Call "
            'setup_capability with "browser" to pair it.'
        )

    async def while_on(ctx: RunContext[None], tool_def: ToolDefinition) -> ToolDefinition | None:
        # Offered only while the browser is on, so an approval never ends in "it's off".
        return tool_def if consent.on() else None

    return [Tool(enable_browser), Tool(disable_browser), Tool(open_chrome, prepare=while_on)]


def executable() -> Path | None:
    """Bud's own copy of browse, then the installer's default, then one on PATH."""
    bud_home = os.environ.get("BUD_HOME", "").strip()
    candidates = [
        Path.home() / ".bud" / "bin" / "browse",
        Path.home() / ".local" / "bin" / "browse",
    ]
    if bud_home:
        candidates.insert(0, Path(bud_home).expanduser() / "bin" / "browse")
    for candidate in candidates:
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate
    found = shutil.which("browse")
    return Path(found) if found else None


# Page actions that need the tab they act on. Without one, Browse acts on a tab the reviewer
# cannot see, so Bud refuses the call instead.
NEEDS_TAB = (STEPS - {f"{PREFIX}_navigate", f"{PREFIX}_tabs"}) | {UPLOAD}


@dataclass
class BrowseTools(AbstractToolset[None]):
    """Browse's chosen tools as browser_*, offered and callable only while the owner has the
    browser on. Each listing and each call opens its own short connection to `browse mcp`
    and closes it in the same task, so no connection outlives a step, races another run, or
    goes stale when Browse restarts. Bud's relay keeps the tabs between calls."""

    path: Path
    consent: Consent
    relay: Relay
    view: "BrowserView | None" = None

    @property
    def id(self) -> str | None:
        return "browse"

    def _connect(self) -> AbstractToolset[None]:
        self.relay.home.mkdir(parents=True, exist_ok=True, mode=0o700)
        remote = MCPToolset(
            StdioTransport(str(self.path), ["mcp"], env=self.relay.env()),
            init_timeout=30,
            read_timeout=180,
            max_retries=0,
            # A stale ref or a closed Chrome is the model's to handle, not a failed run.
            tool_error_behavior="failed",
            include_instructions=False,
            prefer_tasks=False,
        )
        return remote.prefixed(PREFIX).filtered(lambda ctx, tool: tool.name in TOOLS)

    async def get_tools(self, ctx: RunContext[None]) -> dict[str, ToolsetTool[None]]:
        if not self.consent.on():
            return {}
        try:
            async with self._connect() as connection:
                tools = await connection.get_tools(ctx)
        except Exception as exc:  # noqa: BLE001 - fail closed when Browse MCP server fails to start
            # browser_status cannot explain a Browse that will not start; the tools stay away.
            logger.warning("browse mcp did not list its tools: %s", type(exc).__name__)
            return {}
        return {name: replace(tool, toolset=self) for name, tool in tools.items()}

    async def call_tool(
        self, name: str, tool_args: dict[str, Any], ctx: RunContext[None], tool: ToolsetTool[None]
    ) -> Any:
        if not self.consent.on():
            return "The browser is off, so nothing was done."
        if name in NEEDS_TAB and tool_args.get("tab") is None:
            return "Nothing was done: pass the tab id from browser_navigate as tab."
        if self.view is None:
            return await self._call(name, tool_args, ctx)
        while True:
            await self.view.ready.wait()
            async with self.view.lock:
                if self.view.private:
                    continue
                if not self.consent.on():
                    return "The browser is off, so nothing was done."
                if name == "browser_handoff":
                    tab, message = tool_args.get("tab"), tool_args.get("message")
                    if not isinstance(tab, (int, str)) or not isinstance(message, str):
                        return "Pass the tab id and a message for the owner."
                    return await self.view.request_handoff(self.path, str(tab), message)
                return await self._call(name, tool_args, ctx)

    async def _call(self, name: str, tool_args: dict[str, Any], ctx: RunContext[None]) -> Any:
        try:
            async with self._connect() as connection:
                tools = await connection.get_tools(ctx)
                if name not in tools:
                    return f"{name} is not available right now, so nothing was done."
                result = await connection.call_tool(name, tool_args, ctx, tools[name])
                if self.view is not None:
                    tab = _tool_tab(name, tool_args, result)
                    if tab is not None:
                        self.view.active_tab = tab
                return result
        except ToolFailed:
            raise  # Browse's own error message, which the model sees and can act on
        except Exception as exc:  # noqa: BLE001 - translate any MCP transport failure to safe message
            logger.warning("browse mcp failed during %s: %s", name, type(exc).__name__)
            return "Browse could not be reached, so nothing was done. Call browser_status."


def _tool_tab(name: str, args: dict[str, Any], result: Any) -> str | None:
    opens_tab = name == "browser_navigate" or (name == TABS and args.get("action") == "new")
    if not opens_tab and name not in TOOLS - {TABS, "browser_status"}:
        return None
    tab = args.get("tab")
    if opens_tab:
        if isinstance(result, str):
            try:
                result = json.loads(result)
            except ValueError:
                result = None
        if isinstance(result, dict):
            tab = result.get("tab") or tab
    if type(tab) is int or isinstance(tab, str):
        return str(tab) if re.fullmatch(r"[a-zA-Z0-9_-]{1,64}", str(tab)) else None
    return None


def toolset(
    path: Path, consent: Consent, relay: Relay, view: "BrowserView | None" = None
) -> AbstractToolset[None]:
    """Browse's chosen tools, deferred until the model searches for them."""
    return DeferredLoadingToolset(BrowseTools(path, consent, relay, view))


def _site(url: object) -> str:
    """A page's scheme, host, and path, without the query or fragment where pages put
    tracking data or injected text, on one short line."""
    parts = urlsplit(str(url))
    shown = f"{parts.scheme}://{parts.netloc}{parts.path}" if parts.netloc else "an unknown page"
    return " ".join(shown.split())[:160]


async def _tabs(path: Path, relay: Relay) -> list[dict[str, Any]]:
    """Browse's tab list, without blocking Bud while Browse answers."""
    relay.home.mkdir(parents=True, exist_ok=True, mode=0o700)
    try:
        process = await asyncio.create_subprocess_exec(
            str(path),
            "tabs",
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.DEVNULL,
            env=relay.env(),
        )
        try:
            out, _ = await asyncio.wait_for(process.communicate(), timeout=5)
        except TimeoutError:
            process.kill()
            await process.wait()
            return []
        tabs = json.loads(out).get("tabs", [])
        return [tab for tab in tabs if isinstance(tab, dict)] if isinstance(tabs, list) else []
    except (OSError, ValueError, AttributeError):
        return []


# A ref Browse hands out ("e21", or "a5" in aria mode). Anything else never reaches a script.
REF = re.compile(r"[a-z]\d{1,6}")
# Reads one element and changes nothing: its tag, role, label, the link it opens, whether it
# runs its own script, and whether it sits in a form.
ELEMENT_SCRIPT = """
const el = ref(%s);
return await el.evaluate(e => {
  const a = e.closest("a[href]");
  const raw = a ? (a.getAttribute("href") || "").trim() : null;
  const label = (e.getAttribute("aria-label") || e.innerText || e.value || "").trim();
  return {
    tag: e.tagName.toLowerCase(),
    role: e.getAttribute("role"),
    type: e.getAttribute("type"),
    label: label.slice(0, 120),
    href: a && typeof a.href === "string" ? a.href : null,
    // "#", "#top", or empty: the link goes nowhere, so a listener does whatever it does.
    in_page: raw !== null && (raw === "" || raw.startsWith("#")),
    script: [e, a].some(x => x && ["onclick", "onmousedown", "onmouseup", "onpointerdown",
      "onpointerup", "onauxclick", "ontouchstart", "ontouchend"].some(n => x.hasAttribute(n))),
    form: !!e.closest("form"),
  };
});
"""


async def _element(path: Path, relay: Relay, tab: object, ref: str) -> str | None:
    """What one element is, read from the page itself: 'link "Play" to https://...' or
    'button "Delete" in a form'. None when Browse cannot say."""
    if not REF.fullmatch(ref):
        return None
    try:
        process = await asyncio.create_subprocess_exec(
            str(path),
            "execute",
            ELEMENT_SCRIPT % json.dumps(ref),
            f"--tab={tab}",
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.DEVNULL,
            env=relay.env(),
        )
        try:
            out, _ = await asyncio.wait_for(process.communicate(), timeout=5)
        except TimeoutError:
            process.kill()
            await process.wait()
            return None
    except OSError:
        return None
    found: dict[str, Any] | None = None
    for line in reversed(out.decode("utf-8", "replace").splitlines()):
        with contextlib.suppress(ValueError):
            data = json.loads(line)
            if isinstance(data, dict) and "tag" in data:
                found = data
                break
    if found is None:
        return None
    return describe_element(found)


# ARIA roles an element may claim on the card. Anything else, which the page could use to
# write its own text onto the card, is left out.
ROLES = frozenset(
    {
        "link",
        "button",
        "checkbox",
        "radio",
        "switch",
        "tab",
        "menuitem",
        "menuitemcheckbox",
        "menuitemradio",
        "option",
        "textbox",
        "searchbox",
        "combobox",
        "slider",
        "spinbutton",
        "listitem",
        "treeitem",
        "gridcell",
        "row",
        "cell",
        "img",
        "heading",
    }
)


def _page_text(value: object, limit: int) -> str:
    """Page-supplied text made safe to quote on a card: one line, no quotes or control
    characters, so it cannot pose as Bud's own words."""
    text = "".join(c if c.isprintable() else " " for c in str(value or ""))
    return " ".join(text.replace('"', "'").split())[:limit]


def _address(href: str) -> str:
    """A link's address, whole when short; a long one keeps its start and its end, where an
    action like /delete would be."""
    href = _page_text(href, 2000).replace(" ", "%20")
    return href if len(href) <= 300 else f"{href[:180]}...{href[-110:]}"


def describe_element(found: dict[str, Any]) -> str:
    """Plain words for an element. A link names where it really goes; a script or a form says
    so, since then the destination does not tell the whole story."""
    role = _page_text(found.get("role"), 30).lower()
    tag = _page_text(found.get("tag"), 20).lower() or "element"
    href = found.get("href")
    kind = role if role in ROLES else ("link" if href else "button" if tag == "button" else tag)
    if not kind.isalnum():
        kind = "element"
    label = _page_text(found.get("label"), 120)
    words = f'{kind} "{label}"' if label else kind
    if found.get("in_page"):
        # A link to "#" is a script's button: where it "goes" says nothing about what it does.
        words += " that stays on this page, so a script decides what it does"
    elif isinstance(href, str) and href:
        scheme = href.split(":", 1)[0].lower()
        words += f" to {_address(href)}" if scheme in ("http", "https") else " that runs a script"
    if found.get("script"):
        words += ", which runs its own script"
    if found.get("form") or found.get("type") == "submit":
        words += ", in a form"
    return words


async def _describe_tab(
    relay: Relay, find: Callable[[], Path | None], tool_args: dict[str, Any]
) -> str:
    tab = tool_args.get("tab")
    if tab is None:
        return "Opens a new tab."
    path = find()
    if path is None:
        return "The tab could not be looked up."
    for entry in await _tabs(path, relay):
        if str(tab) in {str(entry[key]) for key in ("tab", "id") if entry.get(key)}:
            return f"The tab shows {_site(entry.get('url'))}."
    return "The tab is not one Browse knows."


async def _describe_step(
    relay: Relay, find: Callable[[], Path | None], tool_args: dict[str, Any]
) -> str:
    site = await _describe_tab(relay, find, tool_args)
    ref, tab, path = tool_args.get("ref"), tool_args.get("tab"), find()
    if (
        not isinstance(ref, str)
        or tab is None
        or path is None
        or not site.startswith("The tab shows")
    ):
        return site
    element = await _element(path, relay, tab, ref)
    if element is None:
        return f"{site} The element could not be looked up."
    return f"{site} It acts on: {element} (label and link read from the page)."


async def _describe_tabs_action(
    relay: Relay, find: Callable[[], Path | None], tool_args: dict[str, Any]
) -> str:
    action = tool_args.get("action")
    if action == "close" and tool_args.get("tab") is not None:
        return f"Closes a tab. {await _describe_tab(relay, find, tool_args)}"
    if action == "close":
        return "Closes tabs Bud opened."
    if action == "new":
        return "Opens a new tab."
    return "Changes Bud's browser tabs."


def describers(
    relay: Relay,
    find: Callable[[], Path | None] = executable,
    view: "BrowserView | None" = None,
) -> dict[str, Callable]:
    """Facts for the reviewer that the model cannot fake: which site a tab really shows."""

    async def step(tool_args: dict[str, Any]) -> str:
        return await _describe_step(relay, find, tool_args)

    async def tabs(tool_args: dict[str, Any]) -> str:
        return await _describe_tabs_action(relay, find, tool_args)

    def caution(tool_args: dict[str, Any]) -> str:
        return CAUTION

    def guarded(call):
        async def read(tool_args):
            if view is None:
                return await call(tool_args)
            if view.private:
                return "Browser details are paused for private input."
            async with view.lock:
                if view.private:
                    return "Browser details are paused for private input."
                return await call(tool_args)

        return read

    return {**dict.fromkeys(STEPS | {UPLOAD}, guarded(step)), TABS: guarded(tabs), ENABLE: caution}


def _tab_ref(value: object) -> bool:
    return (isinstance(value, int) and not isinstance(value, bool)) or (
        isinstance(value, str) and bool(value.strip())
    )


def _closes_only_tabs(tool_args: dict[str, Any]) -> bool:
    """A close that names its tabs and nothing else. Bud's relay holds only Bud's tabs, and
    Browse gives a tab the person lent back to them instead of closing it."""
    if tool_args.get("action") != "close":
        return False
    if not set(tool_args) <= {"action", "tab", "tabs", "group", "idleMinutes"}:
        return False
    tab, tabs, group = tool_args.get("tab"), tool_args.get("tabs"), tool_args.get("group")
    idle = tool_args.get("idleMinutes")
    return (
        (tab is not None or tabs is not None or group is not None)
        and (tab is None or _tab_ref(tab))
        and (tabs is None or (isinstance(tabs, list) and bool(tabs) and all(map(_tab_ref, tabs))))
        and (group is None or _tab_ref(group))
        and (idle is None or (isinstance(idle, int | float) and not isinstance(idle, bool)))
    )


def harmless(consent: Consent) -> dict[str, Callable[[dict[str, Any]], bool]]:
    """Calls that need no approval, judged in code: listing tabs, closing Bud's own tabs, and
    turning the browser on while it is already on."""
    return {
        TABS: lambda tool_args: tool_args == {"action": "list"} or _closes_only_tabs(tool_args),
        ENABLE: lambda tool_args: tool_args == {} and consent.on(),
    }


async def connected_now(path: Path, relay: Relay) -> bool:
    """Whether the extension is connected, asked without blocking Bud and given up after a
    few seconds."""
    try:
        process = await asyncio.create_subprocess_exec(
            str(path),
            "status",
            "--json",
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.DEVNULL,
            env=relay.env(),
        )
        try:
            out, _ = await asyncio.wait_for(process.communicate(), timeout=5)
        except TimeoutError:
            process.kill()
            await process.wait()
            return False
        return bool(json.loads(out).get("extension", {}).get("connected"))
    except (OSError, ValueError, AttributeError):
        return False


def connected(path: Path, relay: Relay) -> bool:
    try:
        status = json.loads(relay.run(path, "status", "--json", timeout=10))
        return bool(status.get("extension", {}).get("connected"))
    except (OSError, ValueError, AttributeError, subprocess.SubprocessError):
        return False


def _first_line(process: subprocess.Popen, timeout: float) -> str:
    """The process's first output line, or "" if it prints nothing in time."""
    lines: list[str] = []
    reader = threading.Thread(
        target=lambda: lines.append(process.stdout.readline() if process.stdout else ""),
        daemon=True,
    )
    reader.start()
    reader.join(timeout)
    return lines[0] if lines else ""


class Pairing:
    """The one `browse pair` process that waits for the extension, if any."""

    def __init__(self, relay: Relay) -> None:
        self.relay = relay
        self._process: subprocess.Popen | None = None
        self._lock = threading.Lock()

    def code(self, path: Path) -> str:
        """Starts pairing and returns its one-time code. Raises Bud's ConnectionError, which
        the setup card shows as a failed sign-in."""
        with self._lock:
            self._stop()
            self.relay.home.mkdir(parents=True, exist_ok=True, mode=0o700)
            try:
                self._process = subprocess.Popen(
                    [str(path), "pair", "--wait-seconds", "600"],
                    stdout=subprocess.PIPE,
                    stderr=subprocess.DEVNULL,
                    text=True,
                    env=self.relay.env(),
                )
            except OSError as exc:
                raise ConnectionError("Browse could not start. Try again.") from exc
            first = _first_line(self._process, timeout=15)
            code = first.removeprefix("Pairing code:").strip()
            if not first.startswith("Pairing code:") or not code:
                self._stop()
                raise ConnectionError("Browse did not start pairing. Try again.")
            return code

    def stop(self) -> None:
        with self._lock:
            self._stop()

    def waiting(self) -> bool:
        """True while a pairing code is live and `browse pair` waits for the extension."""
        with self._lock:
            return self._process is not None and self._process.poll() is None

    def _stop(self) -> None:
        if self._process is None:
            return
        self._process.kill()
        self._process.wait()
        if self._process.stdout is not None:
            with contextlib.suppress(OSError):
                self._process.stdout.close()
        self._process = None


def setup_entry(pairing: Pairing, find: Callable[[], Path | None] = executable) -> SetupEntry:
    """The "Connect your browser" card: the caution, the extension, then a pairing code."""

    def initiate() -> SetupInitiation:
        path = find()
        if path is None:
            return SetupInitiation(
                kind="steps",
                steps=[
                    CAUTION,
                    f"Install browse in a terminal: {INSTALL}",
                    f"Add the browse extension to Chrome: {EXTENSION_URL}",
                    "Then ask Bud to connect your browser again.",
                ],
            )
        code = pairing.code(path)
        return SetupInitiation(
            kind="steps",
            steps=[
                CAUTION,
                f"Add the browse extension to Chrome: {EXTENSION_URL}",
                "In the extension, open Options and choose Pair with a code. Enter "
                f"{code} as the code and localhost:{pairing.relay.port} as the relay address, "
                "then click Connect. The code works once, for ten minutes.",
            ],
        )

    def status() -> SetupStatus:
        path = find()
        if path is not None and connected(path, pairing.relay):
            return SetupStatus(state="connected")
        if pairing.waiting():
            return SetupStatus(state="waiting")
        # No live code: a failed card lets the next "connect my browser" start over.
        reason = (
            "Browse is not installed yet."
            if path is None
            else "The pairing code expired or was cancelled."
        )
        return SetupStatus(
            state="failed", reason=f"{reason} Ask Bud to connect your browser again."
        )

    return SetupEntry(label="Browser", kind="steps", initiate=initiate, status=status)
