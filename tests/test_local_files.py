"""Reading the owner's files outside the workspace: every call asks, links cannot disguise
what is read, and credential folders stay closed even with approval."""

import os
from pathlib import Path

import pytest
from pydantic_ai import RunContext, Tool
from pydantic_ai.models.test import TestModel
from pydantic_ai.toolsets import FunctionToolset
from pydantic_ai.usage import RunUsage

from bud.core.server import allow_file_tools
from bud.harness.actions import ActionGateway, Policy
from bud.workspace import describe_local, local_blocked, local_refusal, local_tools


@pytest.fixture
def home(tmp_path) -> Path:
    home = tmp_path / "home"
    (home / "Documents").mkdir(parents=True)
    (home / ".ssh").mkdir()
    (home / ".ssh" / "config").write_text("Host secret\n")
    return home


@pytest.fixture
def tools(home, tmp_path):
    workspace = tmp_path / "workspace"
    workspace.mkdir()
    blocked = local_blocked(home, [tmp_path / "data"], workspace)
    found = {tool.name: tool.function for tool in local_tools(blocked)}
    return found["read_local_file"], found["list_local_folder"], blocked


def test_reads_a_named_text_file(home, tools):
    read, _, _ = tools
    (home / "Documents" / "plan.txt").write_text("Ship on Friday.\n")
    result = read(str(home / "Documents" / "plan.txt"))  # type: ignore[call-arg]
    assert result["ok"]
    assert result["content"] == "Ship on Friday.\n"
    assert result["path"] == os.path.realpath(home / "Documents" / "plan.txt")


def test_blocked_folders_stay_closed_even_through_a_link(home, tools, tmp_path):
    read, _, blocked = tools
    (tmp_path / "data").mkdir()
    (tmp_path / "data" / "notes.txt").write_text("bud's own data")
    link = home / "Documents" / "notes.txt"
    link.symlink_to(tmp_path / "data" / "notes.txt")

    result = read(str(link))  # type: ignore[call-arg]
    assert not result["ok"]
    assert "Refused" in describe_local({"path": str(link)}, blocked)
    (tmp_path / "workspace" / "a.txt").write_text("x")
    assert not read(str(tmp_path / "workspace" / "a.txt"))["ok"]  # type: ignore[call-arg]


def test_a_path_through_a_link_is_refused_without_naming_its_target(home, tools):
    read, _, blocked = tools
    (home / "Documents" / "real.txt").write_text("x")
    (home / "Documents" / "alias.txt").symlink_to(home / "Documents" / "real.txt")
    result = read(str(home / "Documents" / "alias.txt"))  # type: ignore[call-arg]
    assert not result["ok"]
    assert "real.txt" not in result["error"]
    assert describe_local({"path": str(home / "Documents" / "real.txt")}, blocked) == (
        f"Opens {home / 'Documents' / 'real.txt'}"
    )


async def test_a_refused_path_is_denied_without_a_card_or_running(home, tools):
    _, _, blocked = tools
    ran: list[str] = []

    def read_local_file(path: str) -> str:
        ran.append(path)
        return "read"

    policy = Policy(tools={})
    allow_file_tools(policy)
    gateway = ActionGateway(
        FunctionToolset([Tool(read_local_file)]),
        policy=policy,
        record=lambda record: None,
        refuses={"read_local_file": lambda tool_args: local_refusal(tool_args, blocked)},
    )
    ctx = RunContext(deps=None, model=TestModel(), usage=RunUsage())
    loaded = await gateway.get_tools(ctx)
    result = await gateway.call_tool(
        "read_local_file", {"path": "~/.ssh/config"}, ctx, loaded["read_local_file"]
    )
    assert "hidden or credential" in result
    assert ran == []
