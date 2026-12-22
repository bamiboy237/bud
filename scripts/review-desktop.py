"""Open a disposable, offline Bud review workspace, separate from the user's data."""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from uuid import uuid4

ROOT = Path(__file__).resolve().parent.parent
sys.path[:0] = [str(ROOT), str(ROOT / "src")]

from bud.core.log import EventLog  # noqa: E402
from tests.test_server import TOKEN, running, strict_from_boot  # noqa: E402


def seed(server, root: Path) -> str:
    session = server.request("POST", "/sessions/primary")["session_id"]
    log = EventLog(server.data / "composio" / "sessions" / "offline-scope" / "bud.db")
    for question, answer in (
        (
            "Can you organize the Northwind handoff?",
            "The team has three outstanding items. I found the project brief "
            "and the milestone notes.\n\n"
            "| Item | Owner | Status |\n| --- | --- | --- |\n"
            "| Release notes | Jordan | Ready |\n| Checklist | Alex | In progress |\n"
            "| QA | Casey | Pending |\n\nI'll prepare the report for your review.",
        ),
        (
            "What should I focus on first?",
            "Start with the checklist. Casey needs it before the review, "
            "and Jordan can use it to finish the release notes.",
        ),
    ):
        mid, rid = uuid4().hex, uuid4().hex
        log.append(session, "user.message", {"text": question, "message_id": mid})
        log.append(
            session,
            "run.completed",
            {
                "run_id": rid,
                "messages": [
                    {"kind": "response", "parts": [{"part_kind": "text", "content": answer}]},
                ],
            },
        )
    for title, cron, paused in (
        ("Morning inbox digest", "0 8 * * 1-5", False),
        ("Weekly project brief", "0 9 * * 1", False),
        ("Friday handoff", "0 16 * * 5", True),
    ):
        routine = server.request(
            "POST",
            "/routines",
            status=201,
            json={
                "feed_id": session,
                "title": title,
                "skill": "attention-briefing",
                "prompt": "Prepare a short briefing for the sample Northwind project.",
                "cron": cron,
                "timezone": "America/Chicago",
            },
        )
        if paused:
            server.request("POST", f"/routines/{routine['routine_id']}/pause")
    server.request(
        "POST",
        f"/sessions/{session}/messages",
        status=202,
        json={
            "text": "Save the Northwind handoff report to the sample workspace.",
            "message_id": uuid4().hex,
        },
    )
    pending = server.wait(lambda: server.snapshot(session)["pending_approvals"], "sample approval")
    assert pending
    snapshot = server.snapshot(session)
    assert any("Northwind" in turn.get("text", "") for turn in snapshot["transcript"]), snapshot[
        "transcript"
    ]
    assert any("| Item |" in turn.get("text", "") for turn in snapshot["transcript"]), snapshot[
        "transcript"
    ]
    assert len(server.request("GET", "/routines")["routines"]) == 3
    assert len(server.request("GET", "/connections/catalog")["apps"]) == 5
    assert server.request("GET", "/connections")["statuses"]["gmail"] == "ACTIVE"
    (root / "ui-state.json").write_text(
        json.dumps(
            {
                "settings": {
                    "owner_name": "Alex",
                    "appearance": {"theme": "studio", "mode": "system"},
                },
            }
        )
    )
    return session


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path)
    parser.add_argument(
        "--check", action="store_true", help="Verify seed without opening a window."
    )
    args = parser.parse_args()
    if not args.check and not args.binary:
        parser.error("--binary is required when opening the preview")
    with tempfile.TemporaryDirectory(prefix="bud-review-") as work:
        root = Path(work)
        strict_from_boot(root)
        with running(root, accounts=True, preview=True) as server:
            seed(server, root)
            if args.check:
                print("Verified isolated sample chat, three routines and actionable approval.")
                return
            env = {
                "PATH": os.environ.get("PATH", ""),
                "HOME": str(root),
                "BUD_URL": str(server.client.base_url).rstrip("/"),
                "BUD_TOKEN": TOKEN,
                "BUD_UI_STATE_PATH": str(root / "ui-state.json"),
                "BUD_DESKTOP_PREVIEW": "1",
            }
            logos = ROOT / "desktop-rune" / "assets" / "review-logos"
            if logos.is_dir():
                env["BUD_PREVIEW_LOGOS"] = str(logos)
            subprocess.run([str(args.binary.resolve())], env=env, cwd=root, check=True)


if __name__ == "__main__":
    main()
