"""Command-line entry point for bud."""

import argparse
import asyncio
import os
import webbrowser
from typing import TYPE_CHECKING, NoReturn

from bud import __version__
from bud.config import LOCAL_URL, get_settings
from bud.core import handoff_client
from bud.release import commands as release_commands

if TYPE_CHECKING:
    from bud.gateway.registry import Tier

SHUTDOWN_SECONDS = 3


async def ask(prompt: str, tier: "Tier", model_id: str | None) -> None:
    from pydantic_ai import Agent

    from bud.gateway import build_gateway

    gateway = build_gateway(model_id=model_id)
    try:
        agent = Agent(gateway.model(tier))
        print((await agent.run(prompt)).output)
    finally:
        gateway.close()


async def models(*, cached: bool = False) -> None:
    from bud.gateway.chatgpt import ChatGPTStore, refresh_models
    from bud.gateway.registry import load_registry

    settings = get_settings()
    store = ChatGPTStore(settings.data_dir)
    print(f"{'Model ID':<48} {'Billing':<14} Status")
    if store.connected:
        catalog = store.state().get("models", []) if cached else await refresh_models(store)
        for model in catalog:
            selected = model["slug"] == store.state().get("selected_model")
            print(
                f"{'openai-chatgpt:' + model['slug']:<48} {'subscription':<14} "
                f"{'default' if selected else 'available'}"
            )
    else:
        print("ChatGPT: not connected. Run `bud login chatgpt`.")
    keys = {
        "deepseek": settings.deepseek_api_key,
        "openai": settings.openai_api_key,
        "meta": settings.muse_api_key,
        "mistral": settings.mistral_api_key,
    }
    seen = set()
    for spec in load_registry(settings.models_file).models:
        if spec.id not in seen:
            ready = (
                spec.billing == "local"
                or settings.model_api_keys.get(spec.provider)
                or keys.get(spec.provider)
            )
            print(
                f"{spec.id:<48} {spec.billing:<14} {'configured' if ready else 'no key'} "
                f"tools={spec.supports_tools if spec.supports_tools is not None else 'native'}"
            )
            seen.add(spec.id)
    print(
        f"Fallback: {'enabled' if settings.model_fallback else 'disabled'}; "
        f"default: {settings.default_model or 'automatic'}. "
        "Pinned models never fall back; local routes stay on their configured endpoint."
    )


def costs() -> None:
    from bud.gateway import Ledger

    rows = Ledger(get_settings().data_dir / "bud.db").costs_by_day_and_model()
    if not rows:
        print("No requests recorded.")
        return
    print(
        f"{'Day':<11} {'Model':<38} {'Billing':<12} {'Reqs':>5} {'Failed':>6} "
        f"{'Input':>9} {'Output':>9} {'USD':>10} {'Unpriced':>8}"
    )
    for row in rows:
        usd = (
            f"{row.cost_usd:.6f}"
            if row.billing == "api"
            else "local"
            if row.billing == "local"
            else "plan"
        )
        print(
            f"{row.day:<11} {row.model:<38} {row.billing:<12} {row.requests:>5} {row.failed:>6} "
            f"{row.input_tokens:>9} {row.output_tokens:>9} {usd:>10} "
            f"{row.unknown_cost:>8}"
        )
    print(f"\nMetered API total: ${sum(row.cost_usd for row in rows):.6f}")
    print("Subscription tokens use the ChatGPT plan; its subscription fee is not allocated here.")


def world(action: str) -> None:
    from bud.world.store import World

    store = World(get_settings().data_dir / "world.db")
    if action == "reset":
        store.reset()
        print("World reset to its seed.")
        return
    state = store.snapshot()
    print(f"Now: {store.now}. {len(state['messages'])} messages, {len(state['events'])} events.")
    print("\nSent or drafted by bud:")
    for message in state["messages"]:
        if message["id"].startswith(("t-", "draft-")):
            print(f"  [{message['folder']}] to {message['recipients']}: {message['body'][:70]}")
    print("\nCalendar:")
    for event in state["events"]:
        print(f"  {event['start']} to {event['end'][11:16]}  {event['title']}")


def connect(toolkit: str, no_browser: bool) -> None:
    from bud.composio.binding import ConnectionError
    from bud.composio.connection import Connections

    try:
        url = Connections(get_settings()).connect(toolkit)
    except ConnectionError as exc:
        raise SystemExit(str(exc)) from None
    print(url)
    if not no_browser:
        webbrowser.open(url)
    print(
        "Sign in at this URL, then run `bud connections` to check the connection. "
        "Refresh connections in bud serve to load account tools."
    )


def connections() -> None:
    from bud.composio.binding import ConnectionError
    from bud.composio.connection import Connections

    try:
        statuses = Connections(get_settings()).statuses()
    except ConnectionError as exc:
        raise SystemExit(str(exc)) from None
    for toolkit in sorted(statuses):
        print(f"{toolkit}: {statuses[toolkit]}")
    print("Refresh connections in bud serve to load account tools.")


def grants(action: str, tool: str | None, url: str = LOCAL_URL) -> None:
    """List or revoke standing tool permissions, through the running server when it answers."""
    import httpx

    from bud.core.auth import OwnerAuthError, owner_token
    from bud.harness.grants import Grants

    settings = get_settings()
    path = settings.data_dir / "grants.json"
    if action == "revoke" and not tool:
        raise SystemExit("Name the tool to revoke, for example: bud grants revoke archive_email")
    headers: dict[str, str] = {}
    try:
        headers["Authorization"] = f"Bearer {owner_token(settings).get_secret_value()}"
    except OwnerAuthError:
        headers = {}
    url = f"{url}/grants" + (f"/{tool}" if action == "revoke" else "")
    data: dict[str, object]
    try:
        with httpx.Client(timeout=5) as client:
            response = client.request(
                "DELETE" if action == "revoke" else "GET", url, headers=headers
            )
            response.raise_for_status()
            data = response.json()
    except (httpx.HTTPError, OSError, ValueError):
        # The server is not running: read or edit the file directly. It applies at next start.
        store = Grants(path)
        data = (
            {"removed": store.remove(tool or "")}
            if action == "revoke"
            else {"tools": sorted(store.tools)}
        )
        print("bud is not running; a change here applies the next time it starts.")
    if action == "revoke":
        print(f"{tool}: {'revoked' if data.get('removed') else 'was not granted'}")
        return
    stored = data.get("tools")
    tools = [name for name in stored if isinstance(name, str)] if isinstance(stored, list) else []
    if not tools:
        print("No tool runs without asking.")
        return
    for name in tools:
        print(name)


def _main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(prog="bud", description="bud, a personal AI teammate.")
    parser.add_argument("--version", action="version", version=f"bud {__version__}")
    commands = parser.add_subparsers(dest="command")

    ask_parser = commands.add_parser("ask", help="send one prompt through the gateway")
    ask_parser.add_argument("prompt")
    ask_parser.add_argument("--tier", choices=["fast", "frontier"], default="fast")
    ask_parser.add_argument("--model", help="pin a model ID from `bud models`, without fallback")
    login_parser = commands.add_parser("login", help="sign in to a model provider")
    login_parser.add_argument("provider", choices=["chatgpt"])
    login_parser.add_argument("--no-browser", action="store_true", help="print a sign-in link")
    logout_parser = commands.add_parser("logout", help="remove local model-provider credentials")
    logout_parser.add_argument("provider", choices=["chatgpt"])
    models_parser = commands.add_parser(
        "models", help="list model IDs and refresh the ChatGPT account catalog"
    )
    models_parser.add_argument(
        "--cached",
        action="store_true",
        help="use the saved ChatGPT catalog without acquiring its credential lease",
    )
    commands.add_parser("costs", help="print spend by day and model")
    world_parser = commands.add_parser("world", help="inspect or reset the simulated world")
    world_parser.add_argument("action", choices=["show", "reset"])
    connect_parser = commands.add_parser("connect", help="connect an account through Composio")
    connect_parser.add_argument("toolkit", choices=["gmail", "calendar"])
    connect_parser.add_argument(
        "--no-browser", action="store_true", help="only print the sign-in URL"
    )
    commands.add_parser("connections", help="show connection status metadata, not mailbox data")
    grants_parser = commands.add_parser(
        "grants", help="list or revoke tools that run without asking again"
    )
    grants_parser.add_argument("action", nargs="?", choices=["list", "revoke"], default="list")
    grants_parser.add_argument("tool", nargs="?", help="tool name to revoke")
    grants_parser.add_argument("--url", default=LOCAL_URL)
    eval_parser = commands.add_parser("eval", help="run the task suite on the simulated world")
    eval_parser.add_argument("--trials", type=int, default=3)
    eval_parser.add_argument("--task", help="run one task by id")
    eval_parser.add_argument(
        "--mode",
        choices=["strict", "auto"],
        default="strict",
        help="approval mode; auto reviews every write with the approval reviewer",
    )
    eval_parser.add_argument(
        "--profile",
        help="operating profile name or JSON path (defaults to the active profile)",
    )
    eval_parser.add_argument(
        "--probe",
        action="store_true",
        help="test the approval reviewer directly on hand-written good and bad calls",
    )
    serve_parser = commands.add_parser(
        "serve", help="run bud and its configured iMessage connection on localhost"
    )
    serve_parser.add_argument(
        "--simulate",
        action="store_true",
        help="use the simulated inbox and calendar instead of real accounts",
    )
    serve_parser.add_argument("--model", help="pin a model ID from `bud models`, without fallback")
    serve_parser.add_argument(
        "--profile",
        help="operating profile name or JSON path (defaults to the active profile)",
    )
    serve_parser.add_argument("--host", help="bind host (defaults to BUD_HOST or 127.0.0.1)")
    serve_parser.add_argument("--port", type=int, help="bind port (defaults to BUD_PORT or 8420)")
    serve_parser.add_argument("--home", help="Bud home folder (defaults to checkout or ~/.bud)")
    chat_parser = commands.add_parser("chat", help="open or attach to a session")
    chat_parser.add_argument("session", nargs="?", help="session id to attach to")
    chat_parser.add_argument("--new", action="store_true", help="start a separate conversation")
    chat_parser.add_argument("--url", default=LOCAL_URL)
    handoff_client.arguments(commands)
    release_commands.add_parsers(commands)
    args = parser.parse_args(argv)
    if args.command == "ask":
        asyncio.run(ask(args.prompt, args.tier, args.model))
    elif args.command == "login":
        from bud.gateway.chatgpt import login

        asyncio.run(login(get_settings().data_dir, no_browser=args.no_browser))
    elif args.command == "logout":
        from bud.gateway.chatgpt import ChatGPTStore

        ChatGPTStore(get_settings().data_dir).logout()
        print("Local ChatGPT credentials removed.")
    elif args.command == "models":
        asyncio.run(models(cached=args.cached))
    elif args.command == "costs":
        costs()
    elif args.command == "world":
        world(args.action)
    elif args.command == "connect":
        connect("googlecalendar" if args.toolkit == "calendar" else args.toolkit, args.no_browser)
    elif args.command == "connections":
        connections()
    elif args.command == "grants":
        grants(args.action, args.tool, args.url)
    elif args.command == "eval":
        if args.probe:
            from bud.evals.probe import probe

            probe(args.trials)
        else:
            from bud.evals.runner import evaluate

            evaluate(args.trials, args.task, args.mode, profile_selector=args.profile)
    elif args.command == "serve":
        import uvicorn

        from bud.core.server import create_app
        from bud.harness.operating_profile import OperatingProfileStore, resolve_operating_profile
        from bud.tracing import tracing

        if args.home:
            os.environ["BUD_HOME"] = args.home
            get_settings.cache_clear()
        settings = get_settings()
        host = args.host or settings.host
        port = args.port if args.port is not None else settings.port
        profile = (
            resolve_operating_profile(
                args.profile,
                store=OperatingProfileStore(settings.data_dir / "operating-profile.json"),
            )
            if args.profile is not None
            else None
        )
        mode = "simulated tools" if args.simulate else "real accounts"
        print(f"Starting bud with {mode} at http://{host}:{port}.", flush=True)
        if settings.receive_move and settings.received_move_id is None:

            def restart_after_commit() -> None:
                receiver.should_exit = True

            receiver_app = create_app(simulate=args.simulate, activate_move=restart_after_commit)
            receiver = uvicorn.Server(
                uvicorn.Config(
                    receiver_app, host=host, port=port, timeout_graceful_shutdown=SHUTDOWN_SECONDS
                )
            )
            receiver.run()
            get_settings.cache_clear()
            settings = get_settings()
            if settings.received_move_id is None:
                return
        with tracing(settings):
            app = create_app(simulate=args.simulate, model_id=args.model, operating_profile=profile)
            # Event streams never end on their own; without a limit, one connected client (TUI,
            # Mac app) keeps a stopped server alive forever, holding bud.lock.
            # Clients resume by seq.
            uvicorn.run(app, host=host, port=port, timeout_graceful_shutdown=SHUTDOWN_SECONDS)
    elif args.command == "desktop":
        handoff_client.main(args)
    elif args.command == "chat":
        from bud.core.client import chat

        if args.new and args.session:
            parser.error("Use either a session ID or --new, not both.")
        asyncio.run(chat(args.url, args.session, new=args.new))
    elif release_commands.handle_command(args):
        return
    else:
        parser.print_help()


def _exit_on_known_error(exc: BaseException) -> NoReturn:
    import httpx
    from openai import OpenAIError
    from pydantic import ValidationError
    from pydantic_ai.exceptions import ModelAPIError, UserError
    from pydantic_settings.exceptions import SettingsError

    from bud.composio.binding import ConnectionError
    from bud.core.auth import OwnerAuthError
    from bud.gateway import NoModelAvailable
    from bud.gateway.chatgpt import ChatGPTError
    from bud.gateway.errors import error_summary
    from bud.gateway.registry import ModelConfigurationError
    from bud.photon_config import PhotonSetupError
    from bud.release import ReleaseError
    from bud.tracing import TracingSetupError

    if isinstance(exc, (ValidationError, SettingsError)):
        raise SystemExit(
            "Invalid settings. Check your environment and .env configuration."
        ) from None
    if isinstance(
        exc,
        (
            ChatGPTError,
            NoModelAvailable,
            OwnerAuthError,
            ConnectionError,
            PhotonSetupError,
            ModelConfigurationError,
            TracingSetupError,
            ReleaseError,
        ),
    ):
        raise SystemExit(str(exc)) from None
    if isinstance(exc, httpx.HTTPStatusError):
        if exc.response.status_code == 401:
            raise SystemExit(
                "Owner authentication failed (HTTP 401). "
                "Use the server's DATA_DIR or securely supply its matching OWNER_TOKEN."
            ) from None
        raise SystemExit(error_summary(exc)) from None
    if isinstance(
        exc, (ModelAPIError, UserError, OpenAIError, httpx.HTTPError, OSError, ExceptionGroup)
    ):
        raise SystemExit(error_summary(exc)) from None
    raise exc


def main(argv: list[str] | None = None) -> None:
    try:
        _main(argv)
    except Exception as exc:
        _exit_on_known_error(exc)
