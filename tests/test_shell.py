"""bud's sandboxed shell: writes stay in the workspace, secrets stay out, and the network
goes through a proxy that asks the decision model about unfamiliar sites."""

import asyncio
import uuid
from pathlib import Path
from typing import cast

import pytest

from bud import shell
from bud.harness.review import ReviewResult, ToolReviewer, Verdict
from bud.shell import Proxy, run

macos = pytest.mark.skipif(not shell.available(), reason="needs the macOS sandbox")


@pytest.fixture
def workspace(tmp_path):
    root = tmp_path.resolve() / "workspace"
    root.mkdir()
    return root


async def never(host: str) -> bool:
    return False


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
async def test_a_cancelled_command_is_stopped_and_reaped(workspace):
    task = asyncio.create_task(run(workspace, "sleep 30", 60, never))
    await asyncio.sleep(1)
    task.cancel()
    with pytest.raises(asyncio.CancelledError):
        await task


async def serve_once(body: bytes) -> tuple[asyncio.Server, int]:
    async def answer(reader, writer):
        await reader.readuntil(b"\r\n\r\n")
        writer.write(b"HTTP/1.1 200 OK\r\nContent-Length: %d\r\n\r\n" % len(body) + body)
        await writer.drain()
        writer.close()

    server = await asyncio.start_server(answer, "127.0.0.1", 0)
    return server, server.sockets[0].getsockname()[1]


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
    # Without the proxy the sandbox has no network at all.
    assert "hello" not in direct["stdout"]
    assert direct["exit_code"] != 0


class FakeReviewer:
    def __init__(self, verdict: Verdict) -> None:
        self.verdict = verdict
        self.requests = []

    async def review(self, request):
        self.requests.append(request)
        return ReviewResult(verdict=self.verdict, reason="")


def reviewer(verdict: Verdict) -> ToolReviewer:
    return cast(ToolReviewer, FakeReviewer(verdict))


async def proxy_reply(request: bytes) -> bytes:
    async def allow(host: str) -> bool:
        return True

    proxy = Proxy(allow)
    port = await proxy.start()
    try:
        reader, writer = await asyncio.open_connection("127.0.0.1", port, limit=1 << 20)
        writer.write(request)
        await writer.drain()
        reply = await asyncio.wait_for(reader.read(), 5)
        writer.close()
        return reply
    finally:
        await proxy.close()
