"""Run with `uv run python desktop-rune/test_offline.py` from the repository root."""

import json
import os
import sqlite3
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
        from bud.core.log import EventLog
        from tests.test_server import TOKEN, running, strict_from_boot

        def run_case(name, test_root, checkpoint=None, seed=None):
            strict_from_boot(test_root)
            with running(test_root, checkpoint) as server:
                primary = server.request("POST", "/sessions/primary")["session_id"]
                legacy = "feedc0de12345678abcd001122334455"
                log = EventLog(test_root / "data" / "bud.db")
                log.append(legacy, "session.created")
                log.append(
                    legacy,
                    "user.message",
                    {"text": "Legacy message preserved.", "message_id": "offline-old-message"},
                )
                legacy_before = log.read(legacy)
                try:
                    subprocess.run(
                        [binary, "--ignored", "--exact", f"offline::{name}"],
                        check=True,
                        timeout=90,
                        env={
                            "PATH": os.environ["PATH"],
                            "HOME": str(test_root),
                            "BUD_TOKEN": TOKEN,
                            "BUD_URL": str(server.client.base_url).rstrip("/"),
                            "BUD_OFFLINE_ROOT": str(test_root),
                            "BUD_UI_STATE_PATH": str(test_root / "state.json"),
                            **({"BUD_REPLAY_SEED": str(seed)} if seed is not None else {}),
                            **({"BUD_REPLAY_COMPACT": "1"} if os.getenv("BUD_REPLAY_COMPACT") else {}),
                            **(
                                {"BUD_REPLAY_CAPTURE": os.environ["BUD_REPLAY_CAPTURE"]}
                                if seed is not None and "BUD_REPLAY_CAPTURE" in os.environ
                                else {}
                            ),
                        },
                    )
                    assert server.request("POST", "/sessions/primary")["session_id"] == primary
                    assert log.read(legacy) == legacy_before
                    # The application may create private task/routine sessions, never a new chat.
                    with sqlite3.connect(test_root / "data" / "bud.db") as db:
                        public = {
                            row[0]
                            for row in db.execute("""
                                SELECT session_id FROM events WHERE type = 'session.created'
                                EXCEPT SELECT session_id FROM tasks
                                EXCEPT SELECT session_id FROM routine_occurrences
                            """)
                        }
                    assert public == {primary, legacy}
                    if checkpoint:
                        assert len(server.events("approval.granted")) == 1, "approval posted twice"
                finally:
                    if checkpoint:
                        server.kill()

        run_case("offline_flow", root)
        seed = os.environ.get("BUD_REPLAY_SEED")
        if "BUD_REPLAY_CAPTURE" in os.environ and seed is None:
            raise SystemExit("Specify one BUD_REPLAY_SEED to record a fixture run.")
        for value in [int(seed)] if seed is not None else [17, 117, 1024]:
            run_case("offline_approval_feedback", root / f"held-{value}", "after_claim", seed=value)


if __name__ == "__main__":
    main()
