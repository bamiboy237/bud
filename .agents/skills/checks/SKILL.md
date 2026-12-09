---
name: checks
description: 'Run the checks CI enforces for Python and the macOS companion. Use after editing src/, tests/, or mac/, or when asked to verify, lint, type-check, or run the tests.'
---
# Project checks

Run these from the repository root via `scripts/check`. They match `.github/workflows/ci.yml`.

## Quick commands

```sh
scripts/check fast         # ruff check + format, ty check, and tests/test_repo_invariants.py
scripts/check python       # fast checks + full offline pytest suite (-n 2)
scripts/check mac          # swift test -c release (handles Apple CLT macro plugin automatically)
scripts/check mac-package  # builds and verifies signed mac/build/bud.app + bundled assets
scripts/check all          # python + mac (on macOS)
```

## Python rules

- `uv sync --locked` fails when `uv.lock` is stale; regenerate it with `uv lock`.
- Ruff covers `src`, `tests`, and `scripts/dev-stack`, with line length `100`, `max-complexity = 15`, and rules `E, F, I, B, UP, SIM, BLE, C90, PERF, RUF, S110, S112, T20, PT` in `pyproject.toml`.
- `ty check` runs with a zero-diagnostic baseline (`.ty/baseline.json`). Fix underlying types instead of adding `# type: ignore`, `cast(Any, ...)`, or updating the baseline.
- `pytest` runs offline (`asyncio_mode = "auto"`, 120 s per-test timeout, strict markers). Iterate on one file with `.venv/bin/pytest tests/test_server.py -x`.

## macOS companion

Run `scripts/check mac` for Swift tests or `scripts/check mac-package` for full app bundling. Test notes live in [mac/Tests/README.md](../../../mac/Tests/README.md).

## Report

Name each command run (`scripts/check ...`) and whether it passed, including exact pass/fail counts. Name any check not run and why.
