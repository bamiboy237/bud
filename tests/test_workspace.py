import hashlib
import re

import pytest
from pydantic_ai import ModelRetry, RunContext, ToolReturn, models
from pydantic_ai.messages import ModelResponse, ToolCallPart
from pydantic_ai.models.test import TestModel
from pydantic_ai.usage import RunUsage
from pydantic_ai_harness.filesystem import FileSystemToolset

from bud.workspace import build_tools, read_capabilities
from tests.runner_support import reply, running_bud


@pytest.fixture
def workspace(tmp_path, monkeypatch):
    monkeypatch.setattr(models, "ALLOW_MODEL_REQUESTS", False)
    root = tmp_path / "workspace"
    root.mkdir()
    tools = {tool.name: tool.function for tool in build_tools(root, tmp_path / "claims.jsonl")}
    return root, tools


class Reader:
    """The harness FileSystem tools bud's agent reads with, called outside a run."""

    def __init__(self, root):
        workspace, files = read_capabilities(root)
        ctx = RunContext(deps=None, model=TestModel(), usage=RunUsage())
        toolset = files.get_toolset()
        assert isinstance(toolset, FileSystemToolset)
        self.files = toolset
        backend = workspace.get_workspace(ctx, ref=None)
        assert backend is not None
        self.workspace = backend

    async def read(self, path: str) -> str:
        text = await self.files.read_file(path, workspace=self.workspace)
        assert isinstance(text, str)
        return text

    async def listing(self, path: str = ".") -> str:
        return await self.files.list_directory(path, workspace=self.workspace)

    async def search(self, pattern: str, path: str = ".") -> str:
        return await self.files.search_files(pattern, path=path, workspace=self.workspace)


def content_hash(header: str) -> str:
    found = re.search(r"hash:([0-9a-f]{12})", header)
    assert found, header
    return found.group(1)


def approved(approval_id="approval-1"):
    return RunContext(
        deps=None,
        model=TestModel(),
        usage=RunUsage(),
        tool_call_approved=True,
        tool_call_metadata={"approval_id": approval_id},
    )


def result_of(result):
    return result.return_value if isinstance(result, ToolReturn) else result


async def test_create_read_update_and_search_use_real_files(workspace):
    root, tools = workspace
    reader = Reader(root)
    created = tools["workspace_create"](approved(), "note.md", "First café note")
    assert isinstance(created, ToolReturn)
    assert created.return_value["ok"] is True
    assert created.metadata["artifact"]["path"] == "note.md"
    assert (root / "note.md").read_text() == "First café note"

    read = await reader.read("note.md")
    assert "First café note" in read
    revision = content_hash(read)
    assert hashlib.sha256("First café note".encode()).hexdigest().startswith(revision)

    updated = tools["workspace_update"](
        approved("approval-2"), "note.md", "Second café note", revision
    )
    assert result_of(updated)["ok"] is True
    assert (root / "note.md").read_text() == "Second café note"
    assert "note.md" in await reader.search("café")


async def test_traversal_is_refused_for_approved_writes(workspace, tmp_path):
    root, tools = workspace
    outside = tmp_path / "outside.txt"
    outside.write_text("outside stays intact")
    before = sorted(root.iterdir())
    for path in ("../outside.txt", "/outside.txt"):
        result = tools["workspace_create"](approved(), path, "overwritten")
        assert result_of(result)["ok"] is False
    assert outside.read_text() == "outside stays intact"
    assert sorted(root.iterdir()) == before


def test_workspace_root_must_not_be_a_symlink(tmp_path):
    actual = tmp_path / "actual"
    actual.mkdir()
    linked = tmp_path / "linked"
    linked.symlink_to(actual, target_is_directory=True)
    with pytest.raises(OSError, match=r"Not a directory|symbolic|symlink|loop"):
        build_tools(linked, tmp_path / "claims.jsonl")


async def test_stale_revision_and_existing_destination_preserve_file(workspace):
    root, tools = workspace
    note = root / "note.md"
    note.write_text("original")
    revision = content_hash(await Reader(root).read("note.md"))
    note.write_text("edited outside Bud")

    update = tools["workspace_update"](approved(), "note.md", "replacement", revision)
    assert result_of(update)["ok"] is False
    create = tools["workspace_create"](approved("approval-2"), "note.md", "replacement")
    assert result_of(create)["ok"] is False
    assert note.read_text() == "edited outside Bud"


def test_replayed_approval_does_not_redispatch_or_authorize_other_bytes(workspace):
    root, tools = workspace
    first = tools["workspace_create"](approved(), "note.md", "approved bytes")
    replay = tools["workspace_create"](approved(), "note.md", "approved bytes")
    assert result_of(first)["ok"] is True
    assert result_of(replay)["replayed"] is True
    other = tools["workspace_create"](approved(), "other.md", "approved bytes")
    assert result_of(other)["ok"] is False
    assert not (root / "other.md").exists()
    changed = tools["workspace_create"](approved(), "note.md", "different bytes")
    assert result_of(changed)["ok"] is False
    assert (root / "note.md").read_text() == "approved bytes"


async def test_secret_and_private_files_refused(workspace):
    root, tools = workspace
    for secret_path in (".env", ".git/config"):
        secret = root / secret_path
        secret.parent.mkdir(parents=True, exist_ok=True)
        secret.write_text("secret content")
        reader = Reader(root)
        with pytest.raises(ModelRetry):
            await reader.read(secret_path)
        assert "secret content" not in await reader.search("secret content")
        create = tools["workspace_create"](approved(), secret_path, "secret content")
        assert result_of(create)["ok"] is False


async def test_the_agent_reads_workspace_files_through_code_mode(tmp_path):
    code = 'await read_file(path="note.md")'

    def model(messages, info):
        if any(
            getattr(part, "tool_name", None) == "run_code" for m in messages for part in m.parts
        ):
            return reply("done")
        return ModelResponse(parts=[ToolCallPart("run_code", {"code": code}, tool_call_id="c1")])

    async with running_bud(tmp_path, model) as bud:
        (bud.root / "note.md").write_text("Cedar first draft")
        bud.log.append("owner", "session.created")
        bud.runner.start("owner", "What does note.md say?", "message-1")
        await bud.settle()
        results = [e.data for e in bud.log.read("owner") if e.type == "tool.result"]

    assert [r["tool"] for r in results] == ["run_code"]
    assert results[0]["outcome"] == "success"
    assert "Cedar first draft" in results[0]["result"]
