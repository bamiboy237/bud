import os
import socket
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread

with TemporaryDirectory(prefix="bud-rune-") as home:
    os.environ.update(BUD_HOME=home, BROWSER_TOOLS="false", PYDANTIC_AI_NO_BANNER="1")
    Path(home, "workspace").mkdir()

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

        server = Server(uvicorn.Config(create_app(), log_level="warning", timeout_graceful_shutdown=3))

        def shutdown_on_eof():
            sys.stdin.buffer.read()
            server.should_exit = True

        Thread(target=shutdown_on_eof, daemon=True).start()
        server.run(sockets=[listener])
