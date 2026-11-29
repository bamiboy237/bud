import asyncio
from base64 import b64decode
from datetime import UTC, datetime, timedelta

import httpx
import pytest
from dbos._context import DBOSContext, _dbos_context_var, get_local_dbos_context
from pydantic import SecretStr
from pydantic_ai import RunContext
from pydantic_ai.messages import (
    ModelMessagesTypeAdapter,
    ModelResponse,
    ToolCallPart,
    ToolReturnPart,
)
from pydantic_ai.models.test import TestModel
from pydantic_ai.usage import RunUsage

from bud.config import get_settings
from bud.core import server
from bud.core.background import Background
from bud.core.projection import pause_reason, quiet_note, reply_text
from bud.harness.agent import load_system_prompt
from tests import runner_support
from tests.runner_support import create_note, reply, running_bud
from tests.server_process import offline_gateway

NOW = datetime(2026, 11, 28, 15, 4, tzinfo=UTC)
TOKEN = "offline-qol-owner-" + "x" * 32


@pytest.fixture
def workflow_context():
    context = DBOSContext()
    context.workflow_id = "parent-tool-workflow"
    context.curr_step_function_id = 1
    return context


@pytest.fixture
async def api(monkeypatch):
    settings = get_settings()
    settings.data_dir.mkdir(parents=True)
    gateway = offline_gateway(settings)
    monkeypatch.setattr(server, "build_gateway", lambda *args, **kwargs: gateway)
    runners = []
    backgrounds = []
    runner_cls = server.Runner
    background_factory = server.build_background

    def non_durable_runner(*args, **kwargs):
        kwargs["durable"] = False
        runner = runner_cls(*args, **kwargs)
        runners.append(runner)
        return runner

    def capture_background(*args, **kwargs):
        background = background_factory(*args, **kwargs)
        backgrounds.append(background)
        return background

    monkeypatch.setattr(server, "Runner", non_durable_runner)
    monkeypatch.setattr(server, "build_background", capture_background)
    app = server._create_app(settings, SecretStr(TOKEN), None, simulate=True, model_id=None)
    [runner] = runners
    [background] = backgrounds
    runner._loop = asyncio.get_running_loop()
    runner.hub.bind_loop()
    try:
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=app),
            base_url="http://test",
            headers={"Authorization": f"Bearer {TOKEN}"},
        ) as client:
            yield client, runner, background
    finally:
        await background.close()
        await runner.stop()
        gateway.close()


def test_system_prompt_matches_reply_depth_to_the_surface():
    prompt = load_system_prompt()
    desktop = next(line for line in prompt.splitlines() if line.startswith("- desktop:"))
    assert "1 to 3 sentences" in desktop and "walkthroughs" in desktop
    assert "full answer" in desktop and "60 words" not in desktop
    assert "- pet: the tiny floating bubble. Keep the whole reply under 60 words." in prompt
    assert "- imessage: a text thread. Plain text only, with no Markdown." in prompt
    assert "capability question" in prompt and "call the tools directly" in prompt
    assert "could not verify" in prompt and "Link or cite" in prompt
    assert "schedule_follow_up" in prompt and "[[QUIET]]" in prompt
    for syntax in (
        "Markdown tables",
        "$$...$$",
        "![caption](path.png)",
        "`bud-html`",
        "`svg`",
        "`mermaid`",
        "no external network URLs",
        "--background",
        "--card",
        "--border",
        "--foreground",
        "--muted-foreground",
        "--accent",
    ):
        assert syntax in prompt
    assert "\N{EM DASH}" not in prompt


async def test_background_timer_clears_the_parent_dbos_step(tmp_path, workflow_context):
    background = Background(tmp_path / "background.db", tmp_path, None, now=lambda: NOW)
    seen = []

    def wake(item):
        seen.append(get_local_dbos_context())
        return True

    background.wake_agent = wake
    token = _dbos_context_var.set(workflow_context)
    try:
        item = background.follow_up("owner", "Check the invoice", "invoice:7", NOW)
        await background._tasks[item.id]
        assert seen == [None]
        assert get_local_dbos_context() is workflow_context
    finally:
        _dbos_context_var.reset(token)
        await background.close()


@pytest.mark.parametrize("durable", [False, True])
async def test_runner_launch_and_done_callback_clear_dbos_context(
    tmp_path, monkeypatch, workflow_context, durable
):
    seen = []

    async def execute(*args):
        seen.append(get_local_dbos_context())

    def finished(*args):
        seen.append(get_local_dbos_context())

    async with running_bud(tmp_path, lambda *_: reply()) as bud:
        monkeypatch.setattr(bud.runner, "durable", durable)
        monkeypatch.setattr(bud.runner, "_wait_durable" if durable else "_execute", execute)
        monkeypatch.setattr(bud.runner, "_finished", finished)
        token = _dbos_context_var.set(workflow_context)
        try:
            bud.runner._launch({"session_id": "owner", "run_id": "next-run"})
            await bud.runner.tasks["owner"]
            assert seen == [None, None]
        finally:
            _dbos_context_var.reset(token)


async def test_stop_cleanup_drain_clears_dbos_context(tmp_path, monkeypatch, workflow_context):
    seen = []
    async with running_bud(tmp_path, lambda *_: reply()) as bud:
        runner = bud.runner
        runner._loop = asyncio.get_running_loop()
        monkeypatch.setattr(runner, "_drain", lambda _: seen.append(get_local_dbos_context()))
        run = runner._inputs("owner", "Hello")
        bud.log.append("owner", "run.queued", run)
        assert bud.log.request_stop("owner") is not None
        token = _dbos_context_var.set(workflow_context)
        try:
            await runner._execute(run)
            await asyncio.sleep(0)
            assert seen == [None]
        finally:
            _dbos_context_var.reset(token)


async def test_routine_approval_reaches_the_idle_owner_stream_once(tmp_path):
    async with running_bud(tmp_path, lambda *_: create_note(), jobs=True) as bud:
        runner = bud.runner
        bud.log.append("owner", "session.created")
        routine = runner.create_routine(
            feed_id="owner",
            title="Daily draft",
            skill="attention-briefing",
            prompt="Create a draft.",
            cron="0 * * * *",
        )
        assert not runner.snapshot("owner").run_active

        async def wait_for_card():
            async with asyncio.timeout(2):
                async for event in runner.hub.subscribe("owner", bud.log.last_seq("owner")):
                    if event is not None and event.type == "task.approval":
                        return event
            raise AssertionError("Routine approval did not reach the owner stream")

        card = asyncio.create_task(wait_for_card())
        await asyncio.sleep(0)
        occurrence = runner.run_routine_now(routine.routine_id)
        try:
            event = await card
            [approval] = runner.snapshot("owner").pending_approvals
            assert event.data["approval_id"] == approval.approval_id
            assert event.data["routine_id"] == routine.routine_id
            assert event.data["occurrence_id"] == occurrence.occurrence_id
            assert event.data["reference"] == "R1-A"
            await bud.settle()
            runner.tick_routines()
            assert [e for e in bud.log.read("owner") if e.type == "task.approval"] == [event]
        finally:
            card.cancel()


async def test_armed_follow_up_runs_after_stop_and_ends_quietly(tmp_path):
    now = [NOW]
    async with running_bud(
        tmp_path, lambda *_: reply("Checked the invoice.\n [[QUIET]]\nUnchanged.")
    ) as bud:
        runner = bud.runner
        log = bud.log
        log.append("owner", "session.created")
        background = Background(tmp_path / "background.db", bud.root, None, now=lambda: now[0])
        background.bind(runner.hub, runner.wake_follow_up)
        try:
            item = background.follow_up(
                "owner", "Check invoice", "invoice:7", NOW + timedelta(seconds=1)
            )
            await runner.stop_session("owner", include_children=False)
            assert pause_reason(log.read("owner")) == "stopped"
            now[0] += timedelta(seconds=1)
            await background._tasks[item.id]
            await bud.settle()
            events = log.read("owner")
            [queued] = [e for e in events if e.type == "run.queued"]
            assert queued.data["follow_up_id"] == item.id
            [completed] = [e for e in events if e.type == "run.completed"]
            assert completed.data["silent_completion"] is True
            assert completed.data["quiet_note"] == "Unchanged."
            assert reply_text(completed.data["messages"]) == ""
            assert pause_reason(events) is None
            assert runner.snapshot("owner").transcript == []
        finally:
            await background.close()


@pytest.mark.parametrize("block", ["owner", "uncertain", "failed", "pending", "approval"])
async def test_follow_up_preserves_other_pauses_and_waits_for_owner_work(tmp_path, block):
    async with running_bud(tmp_path, lambda *_: reply()) as bud:
        runner = bud.runner
        log = bud.log
        log.append("owner", "session.created")
        background = Background(tmp_path / "background.db", bud.root, None, now=lambda: NOW)
        try:
            item = background.follow_up("owner", "Check invoice", "invoice:7", NOW)
            await runner.stop_session("owner", include_children=False)
            if block == "owner":
                assert log.set_queue_paused("owner", True)
            elif block == "pending":
                log.accept_message("owner", "Pending message", "pending")
                log.request_stop("owner")
            elif block == "approval":
                request = {"approval_id": "open", "run_id": "old", "tool": "workspace_create"}
                log.append("owner", "approval.requested", request | {"args": {}})
                log.append("owner", "approval.parked", request)
            else:
                log.append("owner", "queue.paused", {"reason": block})
            assert not runner.wake_follow_up(item)
            assert not any(e.type == "run.queued" for e in log.read("owner"))
        finally:
            await background.close()


async def test_edit_and_resend_hides_failed_turn_in_snapshot_and_model_history(api):
    client, runner, _ = api
    session = (await client.post("/sessions")).json()["session_id"]
    log = runner.hub.log
    log.accept_message(session, "hey bud", "failed-message")
    failed = runner._inputs(session, "hey bud")
    failed["message_id"] = "failed-message"
    assert log.dispatch_message(session, "failed-message", failed)
    log.finish_run(
        session,
        failed["run_id"],
        "run.failed",
        {"run_id": failed["run_id"], "reason": "Offline model error."},
        [],
    )
    before = (await client.get(f"/sessions/{session}/conversation")).json()
    [turn] = before["transcript"]
    assert turn["message_id"] == "failed-message"
    messages = f"/sessions/{session}/messages"
    body = {
        "text": "hey bud",
        "message_id": "replacement",
        "supersedes_message_id": "failed-message",
    }
    assert (await client.post(messages, json=body)).json() == {"duplicate": False}
    assert (await client.post(messages, json=body)).json() == {"duplicate": True}
    assert (
        await client.post(messages, json=body | {"supersedes_message_id": "other"})
    ).status_code == 422
    state = (await client.get(f"/sessions/{session}/conversation")).json()
    [turn] = [turn for turn in state["transcript"] if turn["role"] == "user"]
    assert (turn["text"], turn["message_id"]) == ("hey bud", "replacement")
    assert failed["run_id"] not in {run["run_id"] for run in state["recent_runs"]}
    events = log.read(session)
    for event_type in ("message.queued", "user.message"):
        [replacement] = [
            e for e in events if e.type == event_type and e.data["message_id"] == "replacement"
        ]
        assert replacement.data["supersedes_message_id"] == "failed-message"
    run = [event.data for event in events if event.type == "run.queued"][-1]
    assert runner._history(run) == (None, [])


async def test_resend_preserves_the_old_turn_when_it_received_a_reply(tmp_path):
    async with running_bud(tmp_path, lambda *_: reply("Hi.")) as bud:
        bud.runner.start("owner", "hey bud", "original")
        await bud.settle()
        bud.runner.start("owner", "hello", "replacement", supersedes_message_id="original")
        await bud.settle()
        assert [t.text for t in bud.runner.snapshot("owner").transcript] == [
            "hey bud",
            "Hi.",
            "hello",
            "Hi.",
        ]


async def test_resend_hides_an_approval_checkpoint_when_its_continuation_failed(tmp_path):
    responses = iter([create_note("First draft"), RuntimeError("Model failed"), reply("Hello.")])

    def respond(*args):
        result = next(responses)
        if isinstance(result, Exception):
            raise result
        return result

    async with running_bud(tmp_path, respond) as bud:
        runner = bud.runner
        runner.start("owner", "Old request", "original")
        await bud.settle()
        [approval] = runner.snapshot("owner").pending_approvals
        assert runner.decide("owner", approval.approval_id, False)
        await bud.settle()
        assert runner.snapshot("owner").recent_runs[-1].status == "failed"
        runner.start("owner", "New request", "replacement", supersedes_message_id="original")
        await bud.settle()
        run = [event.data for event in bud.log.read("owner") if event.type == "run.queued"][-1]
        assert runner._history(run) == (None, [])
        assert [turn.text for turn in runner.snapshot("owner").transcript] == [
            "New request",
            "Hello.",
        ]


async def test_background_snapshots_and_cancel_are_scoped_to_the_owner(api):
    client, _, background = api
    assert (await client.get("/session")).status_code == 404
    owner = (await client.post("/sessions/primary")).json()["session_id"]
    other = (await client.post("/sessions")).json()["session_id"]
    due = (background.now() + timedelta(minutes=5)).replace(second=6, microsecond=0)
    item = background.remind(owner, "Check the calendar", due)
    expected = {"id": item.id, "kind": "reminder", "title": item.title, "status": "waiting"}
    expected["due"] = due.astimezone(UTC).isoformat(timespec="seconds")
    for route in ("/session", f"/sessions/{owner}", f"/sessions/{owner}/conversation"):
        assert (await client.get(route)).json()["background_items"] == [expected]
    suffix = f"/background/{item.id}/cancel"
    assert (await client.post(f"/sessions/{other}{suffix}")).status_code == 404
    cancelled = await client.post(f"/sessions/{owner}{suffix}")
    assert cancelled.status_code == 200 and cancelled.json() == {"ok": True, "id": item.id}
    assert (await client.post(f"/sessions/{owner}{suffix}")).status_code == 404
    assert (await client.get("/session")).json()["background_items"] == []


async def test_background_cancel_stops_a_running_command(api, monkeypatch):
    client, _, background = api
    owner = (await client.post("/sessions/primary")).json()["session_id"]
    running = asyncio.Event()
    stopped = asyncio.Event()

    async def run_shell(*args):
        running.set()
        try:
            await asyncio.Future()
        finally:
            stopped.set()

    monkeypatch.setattr(background, "run_shell", run_shell)
    item = background.start(owner, "Build report", "make report", 60, "Build the report")
    await asyncio.wait_for(running.wait(), 2)
    [active] = (await client.get("/session")).json()["background_items"]
    assert active == {"id": item.id, "kind": "command", "title": item.title, "status": "running"}
    response = await client.post(f"/sessions/{owner}/background/{item.id}/cancel")
    assert response.json() == {"ok": True, "id": item.id}
    await asyncio.wait_for(stopped.wait(), 2)
    assert (await client.get("/session")).json()["background_items"] == []


async def test_workspace_file_serves_media_and_uses_the_source_path_guard(api):
    client, _, background = api
    root = background.workspace
    png = b64decode(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+j"
        "GKsAAAAASUVORK5CYII="
    )
    html = b"<!doctype html><title>Widget</title><script>document.title = 'Ready'</script>"
    (root / "chart.png").write_bytes(png)
    (root / "widget.html").write_bytes(html)
    for name, media, content in (
        ("chart.png", "image/png", png),
        ("widget.html", "text/html; charset=utf-8", html),
    ):
        response = await client.get("/workspace/file", params={"path": name})
        assert response.status_code == 200 and response.content == content
        assert response.headers["content-type"] == media
        assert response.headers["x-content-type-options"] == "nosniff"
        if name == "widget.html":
            assert "sandbox allow-scripts" in response.headers["content-security-policy"]
            assert "default-src 'none'" in response.headers["content-security-policy"]
    (root / ".hidden.png").touch()
    (root / "credentials.txt").touch()
    (root.parent / "outside.png").write_bytes(png)
    (root / "link.png").symlink_to(root.parent / "outside.png")
    with (root / "large.png").open("wb") as file:
        file.truncate(server.ATTACHMENT_BYTES + 1)
    for path in (
        "../outside.png",
        str(root / "chart.png"),
        ".hidden.png",
        "credentials.txt",
        "link.png",
        "large.png",
        "missing.png",
    ):
        for route in ("/workspace/file", "/workspace/source"):
            assert (await client.get(route, params={"path": path})).status_code == 404


@pytest.mark.parametrize("nested", [True, False])
async def test_full_preview_flag_survives_approval_snapshot_reload(api, nested):
    client, runner, _ = api
    session = (await client.post("/sessions")).json()["session_id"]
    flag = {"require_full_preview": True}
    request = {
        "approval_id": "preview",
        "run_id": "review-run",
        "tool": "test",
        "args": {},
        "review": {"reason": "Review", **(flag if nested else {})},
        **({} if nested else flag),
    }
    runner.hub.log.append(session, "approval.requested", request)
    runner.hub.log.append(session, "run.waiting", {"run_id": "review-run", "messages": []})
    [card] = (await client.get(f"/sessions/{session}")).json()["pending_approvals"]
    assert card["require_full_preview"] is True
    assert card["review"] == {"reason": "Review", "require_full_preview": True}


@pytest.mark.parametrize(
    ("tool_name", "args"),
    [
        ("remind_me", {"text": "Check this", "minutes_from_now": 1}),
        (
            "schedule_follow_up",
            {"prompt": "Check this", "source_ref": "item:1", "minutes_from_now": 1},
        ),
        ("run_in_background", {"title": "Check this", "command": "true"}),
    ],
)
async def test_routine_tools_cannot_start_private_background_items(tmp_path, tool_name, args):
    async def run_shell(*args):
        pytest.fail("Routine should not start a command")

    background = Background(tmp_path / "background.db", tmp_path, run_shell, now=lambda: NOW)
    ctx = RunContext(
        deps=None,
        model=TestModel(),
        usage=RunUsage(),
        metadata={
            "bud_session_id": "private-routine",
            "bud_occurrence_id": "occurrence",
            "bud_request": "Check this in the background",
        },
    )
    fn = next(tool.function for tool in background.tools() if tool.name == tool_name)
    try:
        assert "error" in await fn(ctx, **args)
        assert background.items("private-routine") == []
    finally:
        await background.close()


async def test_nested_code_mode_search_sources_and_direct_page_reads(tmp_path, monkeypatch):
    monkeypatch.setattr(
        runner_support, "READ_TOOLS", runner_support.READ_TOOLS | {"search_web", "read_webpage"}
    )

    async def search_web(query: str) -> dict:
        return {
            "results": [
                {"url": "https://read.example/", "title": "Read", "text": "Result of " + query},
                {"url": "https://found.example/", "title": "Found", "text": "Search snippet"},
            ]
        }

    async def read_webpage(url: str) -> dict:
        assert url == "https://read.example/"
        return {"url": url, "title": "Read", "text": "Full page"}

    def respond(messages, info):
        returned = {
            p.tool_call_id for m in messages for p in m.parts if isinstance(p, ToolReturnPart)
        }
        if "search" not in returned:
            return ModelResponse(
                parts=[
                    ToolCallPart(
                        "run_code",
                        {"code": 'print(await search_web(query="review"))'},
                        tool_call_id="search",
                    )
                ]
            )
        if "read" not in returned:
            return ModelResponse(
                parts=[
                    ToolCallPart(
                        "read_webpage", {"url": "https://read.example/"}, tool_call_id="read"
                    )
                ]
            )
        if "untrusted" not in returned:
            return ModelResponse(
                parts=[
                    ToolCallPart(
                        "read_webpage",
                        {"url": "https://found.example/?data=Search+snippet"},
                        tool_call_id="untrusted",
                    )
                ]
            )
        return reply("Reviewed the sources.")

    async with running_bud(
        tmp_path,
        respond,
        extra_tools=[search_web, read_webpage],
        extra_policy={"search_web": "allow", "read_webpage": "allow"},
    ) as bud:
        code_mode = bud.runner.harness.code_mode
        assert code_mode is not None and code_mode.tools is not None
        assert "search_web" in code_mode.tools
        assert "read_webpage" not in code_mode.tools
        bud.runner.start(
            "owner", "Read https://read.example/ and find related results.", "research"
        )
        await bud.settle()
        [approval] = bud.runner.snapshot("owner").pending_approvals
        assert approval.tool == "read_webpage"
        assert approval.review is not None
        assert bud.runner.decide("owner", approval.approval_id, False)
        await bud.settle()
        turn = bud.runner.snapshot("owner").transcript[-1]
        assert turn.text == "Reviewed the sources."
        assert turn.web_sources is not None
        assert {source.url: source.status for source in turn.web_sources} == {
            "https://found.example/": "found",
            "https://read.example/": "read",
        }


@pytest.mark.parametrize(
    "marker", ["[[QUIET]]\nSame figures.", "Checked.\n  [[QUIET]]  \nSame figures."]
)
async def test_quiet_marker_is_standalone_and_hidden_in_older_projection(tmp_path, marker):
    assert quiet_note(marker) == "Same figures."
    assert quiet_note("The literal [[QUIET]] appears inline.") is None
    async with running_bud(tmp_path, lambda *_: reply()) as bud:
        for trigger, key in [("follow_up", "follow_up_id"), ("routine", "occurrence_id")]:
            run = bud.runner._inputs(trigger, None, trigger=trigger)
            run[key] = "1"
            bud.log.append(trigger, "run.queued", run)
            bud.log.append(trigger, "text.delta", {"run_id": run["run_id"], "text": "Checked."})
            bud.log.append(
                trigger,
                "run.completed",
                {
                    "run_id": run["run_id"],
                    "messages": ModelMessagesTypeAdapter.dump_python([reply(marker)], mode="json"),
                },
            )
            assert bud.runner.snapshot(trigger).transcript == []
