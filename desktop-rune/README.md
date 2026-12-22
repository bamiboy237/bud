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

With no `BUD_URL`, the client starts Bud on a free loopback port. It stores the desktop’s accounts and workspace in `~/Library/Application Support/Bud/Rune` (Linux: `~/.local/state/bud-rune`). This does not read or migrate `~/.bud`. For a fresh, temporary session, launch with `BUD_RUNE_DEV=1` or use `scripts/dev-stack` for an isolated external server. The launcher uses the checkout’s `.venv/bin/python` or `python3`. Set `BUD_PYTHON` to an absolute path to a Python environment with Bud’s dependencies if needed.

For an existing isolated backend, set `BUD_URL` and `BUD_TOKEN` before launch. Use HTTPS for remote servers.

In the composer, Return sends the message and Shift–Return adds a line.


Review an unconfirmed routine delivery before resuming. **Confirm delivery** records that it arrived. **Skip and resume** cancels unresolved runs without retrying them. Ordinary paused routines have a separate **Resume** action.

Photo sharing is manual. File recovery tools prepare a draft for review. Browser controls require a connected tab and private takeover. They do not control the entire Mac.

## Offline checks

With Rust dependencies cached and the repository’s Python test dependencies installed, run from `desktop-rune/`:

```sh
cargo fmt --check
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline
../.venv/bin/python test_offline.py
```

The last command runs the ignored integration test against a temporary Bud server with an offline model and strict approvals. It uses an ephemeral loopback port and removes the workspace after the test.

## Replay an approval stress run

```sh
BUD_REPLAY_SEED=117 .venv/bin/python desktop-rune/test_offline.py
```

Run from the repository root with Cargo on PATH. The seed drives real Rune focus and pointer input (window sizing, shortcuts, settings, reopen/reattach SSE) against an isolated Python process. It queues a duplicate approval click and holds the real workspace action at its commit boundary. The review must leave the interface before completion, the backend must record one grant, and the UI must not fake a receipt. With no seed set, the script runs seeds 17, 117 and 1024. No live model, account, or paid service is contacted.

## Screenshots

Use Rune’s GPU renderer, or its software renderer on a machine without a GPU adapter.

```sh
cargo run --locked -- --scene home --scale 2 --snap /tmp/rune_home.png
cargo run --locked -- --snap-cpu home /tmp/rune_home.png
```

Scenes use sample data. The live review sequence has isolated fixtures: `review-working`, `review-evidence`, `review-awaiting-approval`, `review-executing`, and `review-receipt`. These do not call providers or perform real actions. Try `home`, `home-dark`, `chat`, `chat-code`, `chat-active`, `question`, `guide`, `calendar`, `browser`, `routines`, `routine-review`, `routine-form`, `settings-appearance`, `onboarding` or `palette`. For sign-in, use `onboarding`, `onboarding-providers`, `onboarding-key`, `onboarding-waiting`, `onboarding-connecting`, `onboarding-retry`, or `onboarding-accounts`. The software renderer saves 2240 × 1560 PNGs by default. Append `--wide` after the output path for a 1440 × 1024 reference-size render, or append `--compact` to check a 720 × 510 window at 2×.

## Native UI stress snapshots

In debug builds, switch the real screenshot entry point between demo and adversarial fixture data, without a server:

```sh
cargo run --locked -- --audit-cpu review-awaiting-approval /tmp/review-worst.png worst --compact
cargo run --locked -- --audit-cpu home /tmp/home-empty.png empty --compact
cargo run --locked -- --audit-cpu routines /tmp/routines-empty.png empty
```

Profiles: `demo`, `worst` (long, multilingual text and addresses), and `empty`. Omit `--compact` for the standard window. These flags never connect to a live account or change persisted settings.

## Motion checks

Review, execution, and receipt share a native anchor. Ordinary reviewed emails
use one explicit Send. A high-risk confirmation takes 600 ms; Reduce Motion removes the fill and movement, not the confirmation time.

The following debug-build commands capture continuous CPU-rendered frames from
one Rune runtime, using local sample data and Rune pointer/keyboard events.
No account or server is needed.

```sh
cargo run --locked -- --demo-motion /tmp/bud-review-motion
cargo run --locked -- --demo-app-motion /tmp/bud-app-motion
```

Each directory contains raw RGBA frames and a `capture.json` manifest with frame
size, rate, and timed checkpoints. Encode the frames with those dimensions and
rate, for example `ffmpeg -f rawvideo -pixel_format rgba -video_size 750x632
-framerate 24 -i frames.rgba -c:v libx264 -pix_fmt yuv420p review.mp4`.

## Motion icons

Open the spark icon in the Component Gallery, or launch the `gallery-icons`
fixture. Search by icon name or use, choose an icon, and replay at 1× or 0.5×.
Only the selected icon animates. Reduce Motion keeps the glyphs still.
The catalog is local and does not execute the source gallery's JavaScript.

To rebuild the supplied pose data from its original archive:

```sh
python3 scripts/import-icon-motion.py "/path/to/Icons in motion (Copy).zip"
```

Generate the slow native gallery and production controls walkthrough:

```sh
cargo run --locked -- --demo-icon-motion /tmp/bud-icons-demo
ffmpeg -f rawvideo -pixel_format rgba -video_size 960x600 -framerate 24 \
  -i /tmp/bud-icons-demo/frames.rgba -c:v libx264 -pix_fmt yuv420p \
  -movflags +faststart /tmp/bud-icons-demo.mp4
```

## First-run motion check

Run `cargo run --locked -- --demo-setup-motion /tmp/bud-setup-demo` to capture the
native setup flow using local sign-in states. It does not open a browser or use a
real key. Encode its 840 × 540 RGBA frames at 24 frames per second. Setup shares
Bud’s light and dark workspace palette and skips the animated transitions when
Reduce Motion is on.
