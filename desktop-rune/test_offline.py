"""Run with `uv run python desktop-rune/test_offline.py` from the repository root."""

import json
import os
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory


def main():
    repo = Path(__file__).resolve().parents[1]
    build = subprocess.check_output(
        ["cargo", "test", "--locked", "--offline", "--no-run", "--message-format=json"],
        cwd=repo / "desktop-rune",
        text=True,
    )
    binary = next(
        record["executable"]
        for line in build.splitlines()
        if (record := json.loads(line)).get("executable") and record["target"]["name"] == "bud-rune"
    )
    with TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        os.chdir(root)
        os.environ.update(
            HOME=str(root),
            DATA_DIR=str(root / "data"),
            WORKSPACE_DIR=str(root / "data/workspace"),
            DBOS_DISABLE_OTLP="true",
        )
        sys.path.insert(0, str(repo))
        from tests.test_server import TOKEN, running, strict_from_boot

        strict_from_boot(root)
        with running(root) as server:
            subprocess.run(
                [binary, "--ignored", "--exact", "offline::offline_flow"],
                check=True,
                timeout=90,
                env={
                    "PATH": os.environ["PATH"],
                    "HOME": str(root),
                    "BUD_TOKEN": TOKEN,
                    "BUD_URL": str(server.client.base_url).rstrip("/"),
                    "BUD_OFFLINE_ROOT": str(root),
                    "BUD_UI_STATE_PATH": str(root / "state.json"),
                },
            )


if __name__ == "__main__":
    main()
