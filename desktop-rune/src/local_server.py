import fcntl
import os
import socket
import sys
from contextlib import nullcontext
from pathlib import Path
from tempfile import TemporaryDirectory, gettempdir
from threading import Thread


def runtime_home(isolated):
    if isolated:
        return TemporaryDirectory(prefix="bud-rune-", dir=os.path.realpath(gettempdir()))
    # Do not import or migrate the CLI/server's ~/.bud account.
    user_home = Path.home()
    if sys.platform == "darwin":
        return nullcontext(user_home / "Library" / "Application Support" / "Bud" / "Rune")
    return nullcontext(user_home / ".local" / "state" / "bud-rune")


with runtime_home(os.environ.get("BUD_RUNE_DEV") == "1") as runtime:
    home = Path(runtime)
    home.mkdir(parents=True, exist_ok=True, mode=0o700)
    if home.is_symlink() or home.stat().st_uid != os.getuid():
        raise RuntimeError("Local Bud requires a private runtime directory.")
    home.chmod(0o700)
    runtime_lock = (home / ".desktop.lock").open("a")
    try:
        fcntl.flock(runtime_lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        print("BUD_ERROR=already_running", flush=True)
        raise SystemExit(1) from None
    os.environ.update(BUD_HOME=str(home), BROWSER_TOOLS="false", PYDANTIC_AI_NO_BANNER="1")
    Path(home, "workspace").mkdir(exist_ok=True, mode=0o700)

    import uvicorn

    from bud.core.server import create_app

    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
        if port == 8420:
            raise RuntimeError("Unexpected port allocation")
        os.environ["BUD_PORT"] = str(port)

        class Server(uvicorn.Server):
            async def startup(self, sockets=None):
                await super().startup(sockets)
                if self.started:
                    print(f"BUD_PORT={port}", flush=True)

        server = Server(
            uvicorn.Config(create_app(), log_level="warning", timeout_graceful_shutdown=3)
        )

        def shutdown_on_eof():
            sys.stdin.buffer.read()
            server.should_exit = True

        Thread(target=shutdown_on_eof, daemon=True).start()
        server.run(sockets=[listener])
