"""bud's sandboxed shell: writes stay in the workspace, secrets stay out, and the network
goes through a proxy that asks the decision model about unfamiliar sites."""

import asyncio
import os
import uuid
from pathlib import Path
from types import SimpleNamespace
from typing import Any, cast

import pytest

from bud import shell
from bud.harness.review import ReviewResult, ToolReviewer, Verdict
from bud.shell import NetworkGrants, build_tools, run

macos = pytest.mark.skipif(not shell.available(), reason="needs the macOS sandbox")


@pytest.fixture
def workspace(tmp_path):
    root = tmp_path.resolve() / "workspace"
    root.mkdir()
    return root


async def never(host: str) -> bool:
    return False


async def serve_once(body: bytes) -> tuple[asyncio.Server, int]:
    async def answer(reader, writer):
        await reader.readuntil(b"\r\n\r\n")
        writer.write(b"HTTP/1.1 200 OK\r\nContent-Length: %d\r\n\r\n" % len(body) + body)
        await writer.drain()
        writer.close()

    server = await asyncio.start_server(answer, "127.0.0.1", 0)
    return server, server.sockets[0].getsockname()[1]


class FakeReviewer:
    def __init__(self, verdict: Verdict) -> None:
        self.verdict = verdict
        self.requests = []

    async def review(self, request):
        self.requests.append(request)
        return ReviewResult(verdict=self.verdict, reason="")


@macos
async def test_a_command_writes_only_inside_the_workspace_and_sees_no_secrets(
    workspace, monkeypatch
):
    monkeypatch.setenv("OPENAI_API_KEY", "sk-should-not-leak")
    outside = Path("/private/tmp") / f"bud-shell-{uuid.uuid4().hex}"
    home = Path.home().resolve()
    command = (
        "echo made > made.txt; "
        f"echo escaped > {outside}; "
        f"ls {home} > listing.txt 2>&1; "
        'echo "key=${OPENAI_API_KEY:-none}"'
    )

    result = await run(workspace, command, 30, never)

    assert (workspace / "made.txt").read_text() == "made\n"
    assert not outside.exists()
    assert "not permitted" in (workspace / "listing.txt").read_text()
    assert "key=none" in result["stdout"]


@macos
async def test_a_slow_command_is_stopped(workspace):
    result = await run(workspace, "sleep 30", 1, never)
    assert result["timed_out"] == "Stopped after 1 seconds."
    assert result["exit_code"] != 0


@macos
async def test_the_network_goes_through_the_proxy_and_its_judge(workspace):
    server, port = await serve_once(b"hello from the site")
    asked: list[str] = []

    async def allow(host: str) -> bool:
        asked.append(host)
        return True

    try:
        url = f"http://127.0.0.1:{port}/"
        allowed = await run(workspace, f"curl -sS -m 5 {url}", 30, allow)
        blocked = await run(workspace, f"curl -sS -m 5 {url}", 30, never)
        direct = await run(workspace, f"curl -sS -m 5 --noproxy '*' {url}", 30, allow)
    finally:
        server.close()

    assert allowed["stdout"] == "hello from the site"
    assert asked == ["127.0.0.1"]
    assert blocked["blocked_sites"] == ["127.0.0.1"]
    assert "hello" not in blocked["stdout"]
    assert "hello" not in direct["stdout"]
    assert direct["exit_code"] != 0


@macos
async def test_a_site_the_owner_allowed_skips_the_judge(workspace, tmp_path):
    grants = NetworkGrants(tmp_path / "network-grants.json")
    fake = FakeReviewer(Verdict.PROMPT)
    tools: dict[str, Any] = {
        tool.name: tool.function
        for tool in build_tools(workspace, grants, lambda: cast(ToolReviewer, fake))
    }
    run_command, allow_network = tools["run_command"], tools["allow_network"]
    assert allow_network("127.0.0.1", "The local test site") == (
        "Shell commands may now reach 127.0.0.1."
    )
    assert "Give only the host name" in allow_network("http://x.example/a", "no")
    server, port = await serve_once(b"granted")
    ctx = SimpleNamespace(metadata={"bud_request": "Fetch the local page"})
    try:
        result = await run_command(ctx, f"curl -sS -m 5 http://127.0.0.1:{port}/", 30)
    finally:
        server.close()
    assert result["stdout"] == "granted"
    assert fake.requests == []
    assert os.stat(grants.path).st_size > 0


@macos
async def test_private_folders_and_launching_programs_are_refused(workspace, tmp_path):
    private = tmp_path / "data"
    private.mkdir()
    (private / ".env").write_text("OPENAI_API_KEY=sk-secret")
    marker = tmp_path / "launched"
    label = f"bud.test.{uuid.uuid4().hex}"
    command = (
        f"cat {private}/.env; "
        f"launchctl submit -l {label} -- /usr/bin/touch {marker}; "
        "cp /usr/bin/open ./o && ./o -g /System/Applications/Calculator.app; echo open=$?"
    )
    try:
        result = await run(workspace, command, 30, never, [private])
        await asyncio.sleep(1)
    finally:
        os.system(f"launchctl remove {label} 2>/dev/null")
    assert "sk-secret" not in result["stdout"]
    assert not marker.exists()
    assert "open=0" not in result["stdout"]


@macos
async def test_a_background_command_reaches_only_allowed_sites(workspace, tmp_path):
    """build_background takes no reviewer: a site the owner allowed works, and any other site
    is blocked, since nobody is there to judge it hours later."""
    from bud.core.server import build_background

    server, port = await serve_once(b"hello from the site")
    background = build_background(workspace, tmp_path)
    assert background.run_shell is not None
    url = f"http://127.0.0.1:{port}/"
    try:
        blocked = await background.run_shell(f"curl -sS -m 5 {url}", 30, "fetch it")
        NetworkGrants(tmp_path / "network-grants.json").add("127.0.0.1")
        allowed = await background.run_shell(f"curl -sS -m 5 {url}", 30, "fetch it")
    finally:
        server.close()
    assert blocked["blocked_sites"] == ["127.0.0.1"]
    assert allowed["stdout"] == "hello from the site"
