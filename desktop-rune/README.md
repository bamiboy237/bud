# Bud for Rune

The macOS client uses Rune’s Metal renderer and Bud’s authenticated HTTP and event-stream endpoints.

## Run on macOS

From `desktop-rune/` with Rust 1.99.1 installed:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR=/tmp/bud-cargo-target-rune
cargo run --locked
```

With no `BUD_URL`, the client starts Bud on a free loopback port. It creates a temporary workspace and removes it when the client closes. The launcher uses the checkout’s `.venv/bin/python` or `python3`. Set `BUD_PYTHON` to an absolute path to a Python environment with Bud’s dependencies if needed.

For an existing isolated backend, set `BUD_URL` and `BUD_TOKEN` before launch. Use HTTPS for remote servers.

Use Command–1 for Home, Command–2 for Chat, Command–3 for Routines, and Command–comma for Settings. In the composer, Return sends the message and Shift–Return adds a line.

## Screenshots

Use Rune’s GPU renderer, or its software renderer on a machine without a GPU adapter.

```sh
cargo run --locked -- --scene home --snap /tmp/rune_home.png
cargo run --locked -- --snap-cpu home /tmp/rune_home.png
```

The screenshot scenes `home`, `chat`, and `settings` use sample data.
