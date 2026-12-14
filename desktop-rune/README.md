# Bud for Rune

The macOS client uses Rune’s Metal renderer and Bud’s authenticated HTTP and event-stream endpoints.

## Run on macOS

From `desktop-rune/` with Rust 1.99.1 installed:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_HOME=/tmp/bud-rune-cargo
export CARGO_TARGET_DIR=/tmp/bud-cargo-target-rune
cargo run --locked
```

With no `BUD_URL`, the client starts Bud on a free loopback port. It creates a temporary workspace and removes it when the client closes. The launcher uses the checkout’s `.venv/bin/python` or `python3`. Set `BUD_PYTHON` to an absolute path to a Python environment with Bud’s dependencies if needed.

For an existing isolated backend, set `BUD_URL` and `BUD_TOKEN` before launch. Use HTTPS for remote servers.

Use Command–1 for Home, Command–2 for Chat, Command–3 for Routines, and Command–comma for Settings. Command–K opens the command palette. In the composer, Return sends the message and Shift–Return adds a line.

## Agent questions

Bud’s `ask_user` tool can compose a native question from plain-text context, choice rows, and an
editable answer field. Each question has a unique `header`, a `question`, optional `context`, and
either two to six `options` or a free-text answer. Set `multi_select` when several options may apply.
Chat renders the question from the authenticated session snapshot. Unsupported or malformed question
data renders as read-only text, not controls. Answer submits to the pending question in that
conversation; it cannot approve an action. No model-provided HTML, code, or action handlers run.

## Screenshots

Use Rune’s GPU renderer, or its software renderer on a machine without a GPU adapter.

```sh
cargo run --locked -- --scene home --scale 2 --snap /tmp/rune_home.png
cargo run --locked -- --snap-cpu home /tmp/rune_home.png
```

The `home`, `chat`, `question`, `settings-general`, `settings-appearance`, and `palette` scenes use sample data. The software renderer draws at 2× by default and saves 2240 × 1560 PNGs.
