"""Owner-configured MCP sources. Credentials stay on Bud's server, not in tool metadata."""

from __future__ import annotations

import asyncio
import json
from contextlib import asynccontextmanager
from dataclasses import dataclass
from pathlib import Path
from threading import RLock
from typing import Any, Literal
from urllib.parse import urlsplit
from uuid import uuid4

from pydantic import BaseModel, Field, SecretStr
from pydantic_ai import Tool
from pydantic_ai.mcp import MCPToolset
from pydantic_ai.toolsets import FunctionToolset

from bud.release.backup import _atomic_write_bytes

EXECUTOR_ENDPOINT = "https://mcp.executor.sh/mcp"
MAX_SOURCES = 32
MAX_TOOLS = 512


class SourceError(ValueError):
    """Message safe to display to the owner."""


class SourceRequest(BaseModel):
    kind: Literal["executor", "mcp"]
    name: str = Field(min_length=1, max_length=80)
    url: str = Field(max_length=2048)
    token: SecretStr | None = Field(default=None, repr=False)


class RemoteTool(BaseModel):
    name: str
    description: str = ""
    schema_: dict[str, Any] = Field(alias="schema")


@dataclass(frozen=True)
class Source:
    id: str
    name: str
    kind: str
    url: str
    token: SecretStr | None
    tools: tuple[RemoteTool, ...]

    def public(self) -> dict:
        return {
            "id": self.id,
            "name": self.name,
            "kind": self.kind,
            "url": self.url,
            "tool_count": len(self.tools),
            "tools": [{"name": t.name, "description": t.description} for t in self.tools],
        }


def endpoint(value: str) -> str:
    url = value.strip()
    try:
        parsed = urlsplit(url)
        host = parsed.hostname
        port = parsed.port
    except ValueError:
        raise SourceError("Enter a valid MCP endpoint.") from None
    if (
        not host
        or parsed.username is not None
        or parsed.password is not None
        or parsed.query
        or parsed.fragment
        or any(c.isspace() for c in url)
        or parsed.scheme not in {"http", "https"}
        or (parsed.scheme == "http" and host not in {"127.0.0.1", "::1", "localhost"})
        or port == 0
    ):
        raise SourceError("Use an HTTPS MCP URL, or HTTP on this computer's loopback address.")
    return url


@asynccontextmanager
async def client(url: str, token: SecretStr | None):
    # Only the explicitly configured MCP endpoint receives this bearer token.
    # The MCP session never advertises filesystem roots, sampling or local credentials.
    headers = {"Authorization": f"Bearer {token.get_secret_value()}"} if token else {}
    server = MCPToolset(
        url,
        headers=headers,
        init_timeout=12.0,
        read_timeout=20.0,
        max_retries=0,
        tool_error_behavior="error",
        include_instructions=False,
        prefer_tasks=False,
        roots=[],
    )
    try:
        async with asyncio.timeout(30), server:
            yield server
    except SourceError:
        raise
    except Exception:
        raise SourceError(
            "Couldn’t reach this MCP server. Check the endpoint and access token."
        ) from None


async def inventory(server: MCPToolset) -> tuple[RemoteTool, ...]:
    tools = await server.list_tools()
    if len(tools) > MAX_TOOLS:
        raise SourceError("This source exposes too many tools. Use a scoped MCP connection.")
    seen: set[str] = set()
    found = []
    for tool in tools:
        if tool.name in seen or not tool.name or len(tool.name) > 160:
            raise SourceError("This server returned invalid tool names.")
        seen.add(tool.name)
        schema = tool.input_schema
        if len(json.dumps(schema)) > 32_000:
            raise SourceError("A tool schema is too large. Use a scoped MCP connection.")
        found.append(
            RemoteTool(name=tool.name, description=(tool.description or "")[:600], schema=schema)
        )
    return tuple(found)


class ToolSources:
    def __init__(self, path: Path) -> None:
        self.path = path
        self.lock = RLock()

    def _read(self) -> list[Source]:
        if not self.path.exists():
            return []
        return [
            Source(
                id=row["id"],
                name=row["name"],
                kind=row["kind"],
                url=row["url"],
                token=SecretStr(row["token"]) if row.get("token") else None,
                tools=tuple(RemoteTool.model_validate(tool) for tool in row["tools"]),
            )
            for row in json.loads(self.path.read_text())
        ]

    def _save(self, sources: list[Source]) -> None:
        rows = [
            {
                "id": s.id,
                "name": s.name,
                "kind": s.kind,
                "url": s.url,
                "token": s.token.get_secret_value() if s.token else None,
                "tools": [t.model_dump(by_alias=True) for t in s.tools],
            }
            for s in sources
        ]
        _atomic_write_bytes(self.path, json.dumps(rows).encode())

    def public_sources(self) -> list[dict[str, Any]]:
        with self.lock:
            return [source.public() for source in self._read()]

    def get(self, source_id: str) -> Source:
        with self.lock:
            source = next((s for s in self._read() if s.id == source_id), None)
        if source is None:
            raise SourceError("This source was removed. Select a current source.")
        return source

    async def add(self, request: SourceRequest) -> dict:
        url = endpoint(request.url)
        name = request.name.strip()
        if not name:
            raise SourceError("Enter a source name.")
        if request.token and any(c in request.token.get_secret_value() for c in "\r\n"):
            raise SourceError("Enter a valid access token.")
        async with client(url, request.token) as server:
            tools = await inventory(server)
        with self.lock:
            sources = self._read()
            if len(sources) >= MAX_SOURCES:
                raise SourceError("Remove an unused source before adding another.")
            if any(s.url == url and s.name.casefold() == name.casefold() for s in sources):
                raise SourceError("This source is already installed.")
            source = Source(uuid4().hex, name, request.kind, url, request.token, tools)
            self._save([*sources, source])
        return source.public()

    def remove(self, source_id: str) -> bool:
        with self.lock:
            sources = self._read()
            remaining = [s for s in sources if s.id != source_id]
            if len(sources) == len(remaining):
                return False
            self._save(remaining)
            return True

    def search(self, query: str = "") -> list[dict]:
        with self.lock:
            sources = self._read()
        words = query.casefold().split()
        result = []
        for source in sources:
            for tool in source.tools:
                haystack = f"{source.name} {tool.name} {tool.description}".casefold()
                if all(word in haystack for word in words):
                    result.append(
                        {
                            "source_id": source.id,
                            "source": source.name,
                            "name": tool.name,
                            "description": tool.description,
                            "schema": tool.schema_,
                        }
                    )
                    if len(result) >= 24:
                        return result
        return result

    async def call(self, source_id: str, tool_name: str, arguments: dict[str, Any]) -> Any:
        source = self.get(source_id)
        expected = next((t for t in source.tools if t.name == tool_name), None)
        if expected is None:
            raise SourceError("That tool is not installed on this source.")
        async with client(source.url, source.token) as server:
            # A changed schema cannot inherit a prior approval.
            tools = await inventory(server)
            if expected not in tools or self.get(source_id) != source:
                raise SourceError(
                    "This tool changed or was removed. Reconnect and request fresh approval."
                )
            return await server.direct_call_tool(tool_name, arguments)

    def toolset(self) -> FunctionToolset[None]:
        def search_connected_tools(query: str = "") -> list[dict]:
            """Find installed Executor or custom MCP tools and their input schemas."""
            return self.search(query)

        async def call_connected_tool(
            source_id: str, tool_name: str, arguments: dict[str, Any]
        ) -> Any:
            """Run a remote tool by source ID, name and arguments. Requires owner approval."""
            try:
                return await self.call(source_id, tool_name, arguments)
            except SourceError as exc:
                return {"successful": False, "error": str(exc)}

        return FunctionToolset([Tool(search_connected_tools), Tool(call_connected_tool)])
