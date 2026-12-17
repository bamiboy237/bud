"""Exercise the embedded Rune launcher through its actual subprocess entry point."""

import json
import os
import select
import subprocess
import sys
from contextlib import contextmanager
from pathlib import Path
from urllib.request import Request, urlopen

LAUNCHER = Path(__file__).parents[1] / "desktop-rune" / "src" / "local_server.py"
TOKEN = "ac26167f326e46efab5d39109dac7d6b08020b3e2f7747d7be5672b20a35df20"


@contextmanager
def launch_rune(home: Path, *, isolated: bool = False):
    with subprocess.Popen(
        [sys.executable, "-c", LAUNCHER.read_text()],
        cwd=home,
        env={
            "HOME": str(home),
            "OWNER_TOKEN": TOKEN,
            "BUD_RUNE_DEV": "1" if isolated else "",
            "PYTHONDONTWRITEBYTECODE": "1",
            "PATH": os.environ["PATH"],
        },
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    ) as proc:
        assert proc.stdout is not None and proc.stdin is not None
        try:
            assert select.select([proc.stdout], [], [], 30)[0], "Rune launcher did not start"
            marker = proc.stdout.readline()
            assert marker.startswith("BUD_PORT="), marker
            port = int(marker.split("=", 1)[1])
            assert port != 8420
            yield port
        finally:
            proc.stdin.close()
            try:
                proc.wait(timeout=12)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=5)
            assert proc.stderr is not None
            assert proc.returncode == 0, proc.stderr.read()


def get_onboarding(port: int) -> dict:
    req = Request(
        f"http://127.0.0.1:{port}/onboarding",
        headers={"Authorization": f"Bearer {TOKEN}"},
    )
    with urlopen(req, timeout=10) as response:
        return json.load(response)


def test_rune_local_launch_persists_private_state_but_never_reads_cli_home(tmp_path):
    cli = tmp_path / ".bud"
    cli.mkdir()
    untouched = cli / "config.env"
    untouched.write_text("DEEPSEEK_API_KEY=never-read-this-cli-key")
    with launch_rune(tmp_path) as port:
        initial = get_onboarding(port)
        assert initial["needs_onboarding"]
        assert initial["keys"]["DEEPSEEK_API_KEY"]["configured"] is False
        desktop = Path(initial["config_path"])
        assert desktop.parent.is_relative_to(tmp_path)
        assert desktop.parent != cli
        assert desktop.parent.stat().st_mode & 0o777 == 0o700
        desktop.write_text("EXA_API_KEY=fake-key-persisted-for-offline-test")
        duplicate = subprocess.run(
            [sys.executable, "-c", LAUNCHER.read_text()],
            cwd=tmp_path,
            env={
                "HOME": str(tmp_path),
                "OWNER_TOKEN": TOKEN,
                "BUD_RUNE_DEV": "",
                "PYTHONDONTWRITEBYTECODE": "1",
                "PATH": os.environ["PATH"],
            },
            capture_output=True,
            text=True,
            timeout=15,
            check=False,
        )
        assert duplicate.returncode == 1
        assert duplicate.stdout.strip() == "BUD_ERROR=already_running"
    with launch_rune(tmp_path, isolated=True) as port:
        isolated = get_onboarding(port)
        assert isolated["config_path"] != str(desktop)
        assert isolated["keys"]["EXA_API_KEY"]["configured"] is False
    assert not Path(isolated["config_path"]).parent.exists()
    with launch_rune(tmp_path) as port:
        relaunched = get_onboarding(port)
        assert relaunched["config_path"] == str(desktop)
        assert relaunched["keys"]["EXA_API_KEY"]["configured"] is True
        assert "fake-key" not in str(relaunched)
    assert untouched.read_text() == "DEEPSEEK_API_KEY=never-read-this-cli-key"
