"""Offline entry point for the real HTTP server used by test_server."""

import argparse
import asyncio
import json
import os
import re
import socket
import threading
from contextlib import ExitStack, contextmanager
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

import uvicorn
from pydantic_ai.exceptions import ModelAuthenticationError, ModelHTTPError, ModelNotFoundError
from pydantic_ai.messages import (
    BinaryContent,
    ModelMessage,
    ModelResponse,
    TextPart,
    ToolCallPart,
    ToolReturnPart,
    UserPromptPart,
)
from pydantic_ai.models.function import AgentInfo, DeltaToolCall, FunctionModel

from bud.composio.binding import AccountBinding
from bud.composio.connection import Connections
from bud.config import Settings, get_settings
from bud.core import runner, server
from bud.core.projection import RoutineView
from bud.gateway.ledger import Ledger
from bud.gateway.registry import ModelSpec, Registry
from bud.gateway.router import Gateway
from tests.offline import offline_requests

DRAFT = "Draft for approval.\n"
REVISED = "Revised and approved.\n"
FILENAME = "report.md"


def scripted_response(messages: list[ModelMessage], info: AgentInfo) -> ModelResponse:
    parts = [part for message in messages for part in message.parts]
    if any(
        isinstance(part, UserPromptPart)
        and (
            part.content == "Inspect the attached PNG."
            or (not isinstance(part.content, str) and "Inspect the attached PNG." in part.content)
        )
        for part in parts
    ):
        images = [
            item
            for part in parts
            if isinstance(part, UserPromptPart) and not isinstance(part.content, str)
            for item in part.content
            if isinstance(item, BinaryContent) and item.media_type == "image/png"
        ]
        return ModelResponse(parts=[TextPart(f"Visible PNG images: {len(images)}")])
    tools = {tool.name for tool in info.function_tools}
    outputs = {tool.name for tool in info.output_tools}
    if not tools and not outputs:
        return ModelResponse(parts=[TextPart('{"lessons": []}')])
    prompt_index, prompt = next(
        (
            (index, part.content)
            for index, part in reversed(list(enumerate(parts)))
            if isinstance(part, UserPromptPart)
            and isinstance(part.content, str)
            and not part.content.startswith("<system>")
        ),
        (-1, ""),
    )
    if prompt.startswith(("Test provider model not found.", "Test provider unauthorized.")):
        missing = prompt.startswith("Test provider model not found.")
        raise ModelHTTPError.for_category(
            ModelNotFoundError if missing else ModelAuthenticationError,
            status_code=404 if missing else 401,
            model_name="offline-test-model",
            body={"error": "OFFLINE_PROVIDER_BODY_MUST_NOT_RENDER"},
            provider_error_code="NOT_FOUND" if missing else "UNAUTHORIZED",
        )
    current = parts[prompt_index + 1 :]
    returns = [part for part in current if isinstance(part, ToolReturnPart)]

    def call(name: str, args: dict) -> ModelResponse:
        return ModelResponse(
            parts=[ToolCallPart(name, args, tool_call_id=f"script-{name}-{len(parts)}")]
        )

    # A reply cites every recalled excerpt it was shown, plus one tag it made up.
    cited = "".join(f" [{tag}]" for tag in re.findall(r"^- \[(S\d+)\]", prompt, re.M))
    if prompt.startswith("When is the Marigold review?"):
        return ModelResponse(parts=[TextPart(f"Tuesday.{cited} [S99]")])

    # Recall may append earlier context after the request itself.
    if prompt.startswith("Send hello on Slack") or "Send hello on Slack" in prompt:
        if any(part.tool_name == "SLACK_SEND_MESSAGE" for part in returns):
            return ModelResponse(parts=[TextPart(f"Sent to Slack.{cited}")])
        if "SLACK_SEND_MESSAGE" in tools:
            return call("SLACK_SEND_MESSAGE", {"text": "hello"})
        previous = next((part for part in returns if part.tool_name == "find_app_actions"), None)
        if previous is not None:
            raise AssertionError(f"Slack action not exposed after discovery: {previous!r}")
        return call("find_app_actions", {"app": "slack", "query": "send message"})

    if prompt.startswith("Schedule the Monday briefing"):
        if any(part.tool_name == "create_routine" for part in returns):
            return ModelResponse(parts=[TextPart("Monday briefing scheduled.")])
        return call(
            "create_routine",
            {
                "title": "Monday briefing",
                "skill": "attention-briefing",
                "prompt": "Prepare the owner's weekly briefing.",
                "cron": "0 9 * * 1",
                "timezone": "America/Chicago",
            },
        )

    if prompt.startswith("List my routines"):
        recalled_routines = next(
            (part for part in returns if part.tool_name == "list_routines"), None
        )
        if recalled_routines is not None:
            routines = recalled_routines.content
            assert isinstance(routines, list)
            titles = ", ".join(RoutineView.model_validate(routine).title for routine in routines)
            return ModelResponse(parts=[TextPart(titles or "No routines in this chat.")])
        return call("list_routines", {})

    if prompt.startswith("<routine ") and "Save note" in prompt:
        written = next(
            (part for part in reversed(returns) if part.tool_name == "workspace_create"), None
        )
        if written is not None:
            return ModelResponse(parts=[TextPart("Routine saved report.")])
        return call("workspace_create", {"path": FILENAME, "content": DRAFT})
    if prompt.startswith("<routine "):
        return ModelResponse(parts=[TextPart("Routine briefing ready.")])

    if "finish_job" in outputs:
        written = next(
            (part for part in reversed(returns) if part.tool_name == "workspace_create"), None
        )
        if written is not None or "workspace_create" not in tools:
            result = written.content if written is not None else {}
            success = isinstance(result, dict) and result.get("ok") is True
            return call(
                "finish_job",
                {
                    "summary": "Saved report.md." if success else "No file was saved.",
                    "missing": [] if success else ["The write was denied or replaced."],
                },
            )
        return call(
            "workspace_create",
            {"path": FILENAME, "content": REVISED if "revised" in prompt.lower() else DRAFT},
        )
    if returns:
        return ModelResponse(parts=[TextPart("Job 1 is ready for your review.")])
    if prompt.startswith("Save"):
        return call(
            "start_task",
            {
                "title": "Save report",
                "brief": {
                    "goal": prompt,
                    "inputs": [],
                    "expected_result": "A report.md workspace file.",
                    "expected_items": ["The requested report text"],
                    "deliver_file": True,
                },
            },
        )
    return ModelResponse(parts=[TextPart("Offline reply.")])


async def scripted_stream(messages: list[ModelMessage], info: AgentInfo):
    if os.environ.get("BUD_HOLD_MODEL") == "1":
        (get_settings().data_dir / "checkpoint").write_text("in_flight_model")
        await asyncio.Event().wait()
    response = scripted_response(messages, info)
    for index, part in enumerate(response.parts):
        if isinstance(part, ToolCallPart):
            yield {
                index: DeltaToolCall(
                    name=part.tool_name,
                    json_args=part.args_as_json_str(),
                    tool_call_id=part.tool_call_id,
                )
            }
        elif isinstance(part, TextPart):
            yield part.content


def offline_gateway(
    settings: Settings | None = None,
    *,
    providers: set[str] | None = None,
    model_id: str | None = None,
) -> Gateway:
    settings = settings or get_settings()
    spec = ModelSpec(
        provider="offline",
        name="script",
        tier="fast",
        billing="local",
        base_url="http://127.0.0.1:1",
        protocol="chat",
        supports_tools=True,
    )
    model = FunctionModel(scripted_response, stream_function=scripted_stream, model_name=spec.id)
    return Gateway(
        Registry(models=[spec]),
        Ledger(settings.data_dir / "bud.db"),
        lambda _: model,
        fallback=False,
    )


def checkpoint_dispatch(stack: ExitStack, data_dir: Path, checkpoint: str) -> None:
    """Block at a real workspace boundary until the test kills this process."""
    from bud import workspace

    def reached() -> None:
        (data_dir / "checkpoint").write_text(checkpoint)
        threading.Event().wait()

    if checkpoint == "before_dispatch":
        directory = workspace._directory

        @contextmanager
        def before_directory(path):
            if path == data_dir:
                reached()
            with directory(path) as fd:
                yield fd

        stack.enter_context(patch.object(workspace, "_directory", before_directory))
    elif checkpoint == "after_claim":
        fsync = os.fsync
        ledger = data_dir / "workspace-dispatches.jsonl"

        def after_fsync(fd):
            fsync(fd)
            if ledger.exists():
                actual, expected = os.fstat(fd), ledger.stat()
                if (actual.st_dev, actual.st_ino) == (expected.st_dev, expected.st_ino):
                    reached()

        stack.enter_context(patch.object(workspace.os, "fsync", after_fsync))
    elif checkpoint == "after_write":
        saved = workspace._saved

        def after_saved(*args):
            reached()
            return saved(*args)

        stack.enter_context(patch.object(workspace, "_saved", after_saved))
    else:
        raise ValueError(checkpoint)


def fake_accounts(settings: Settings):
    binding = AccountBinding("owner", 1, (("slack", "fake-slack-account"),))
    connections = Mock(spec=Connections)
    connections.settings = settings
    connections.folder = settings.data_dir / "composio"
    connections.capture_binding.return_value = binding
    connections.binding = binding
    connections.accounts.return_value = binding.accounts
    connections.store = Mock()
    connections.store.session_scope.return_value = "offline-scope"
    connections.restart_required.return_value = False
    calls = settings.data_dir / "app-calls.jsonl"

    def record(method, **values):
        with calls.open("a") as log:
            log.write(json.dumps({"method": method, **values}) + "\n")

    def search(**values):
        record("search", **values)
        return SimpleNamespace(
            items=[
                SimpleNamespace(
                    slug="SLACK_SEND_MESSAGE",
                    description="Send a message.",
                    version="20261118_00",
                    tags=["openWorldHint"],
                    input_parameters={"type": "object", "properties": {"text": {"type": "string"}}},
                )
            ]
        )

    def execute(name, **values):
        record("execute", name=name, **values)
        if os.environ.get("BUD_HOLD_EXTERNAL_EXEC") == "1":
            (settings.data_dir / "checkpoint").write_text("in_flight_external")
            threading.Event().wait()
        return SimpleNamespace(model_dump=lambda **_: {"successful": True, "data": {"id": "one"}})

    def rank(session, queries):
        record("rank", session=session, queries=queries)
        return SimpleNamespace(
            results=[
                SimpleNamespace(primary_tool_slugs=["SLACK_SEND_MESSAGE"], related_tool_slugs=[])
            ]
        )

    client = connections.client.return_value
    if os.environ.get("BUD_TEST_PREVIEW") == "1":
        from pydantic import SecretStr

        settings.composio_api_key = SecretStr("preview-only")
        statuses = {"gmail": "ACTIVE", "googlecalendar": "NOT_CONNECTED", "figma": "ACTIVE"}
        catalog = [
            ("gmail", "Gmail", "Email and drafts"),
            ("googlecalendar", "Google Calendar", "Events and scheduling"),
            ("figma", "Figma", "Design files and components"),
            ("slack", "Slack", "Messages and channels"),
            ("notion", "Notion", "Pages and databases"),
        ]

        def catalog_list(**kwargs):
            query = (kwargs.get("search") or "").casefold()
            return SimpleNamespace(
                items=[
                    SimpleNamespace(
                        slug=slug, name=name, meta=SimpleNamespace(description=description)
                    )
                    for slug, name, description in catalog
                    if query in (name + " " + description).casefold()
                ]
            )

        def disconnect(name):
            statuses[name] = "NOT_CONNECTED"
            return True

        connections.inventory.side_effect = lambda: (dict(statuses), [])
        connections.stored.return_value = binding
        connections.connect.side_effect = ConnectionError(
            "Preview account. No real sign-in was attempted."
        )
        connections.disconnect.side_effect = disconnect
        client.client.toolkits.list.side_effect = catalog_list
    client.create.return_value = SimpleNamespace(session_id="offline-search")
    client.client.tool_router.session.search.side_effect = rank
    api = client.client.tools
    api.list.side_effect = search
    api.execute.side_effect = execute
    return connections


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--fd", type=int, required=True)
    parser.add_argument("--checkpoint", choices=("before_dispatch", "after_claim", "after_write"))
    args = parser.parse_args()
    with ExitStack() as stack:
        stack.enter_context(offline_requests())
        # The child also refuses dotenv input when run outside pytest.
        Settings.model_config["env_file"] = None
        get_settings.cache_clear()
        stack.enter_context(patch.object(server, "build_gateway", offline_gateway))
        replay_version = get_settings().data_dir / "test-replay-version"
        if replay_version.is_file():
            stack.enter_context(
                patch.object(runner, "replay_version", return_value=replay_version.read_text())
            )
        accounts = os.environ.get("BUD_TEST_ACCOUNTS") == "1"
        if accounts:
            stack.enter_context(patch.object(server, "Connections", fake_accounts))
        app = server.create_app(simulate=not accounts)
        if args.checkpoint:
            checkpoint_dispatch(stack, get_settings().data_dir, args.checkpoint)
        with socket.socket(fileno=args.fd) as listener:
            uvicorn.Server(uvicorn.Config(app, log_level="warning", access_log=False)).run(
                sockets=[listener]
            )


if __name__ == "__main__":
    main()
