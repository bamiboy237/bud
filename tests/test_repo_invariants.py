"""Repository invariants enforced cleanly across Python, Swift, docs, and isolation rules."""

from __future__ import annotations

import ast
import json
import re
import subprocess
from collections.abc import Iterable
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC_BUD = ROOT / "src" / "bud"
TESTS_DIR = ROOT / "tests"
MAC_SOURCES = ROOT / "mac" / "Sources" / "BudCompanion"
MAC_TESTS = ROOT / "mac" / "Tests"
MATERIAL_SWIFT = MAC_SOURCES / "Material.swift"
TY_BASELINE = ROOT / ".ty" / "baseline.json"

MAX_PYTHON_LINES = 2700
MAX_SWIFT_LINES = 2100
MODULAR_LINE_LIMIT = 1500
LARGE_FILE_ALLOWLIST = frozenset(
    {
        "src/bud/core/runner.py",
        "src/bud/core/routines.py",
        "src/bud/core/server.py",
        "mac/Sources/BudCompanion/Companion.swift",
    }
)

SWIFT_STATE_RE = re.compile(r"@State\b(?!Object\b)")
MARK_BANNER_RE = re.compile(r"//\s*MARK:")
RAW_COLOR_RE = re.compile(r"\b(?:NS)?Color\(\s*red:")
TYPE_SILENCING_RE = re.compile(r"#\s*type:\s*ignore\b|\bcast\(\s*Any\s*,")
MARKDOWN_LINK_RE = re.compile(r"(?<!!)\[[^\]]+\]\(([^)#\s]+)")
CONFLICT_MARKER_RE = re.compile(r"^(?:<<<<<<<|=======|>>>>>>>)(?: .*)?$", re.MULTILINE)

FORBIDDEN_PATH_RE = re.compile(
    r"(?:^|/)\.env$|(?:^|/)data/|^tui/|^src/bud/world/|^src/bud/evals/|"
    r"\.db$|\.DS_Store$|^mac/\.build/|^mac/build/"
)
GATEWAY_FORBIDDEN_IMPORTS = frozenset(
    {
        "bud.core.server",
        "bud.core.runner",
        "bud.core.hub",
        "bud.core.log",
        "bud.harness",
    }
)
HARNESS_FORBIDDEN_IMPORTS = frozenset(
    {
        "bud.core.server",
        "bud.core.runner",
        "bud.core.hub",
        "bud.core.log",
        "bud.composio",
    }
)


def _strip_swift_comments_and_strings(source: str) -> str:
    """Replace Swift comments and string literals with spaces while keeping newlines."""
    out: list[str] = []
    i = 0
    n = len(source)
    block_depth = 0
    in_line = False
    in_string = False
    while i < n:
        ch = source[i]
        nxt = source[i : i + 2]
        if in_line:
            if ch == "\n":
                in_line = False
                out.append("\n")
            else:
                out.append(" ")
            i += 1
            continue
        if block_depth > 0:
            if nxt == "/*":
                block_depth += 1
                out.append("  ")
                i += 2
            elif nxt == "*/":
                block_depth -= 1
                out.append("  ")
                i += 2
            else:
                out.append("\n" if ch == "\n" else " ")
                i += 1
            continue
        if in_string:
            if ch == "\\" and i + 1 < n:
                out.append("  ")
                i += 2
            elif ch == '"':
                in_string = False
                out.append(" ")
                i += 1
            else:
                out.append("\n" if ch == "\n" else " ")
                i += 1
            continue
        if nxt == "//":
            in_line = True
            out.append("  ")
            i += 2
        elif nxt == "/*":
            block_depth = 1
            out.append("  ")
            i += 2
        elif ch == '"':
            in_string = True
            out.append(" ")
            i += 1
        else:
            out.append(ch)
            i += 1
    return "".join(out)


def find_swiftui_state_macro_uses(paths: Iterable[Path]) -> list[str]:
    """Flag @State outside comments/strings; use @StateObject/@ObservedObject/@Binding."""
    findings: list[str] = []
    for path in paths:
        stripped = _strip_swift_comments_and_strings(path.read_text(encoding="utf-8"))
        for lineno, line in enumerate(stripped.splitlines(), 1):
            if SWIFT_STATE_RE.search(line):
                findings.append(
                    f"{path}:{lineno}: forbidden @State (use @StateObject/@ObservedObject/@Binding)"
                )
    return findings


def find_swift_mark_banners(paths: Iterable[Path]) -> list[str]:
    """Flag // MARK: section banners in Swift sources and tests."""
    findings: list[str] = []
    for path in paths:
        for lineno, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if MARK_BANNER_RE.search(line):
                findings.append(f"{path}:{lineno}: remove // MARK: section banner")
    return findings


def find_raw_swift_colors(paths: Iterable[Path], *, allowed: Path = MATERIAL_SWIFT) -> list[str]:
    """Flag raw Color(red: / NSColor(red: calls outside Material.swift."""
    resolved_allowed = allowed.resolve()
    findings: list[str] = []
    for path in paths:
        if path.resolve() == resolved_allowed:
            continue
        stripped = _strip_swift_comments_and_strings(path.read_text(encoding="utf-8"))
        for lineno, line in enumerate(stripped.splitlines(), 1):
            if RAW_COLOR_RE.search(line):
                findings.append(
                    f"{path}:{lineno}: raw RGB color outside Material.swift "
                    "(use Paper/StoneTheme tokens in Material.swift)"
                )
    return findings


def find_src_type_silencing(paths: Iterable[Path]) -> list[str]:
    """Flag '# type: ignore' and 'cast(Any, ...)' in Python package sources."""
    findings: list[str] = []
    for path in paths:
        for lineno, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if TYPE_SILENCING_RE.search(line):
                findings.append(f"{path}:{lineno}: fix types instead of silencing ty")
    return findings


def count_ty_baseline_diagnostics(baseline_path: Path = TY_BASELINE) -> int:
    data = json.loads(baseline_path.read_text(encoding="utf-8"))
    files = data.get("files", {})
    return sum(len(entries) for entries in files.values())


def _call_name(node: ast.AST) -> str | None:
    if isinstance(node, ast.Name):
        return node.id
    if isinstance(node, ast.Attribute):
        prefix = _call_name(node.value)
        return f"{prefix}.{node.attr}" if prefix else node.attr
    return None


def find_direct_sqlite_connects(paths: Iterable[Path], *, owner: Path | None = None) -> list[str]:
    """Flag sqlite3.connect outside src/bud/core/db.py."""
    resolved_owner = (owner or (SRC_BUD / "core" / "db.py")).resolve()
    findings: list[str] = []
    for path in paths:
        if path.resolve() == resolved_owner:
            continue
        tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
        findings.extend(
            f"{path}:{node.lineno}: use bud.core.db (connect/transaction/"
            "memory_connection/read_only/backup_sqlite) instead of sqlite3.connect"
            for node in ast.walk(tree)
            if isinstance(node, ast.Call) and _call_name(node.func) == "sqlite3.connect"
        )
    return findings


def find_direct_mkstemp_calls(
    paths: Iterable[Path], *, owners: Iterable[Path] | None = None
) -> list[str]:
    """Flag tempfile.mkstemp outside src/bud/core/io.py and src/bud/core/db.py."""
    resolved_owners = {
        path.resolve()
        for path in (owners or (SRC_BUD / "core" / "io.py", SRC_BUD / "core" / "db.py"))
    }
    findings: list[str] = []
    for path in paths:
        if path.resolve() in resolved_owners:
            continue
        tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
        findings.extend(
            f"{path}:{node.lineno}: use bud.core.io "
            "(write_bytes_atomic/write_text_atomic/write_json_atomic)"
            for node in ast.walk(tree)
            if isinstance(node, ast.Call)
            and _call_name(node.func) in {"tempfile.mkstemp", "mkstemp"}
        )
    return findings


def find_discarded_create_tasks(paths: Iterable[Path]) -> list[str]:
    """Flag bare 'create_task(...)' expression statements whose Task reference is dropped."""
    findings: list[str] = []
    for path in paths:
        tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
        findings.extend(
            f"{path}:{node.lineno}: bind create_task(...) to a strong reference "
            "(e.g. Runner._track_task)"
            for node in ast.walk(tree)
            if isinstance(node, ast.Expr)
            and isinstance(node.value, ast.Call)
            and isinstance(node.value.func, ast.Attribute)
            and node.value.func.attr == "create_task"
        )
    return findings


def _imported_modules(path: Path) -> list[tuple[int, str]]:
    tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
    imports: list[tuple[int, str]] = []
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            imports.extend((node.lineno, alias.name) for alias in node.names)
        elif isinstance(node, ast.ImportFrom) and node.level == 0 and node.module:
            imports.append((node.lineno, node.module))
    return imports


def _matches_prefix(module: str, prefixes: frozenset[str]) -> bool:
    return any(module == prefix or module.startswith(f"{prefix}.") for prefix in prefixes)


def find_layer_violations(paths: Iterable[Path], *, src_root: Path = SRC_BUD) -> list[str]:
    """Enforce unidirectional imports: gateway and harness stay decoupled from core/composio."""
    resolved_src = src_root.resolve()
    findings: list[str] = []
    for path in paths:
        rel = path.resolve().relative_to(resolved_src)
        layer = rel.parts[0] if rel.parts else ""
        if layer == "gateway":
            forbidden = GATEWAY_FORBIDDEN_IMPORTS
        elif layer == "harness":
            forbidden = HARNESS_FORBIDDEN_IMPORTS
        else:
            continue
        for lineno, module in _imported_modules(path):
            if _matches_prefix(module, forbidden):
                findings.append(f"{path}:{lineno}: bud.{layer} must not import {module}")
    return findings


def find_oversized_modules(
    python_paths: Iterable[Path],
    swift_paths: Iterable[Path],
    *,
    root: Path = ROOT,
) -> list[str]:
    """Prevent module size creep above hard ceilings and outside the legacy allowlist."""
    findings: list[str] = []
    resolved_root = root.resolve()
    for path in python_paths:
        lines = len(path.read_text(encoding="utf-8").splitlines())
        rel = path.resolve().relative_to(resolved_root).as_posix()
        if lines > MAX_PYTHON_LINES or (
            lines > MODULAR_LINE_LIMIT and rel not in LARGE_FILE_ALLOWLIST
        ):
            findings.append(f"{rel}: {lines} lines exceeds Python module size budget")
    for path in swift_paths:
        lines = len(path.read_text(encoding="utf-8").splitlines())
        rel = path.resolve().relative_to(resolved_root).as_posix()
        if lines > MAX_SWIFT_LINES or (
            lines > MODULAR_LINE_LIMIT and rel not in LARGE_FILE_ALLOWLIST
        ):
            findings.append(f"{rel}: {lines} lines exceeds Swift module size budget")
    return findings


def find_forbidden_tracked_paths(tracked_paths: Iterable[str]) -> list[str]:
    return [path for path in tracked_paths if FORBIDDEN_PATH_RE.search(path)]


def find_conflict_markers(paths: Iterable[Path]) -> list[str]:
    findings: list[str] = []
    for path in paths:
        if not path.is_file():
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        if CONFLICT_MARKER_RE.search(text):
            findings.append(str(path))
    return findings


def find_broken_markdown_links(paths: Iterable[Path]) -> list[str]:
    broken: list[str] = []
    for path in paths:
        text = path.read_text(encoding="utf-8")
        for match in MARKDOWN_LINK_RE.finditer(text):
            target = match.group(1)
            if "://" in target or target.startswith(("mailto:", "#")):
                continue
            resolved = (path.parent / target).resolve()
            if not resolved.exists():
                broken.append(f"{path}: broken link -> {target}")
    return broken


def find_doc_em_dashes(paths: Iterable[Path]) -> list[str]:
    findings: list[str] = []
    for path in paths:
        for lineno, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if "—" in line:
                findings.append(f"{path}:{lineno}: replace em dash with plain punctuation")
    return findings


def find_live_test_references(paths: Iterable[Path]) -> list[str]:
    """Flag test string/int literals referencing live ~/.bud or port 8420."""
    findings: list[str] = []
    for path in paths:
        if path.name == "test_repo_invariants.py":
            continue
        tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
        for node in ast.walk(tree):
            if isinstance(node, ast.Constant):
                if isinstance(node.value, int) and not isinstance(node.value, bool):
                    if node.value == 8420:
                        findings.append(f"{path}:{node.lineno}: test references live port 8420")
                elif isinstance(node.value, str) and (
                    "~/.bud" in node.value or ":8420" in node.value
                ):
                    findings.append(
                        f"{path}:{node.lineno}: test literal references ~/.bud or :8420"
                    )
    return findings


def _swift_source_files() -> list[Path]:
    return sorted(MAC_SOURCES.rglob("*.swift"))


def _swift_all_files() -> list[Path]:
    return sorted([*MAC_SOURCES.rglob("*.swift"), *MAC_TESTS.rglob("*.swift")])


def _python_src_files() -> list[Path]:
    return sorted(SRC_BUD.rglob("*.py"))


def _python_test_files() -> list[Path]:
    return sorted(TESTS_DIR.rglob("*.py"))


def _git_tracked_paths() -> list[str]:
    output = subprocess.check_output(["git", "ls-files"], cwd=ROOT, text=True)
    return [line for line in output.splitlines() if line]


def test_swift_has_no_state_macros() -> None:
    assert find_swiftui_state_macro_uses(_swift_source_files()) == []


def test_swift_has_no_mark_banners() -> None:
    assert find_swift_mark_banners(_swift_all_files()) == []


def test_swift_has_no_raw_colors_outside_material() -> None:
    assert find_raw_swift_colors(_swift_source_files()) == []


def test_python_src_has_no_type_silencing_and_zero_ty_baseline() -> None:
    assert find_src_type_silencing(_python_src_files()) == []
    assert count_ty_baseline_diagnostics() == 0


def test_single_sqlite_owner_is_bud_core_db() -> None:
    assert find_direct_sqlite_connects(_python_src_files()) == []


def test_single_atomic_io_owner_is_bud_core_io() -> None:
    assert find_direct_mkstemp_calls(_python_src_files()) == []


def test_no_discarded_create_task_calls() -> None:
    assert find_discarded_create_tasks(_python_src_files()) == []


def test_layer_boundaries_hold() -> None:
    assert find_layer_violations(_python_src_files()) == []


def test_module_size_ratchet_holds() -> None:
    assert find_oversized_modules(_python_src_files(), _swift_source_files()) == []


def test_repo_paths_conflicts_docs_and_test_isolation() -> None:
    tracked = _git_tracked_paths()
    assert find_forbidden_tracked_paths(tracked) == []
    assert find_conflict_markers(ROOT / path for path in tracked) == []
    doc_paths = [ROOT / "AGENTS.md", *sorted((ROOT / ".agents" / "skills").rglob("*.md"))]
    assert find_broken_markdown_links(doc_paths) == []
    assert (
        find_doc_em_dashes(
            [ROOT / "AGENTS.md", ROOT / ".agents" / "skills" / "checks" / "SKILL.md"]
        )
        == []
    )
    assert find_live_test_references(_python_test_files()) == []


def test_invariant_gates_catch_injected_violations(tmp_path: Path) -> None:
    bad_swift = tmp_path / "BadView.swift"
    bad_swift.write_text(
        "// MARK: Broken\n"
        'let ignored = "@State var ok = 1; Color(red: 1, green: 0, blue: 0)"\n'
        "@State private var count = 0\n"
        "let c = Color(red: 0.5, green: 0.5, blue: 0.5)\n",
        encoding="utf-8",
    )
    assert len(find_swiftui_state_macro_uses([bad_swift])) == 1
    assert "@StateObject" in find_swiftui_state_macro_uses([bad_swift])[0]
    assert len(find_swift_mark_banners([bad_swift])) == 1
    assert len(find_raw_swift_colors([bad_swift], allowed=tmp_path / "Material.swift")) == 1

    bad_py = tmp_path / "bad_mod.py"
    bad_py.write_text(
        "import asyncio\n"
        "import sqlite3\n"
        "import tempfile\n"
        "from typing import Any, cast\n"
        "x = cast(Any, 1)\n"
        "y = 1  # type: ignore\n"
        "sqlite3.connect(':memory:')\n"
        "tempfile.mkstemp()\n"
        "async def f():\n"
        "    asyncio.create_task(f())\n",
        encoding="utf-8",
    )
    assert len(find_src_type_silencing([bad_py])) == 2
    assert "bud.core.db" in find_direct_sqlite_connects([bad_py], owner=tmp_path / "db.py")[0]
    assert "bud.core.io" in find_direct_mkstemp_calls([bad_py], owners=[tmp_path / "io.py"])[0]
    assert len(find_discarded_create_tasks([bad_py])) == 1

    layer_root = tmp_path / "bud"
    (layer_root / "gateway").mkdir(parents=True)
    bad_gw = layer_root / "gateway" / "bad.py"
    bad_gw.write_text("from bud.harness.agent import Harness\n", encoding="utf-8")
    assert len(find_layer_violations([bad_gw], src_root=layer_root)) == 1

    baseline = tmp_path / "baseline.json"
    baseline.write_text('{"version": 0, "files": {"a.py": [{"line": 1}]}}', encoding="utf-8")
    assert count_ty_baseline_diagnostics(baseline) == 1

    assert find_forbidden_tracked_paths([".env", "tui/Cargo.toml", "src/bud/ok.py"]) == [
        ".env",
        "tui/Cargo.toml",
    ]
    bad_doc = tmp_path / "AGENTS.md"
    bad_doc.write_text("Bad — link [missing](nope.md)\n", encoding="utf-8")
    assert len(find_broken_markdown_links([bad_doc])) == 1
    assert len(find_doc_em_dashes([bad_doc])) == 1

    bad_test = tmp_path / "test_bad_live.py"
    bad_test.write_text("URL = 'http://127.0.0.1:8420'\nPORT = 8420\n", encoding="utf-8")
    assert len(find_live_test_references([bad_test])) == 2
