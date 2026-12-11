# AGENTS.md

Bud is a local-first personal AI assistant: Python backend in `src/bud` and macOS Rune desktop frontend in `desktop-rune/`.

## Setup & Checks

Run CI-matched checks with `scripts/check` (`fast`, `python`, `desktop`, or `all`):

```sh
uv sync --locked
scripts/check fast     # ruff lint/format, ty (zero baseline), and repo invariants
scripts/check python   # fast + offline pytest suite (-n 2)
scripts/check desktop  # desktop-rune cargo fmt, strict clippy, and tests
scripts/check all      # python + desktop on macOS
```

Add Python dependencies with `uv add` and commit `uv.lock`. Details live in `.agents/skills/checks/SKILL.md`.

## Automated Rule Enforcers

| Rule | Automated Enforcer | Scope |
|---|---|---|
| Ruff formatting, imports, bugbear, blind-except (`BLE`), print (`T20`), pytest (`PT`), complexity (`C901 <= 15`) | `scripts/check fast` (`pyproject.toml`) | `src/`, `tests/`, `scripts/dev-stack` |
| Strict type checking (`0` diagnostics in `.ty/baseline.json`, no `# type: ignore` or `cast(Any, ...)`) | `scripts/check fast` (`ty check`, `test_repo_invariants.py`) | `src/bud/` |
| Single SQLite connection owner (`bud.core.db`) and atomic IO owner (`bud.core.io`) | `test_repo_invariants.py` (AST checks) | `src/bud/` |
| No discarded `create_task(...)` statements and strict `gateway` / `harness` layer boundaries | `test_repo_invariants.py` (AST checks) | `src/bud/` |
| Module line-count ratchet (`<= 1500` new Python files, legacy cap `2700` Py; `<= 1000` Rust) | `test_repo_invariants.py` | `src/bud/`, `desktop-rune/src/` |
| Zero `#[allow(...)]` suppressions and zero `// MARK:` banners | `test_repo_invariants.py` | `desktop-rune/src/` |
| Offline test isolation (never target `~/.bud` or port `8420`) and zero forbidden tracked files | `test_repo_invariants.py` | Repo & `tests/` |

## Isolation & Dev Stack

- Behavior tests in `tests/` run offline with temp `DATA_DIR`, temp `WORKSPACE_DIR`, and port `0`. Never point tests at `~/.bud` or `127.0.0.1:8420`.
- Preview Mac app changes with `scripts/dev-stack` instead of custom build or `pkill` commands:

```sh
scripts/dev-stack up              # isolated Bud Dev (app.bud.companion.dev), free port, temp workspace, snapshots live Composio bindings
scripts/dev-stack shot card --rect 1020,280,420,620
scripts/dev-stack down            # stop only this dev stack and remove its temp state
```

## Branches & Docs

Enable `.githooks` on fresh clones (`git config core.hooksPath .githooks`); never commit on `master`. Keep secrets (`.env`), personal notes, and local `data/` out of Git.

- [Setup & updates](docs/setup.md)
- [Architecture & jobs](docs/architecture.md)
- [Security & approvals](docs/security.md)
- [Testing & CI](docs/testing.md)
