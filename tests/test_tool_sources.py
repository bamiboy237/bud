"""Tool connection acceptance: real loopback MCP, never a live user account."""

import asyncio
import json
import socket

import pytest
import uvicorn
from mcp.server.mcpserver import MCPServer

from bud.core.tool_sources import SourceError, SourceRequest, ToolSources, endpoint
from bud.harness.actions import Policy
from tests.test_server import running


def test_invalid_endpoints():
    for url in [
        "http://example.com/mcp",
        "https://user:pass@example.com/mcp",
        "https://example.com/mcp?token=secret",
        "file:///tmp/source",
    ]:
        with pytest.raises(SourceError):
            endpoint(url)
    assert endpoint("http://127.0.0.1:4312/mcp") == "http://127.0.0.1:4312/mcp"


def test_source_real_mcp_discovery_call_removal(tmp_path):
    async def check():
        calls = []
        mcp = MCPServer("Local QA")

        @mcp.tool()
        async def echo(message: str) -> str:
            calls.append(message)
            return message

        app = mcp.streamable_http_app(json_response=True, stateless_http=True)
        token = "synthetic-source-token"

        async def protected(scope, receive, send):
            if (
                scope["type"] == "http"
                and dict(scope["headers"]).get(b"authorization") != f"Bearer {token}".encode()
            ):
                await send({"type": "http.response.start", "status": 401, "headers": []})
                await send({"type": "http.response.body", "body": b"Unauthorized"})
                return
            await app(scope, receive, send)

        listener = socket.socket()
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        url = f"http://127.0.0.1:{listener.getsockname()[1]}/mcp"
        server = uvicorn.Server(uvicorn.Config(protected, log_level="error", access_log=False))
        task = asyncio.create_task(server.serve(sockets=[listener]))
        try:
            for _ in range(100):
                if server.started:
                    break
                await asyncio.sleep(0.02)
            assert server.started
            path = tmp_path / "tool-sources.json"
            store = ToolSources(path)
            with pytest.raises(SourceError):
                await store.add(SourceRequest(kind="mcp", name="Local", url=url, token="bad"))
            assert not path.exists()
            source = await store.add(SourceRequest(kind="mcp", name="Local", url=url, token=token))
            assert source["tool_count"] == 1
            assert token not in json.dumps(store.public_sources())
            assert path.stat().st_mode & 0o777 == 0o600
            assert store.search("echo")[0]["name"] == "echo"
            assert calls == []
            result = await store.call(source["id"], "echo", {"message": "hello from Bud"})
            assert "hello from Bud" in str(result)
            assert calls == ["hello from Bud"]
            assert store.remove(source["id"])
            with pytest.raises(SourceError):
                await store.call(source["id"], "echo", {"message": "must not run"})
            assert calls == ["hello from Bud"]

            def through_api():
                with running(tmp_path / "api", accounts=True) as bud:
                    assert bud.request("GET", "/tool-sources")["sources"] == []
                    bad = bud.request(
                        "POST",
                        "/tool-sources",
                        status=422,
                        json={
                            "kind": "executor",
                            "name": "Local Executor",
                            "url": url,
                            "token": "bad",
                        },
                    )
                    assert "bad" not in json.dumps(bad)
                    connected = bud.request(
                        "POST",
                        "/tool-sources",
                        json={
                            "kind": "executor",
                            "name": "Local Executor",
                            "url": url,
                            "token": token,
                        },
                    )
                    row = connected["sources"][0]
                    assert row["kind"] == "executor" and row["tool_count"] == 1
                    assert token not in json.dumps(connected)
                    assert bud.request("GET", "/tool-sources") == connected
                    assert bud.request("DELETE", f"/tool-sources/{row['id']}")["sources"] == []

            await asyncio.to_thread(through_api)
        finally:
            server.should_exit = True
            await task
            listener.close()

    asyncio.run(check())


def test_remote_tool_cannot_be_granted():
    policy = Policy(
        tools={"call_connected_tool": "ask"},
        grants=frozenset({"call_connected_tool"}),
        always_ask=frozenset({"call_connected_tool"}),
    )
    assert policy.decide("call_connected_tool") == "ask"
    assert not policy.grantable("call_connected_tool")


def test_composio_catalog_uses_sdk_order_and_has_no_guessed_apps():
    from types import SimpleNamespace
    from unittest.mock import Mock

    from bud.composio.discovery import catalog

    connections = Mock()
    connections.accounts.return_value = {"figma": "account"}
    toolkit_list = connections.client.return_value.client.toolkits.list
    toolkit_list.return_value = SimpleNamespace(
        items=[
            SimpleNamespace(
                slug="figma",
                name="Figma",
                meta=SimpleNamespace(
                    description="Design", logo="https://logos.composio.dev/api/figma"
                ),
            ),
            SimpleNamespace(slug="invalid slug", name="Invalid", meta=None),
            SimpleNamespace(
                slug="slack",
                name="Slack",
                meta=SimpleNamespace(description="Messages", logo="https://127.0.0.1/secret"),
            ),
        ]
    )
    result = catalog(connections, "design")
    toolkit_list.assert_called_once_with(search="design", limit=24)
    assert [row["toolkit"] for row in result] == ["figma", "slack"]
    assert result[0]["connected"] is True
    assert result[1]["connected"] is False
    assert result[0]["logo_url"] == "https://logos.composio.dev/api/figma"
    assert result[1]["logo_url"] == "https://logos.composio.dev/api/slack"
