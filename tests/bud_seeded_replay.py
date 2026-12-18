"""Optional real-server approval stress replay, with no production or extra test dependencies.

Run: uv run python -m tests.bud_seeded_replay --seed 7 --seed 41 --seed 233

The seed repeats the action order and transport case. Concurrent requests use
real threads, so their internal scheduling is deliberately not forced.
"""

import argparse
import hashlib
import json
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from random import Random
from tempfile import TemporaryDirectory

import httpx

from tests.server_process import DRAFT, FILENAME
from tests.test_server import TOKEN, ServerProcess, running, strict_from_boot

DEFAULT_SEEDS = (7, 41, 233)
DESKTOP_ORIGIN = {"channel": "desktop", "client_id": "bud-rune"}


def replay(server: ServerProcess, seed: int) -> None:
    rng = Random(seed)
    before = ["snapshot", "preflight"]
    after = ["duplicate", "reconnect", "snapshot"]
    rng.shuffle(before)
    rng.shuffle(after)
    delivery = rng.choice(("race", "drop-response", "single"))
    feed = server.request("POST", "/sessions", status=201)["session_id"]
    server.request(
        "POST",
        f"/sessions/{feed}/messages",
        status=202,
        json={"text": "Save report.md with the draft text.", "message_id": f"seed-{seed}"},
    )
    approval = server.pending(feed, DRAFT)
    assert approval["tool"] == "workspace_create"
    approval_id = approval["approval_id"]
    cursor = server.snapshot(feed)["last_seq"]
    scope = server.request("GET", "/runtime")["scope"]
    assert server.client is not None
    url = server.client.base_url
    headers = {"Authorization": f"Bearer {TOKEN}", "X-Bud-Scope": scope}
    decision = {"approved": True, "remember": False, "origin": DESKTOP_ORIGIN}
    path = f"/sessions/{feed}/approvals/{approval_id}"

    def client() -> httpx.Client:
        return httpx.Client(base_url=url, headers=headers, trust_env=False, timeout=10)

    def approve(*, drop_response: bool = False) -> bool | None:
        with client() as conn:
            if drop_response:
                with conn.stream("POST", path, json=decision) as reply:
                    reply.raise_for_status()
                    # The server accepted the request, but this client forgot its reply body.
                    return None
            response = conn.post(path, json=decision)
            response.raise_for_status()
            return response.json()["applied"]

    def snapshot(*, pending: bool) -> None:
        with client() as conn:
            response = conn.get(f"/sessions/{feed}")
            response.raise_for_status()
            visible = {a["approval_id"] for a in response.json()["pending_approvals"]}
            assert (approval_id in visible) is pending, (feed, seed, visible)

    def reconnect() -> None:
        with (
            client() as conn,
            conn.stream(
                "GET",
                f"/sessions/{feed}/events",
                headers={"Accept": "text/event-stream", "Last-Event-ID": str(cursor)},
            ) as stream,
        ):
            stream.raise_for_status()
            for line in stream.iter_lines():
                if line.startswith("data:"):
                    event = json.loads(line.removeprefix("data:"))
                    if event["type"] == "approval.resolved":
                        assert event["seq"] > cursor
                        assert event["data"] == {"approval_id": approval_id, "approved": True}
                        break
            else:
                raise AssertionError("Reconnect did not replay the settled decision.")
        snapshot(pending=False)

    print(f"seed={seed} before={before} decision={delivery} after={after}", flush=True)
    for action in before:
        if action == "snapshot":
            snapshot(pending=True)
        else:
            assert not (server.data / "workspace" / FILENAME).exists()
    if delivery == "race":
        with ThreadPoolExecutor(max_workers=2) as pool:
            first, second = pool.submit(approve), pool.submit(approve)
            outcomes = first.result(), second.result()
            assert outcomes.count(True) == outcomes.count(False) == 1, outcomes
    elif delivery == "drop-response":
        approve(drop_response=True)
    else:
        assert approve() is True
    for action in after:
        if action == "duplicate":
            assert approve() is False
        elif action == "reconnect":
            reconnect()
        else:
            snapshot(pending=False)

    final = server.settled(feed)
    child = next(t["session_id"] for t in final["tasks"] if t["task_id"] == approval["task_id"])
    receipts = [
        receipt
        for turn in server.snapshot(child)["transcript"]
        for receipt in turn["approval_receipts"] or []
        if receipt["approval_id"] == approval_id
    ]
    assert len(receipts) == 1 and receipts[0]["status"] == "confirmed", receipts
    granted = [e for e in server.events("approval.granted") if e["approval_id"] == approval_id]
    assert len(granted) == 1 and granted[0]["origin"] == DESKTOP_ORIGIN
    assert (
        len([e for e in server.events("approval.resolved") if e["approval_id"] == approval_id]) == 1
    )
    claim = hashlib.sha256(approval_id.encode()).hexdigest()
    assert len([row for row in server.claims() if row["claim"] == claim]) == 1
    target = server.data / "workspace" / FILENAME
    assert target.read_text() == DRAFT
    saved = target.stat()
    assert approve() is False
    assert target.stat().st_mtime_ns == saved.st_mtime_ns
    # Each model trial gets a fresh session. This one fixture filename is shared
    # only within the temporary test server, so clear it between trials.
    target.unlink()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seed", type=int, action="append", dest="seeds")
    args = parser.parse_args()
    with TemporaryDirectory(prefix="bud-approval-replay-") as temporary:
        root = Path(temporary)
        strict_from_boot(root)
        with running(root) as server:
            for seed in args.seeds or DEFAULT_SEEDS:
                replay(server, seed)
    print("Replay passed: one claim, one feed notification, one confirmed receipt per approval.")


if __name__ == "__main__":
    main()
