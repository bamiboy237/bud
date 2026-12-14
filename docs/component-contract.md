# Component and Interaction Contract

This reference specifies Bud's generative UI schema, lifecycle model, typed interaction contract, authorization boundaries, design tokens, and missing backend integrations.

## Architecture Overview

Bud separates model content, component validation, visual styling, and consequential execution across clear trust boundaries:

```text
Agent (present_ui / ask_user / tools)
  -> Python validation (src/bud/harness/ui_catalog.py)
  -> Session projection (src/bud/core/projection.py)
  -> HTTP / SSE snapshot (src/bud/core/server.py)
  -> Rust schema validation (desktop-rune/src/schema.rs)
  -> Tokenized Rune renderer (desktop-rune/src/components.rs + theme.rs)
  -> Typed actions (desktop-rune/src/actions.rs)
  -> Guarded FastAPI endpoints
```

Models declare *what* information to display. Both Python (`ui_catalog.py`) and Rust (`schema.rs`) independently reject invalid bounds, unsafe paths, duplicate identifiers, and unrecognized node types. Malformed or oversized surfaces fall back to a read-only unsupported notice in `desktop-rune/src/components.rs`.

## Schema v2 and Work Lifecycle

`SCHEMA_VERSION` is `2` in both `src/bud/harness/ui_catalog.py` and `desktop-rune/src/schema.rs`.

### Structural Bounds

Every generated surface must stay within these limits:

| Limit | Value | Purpose |
|---|---:|---|
| `MAX_DEPTH` | 4 | Caps nested container trees |
| `MAX_NODES` | 64 | Caps total rendered elements per surface |
| `MAX_CHILDREN` | 24 | Caps child count per stack or card |
| `MAX_ROWS` | 100 | Caps rows in tables, breakdowns, and diffs |
| `MAX_SERIES` | 12 | Caps chart bars |
| `MAX_COLS` | 8 | Caps table columns |

### Persistent Work-Item Metadata

`SurfacePayload` (`ui_catalog.py`) and `SurfaceCard` (`projection.py`) carry persistent work-item state across turns, restarts, and view transitions between Chat and Home:

| Field | Type | Purpose |
|---|---|---|
| `schema_version` | integer | Defaults to `2` |
| `surface_id` | string | Stable surface identity across in-place updates |
| `surface` | `"chat"` or `"home"` | Target presentation surface |
| `title` | string | Visible work-item title |
| `status` | `LifecycleState` | Current work lifecycle state |
| `task_id` | integer or null | Linked background or queued task identifier |
| `approval_id` | string or null | Linked pending approval identifier |
| `summary` | string or null | Concise progress or outcome summary |
| `error` | string or null | Recoverable or terminal error message |
| `progress` | number (`0.0..=1.0`) or null | Normalized completion fraction |
| `updated_at` | string or null | Timestamp of the last update |
| `created_seq` | integer | Sequence number when the surface first appeared |
| `revision` | integer | Incremented monotonically on in-place updates |
| `seq` | integer | Latest ledger sequence number |

### Eight-State Lifecycle (`LifecycleState`)

Both Python and Rust enforce eight canonical states and normalize legacy v1 aliases:

| Canonical State | Legacy Alias | Badge Label | Meaning |
|---|---|---|---|
| `preparing` | | `Preparing` | Gathering context before active work |
| `working` | `active` | `Working` | Running or executing in place |
| `awaiting_input` | `needs_you` | `Needs input` | Waiting for a user choice or answer |
| `awaiting_approval` | | `Needs approval` | Blocked on explicit approval |
| `completed` | `done` | `Completed` | Finished cleanly |
| `interrupted` | | `Interrupted` | Paused mid-run or lost connection |
| `failed` | | `Failed` | Stopped with an error |
| `cancelled` | | `Cancelled` | Cancelled by user or system |

During event extraction (`extract_surfaces` in `src/bud/harness/ui_catalog.py`), unfinished surfaces (`preparing` or `working`) transition automatically to `failed` or `cancelled` when the run emits `run.failed` or `run.cancelled`.

## Supported `UiNode` Primitives (16 Total)

### Layout and Data Display

- `stack`: Horizontal (`horizontal`) or vertical (`vertical`) container with spacing `sm`, `md`, or `lg`.
- `card`: Titled surface group with optional `subtitle`, `tone`, and children.
- `badge`: Compact status label with semantic `tone` (`neutral`, `accent`, `good`, `warn`, `error`).
- `metric`: Numeric KPI with `label`, `value`, optional `delta`, and optional `tone`.
- `breakdown`: Key-value summary rows with optional numeric `total`.
- `table`: Tabular view capped at `MAX_COLS` columns and `MAX_ROWS` rows.
- `bar_chart`: Normalized horizontal or vertical bar series capped at `MAX_SERIES`.
- `diff`: Structured before-and-after change comparison rows (`label`, `before`, `after`).
- `markdown`: Formatted prose rendered through `desktop-rune/src/chat.rs`.
- `artifact`: Workspace-relative code or document preview with syntax highlighting, line numbers, `Open`, `Reveal`, and `Copy path` actions.

### Personal-Assistant Primitives

- `choice_list`: Single-select or multi-select option list for preferences, schedules, and candidate contacts (`kind`, `title`, `subtitle`, `detail`, `disabled`, `selected`, `allow_skip`).
- `file_list`: Safe workspace-relative file and folder collection supporting `open` (`POST /workspace/open`), `reveal` (`POST /workspace/reveal`), and copy path.
- `event_list`: Calendar agenda and availability slots with date tile, time window, location, attendees, summary, and availability status (`confirmed`, `tentative`, `free`, `busy`).
- `photo_collection`: Workspace photo grid or side-by-side `compare` view with selectable candidates, metadata tags, `Open`, and `Reveal`.
- `status_notice`: Lifecycle progress, interruption, and recoverable error card with optional `Retry / Resume` action (`RetryPrompt`).
- `receipt`: Immutable approval decision summary with timestamp, outcome, and `Undo always-allow` button when `reversible_grant_tool` is present (`DELETE /grants/{tool}`).

### Unsafe Path Rejection

Both `src/bud/harness/ui_catalog.py` (`_safe_rel_path`) and `desktop-rune/src/schema.rs` (`safe_rel_path`) reject paths that are empty, exceed 512 characters, start with `/`, `~`, or `\`, contain `..` or `:` segments, contain backslashes, or include hidden segments (`.` prefix).

## Typed Interaction Contract (`ComponentAction`)

Models never supply callbacks, shell strings, or raw API URLs. Interactive widgets in `desktop-rune` emit typed `ComponentAction` variants (`desktop-rune/src/actions.rs`) handled centrally by `actions::dispatch`.

### Authorization Boundary Separation

Bud separates four distinct user-intent flows:

1. **Answering a question**:
   - Action: `SubmitQuestion`
   - Guard: `answer_path` verifies active `s.session`, valid `approval_id`, and `tool == "ask_user"`.
   - Endpoint: `POST sessions/{session}/approvals/{id}/answer`
2. **Granting capability access**:
   - Actions: `CheckAccess`, `CancelAccess`
   - Endpoints: `POST setup/{capability}/check`, `POST setup/{capability}/cancel`
3. **Authorizing or revising an external action**:
   - Actions: `ApproveAction`, `DeclineAction`, `ReviseAction`
   - Guard: `approval_path` verifies active `s.session`, valid `approval_id`, and pending match.
   - Endpoints: `POST sessions/{session}/approvals/{id}`, `POST sessions/{session}/approvals/{id}/revise`
4. **Revoking a standing permission**:
   - Action: `RevokeGrant`
   - Endpoint: `DELETE grants/{tool}`

### Workspace File Actions

- Actions: `OpenWorkspaceFile`, `RevealInFinder`
- Guard: `safe_rel_path` in Rust plus `resolve_workspace_entry` in `src/bud/workspace.py` (refuses symlink traversal, hidden files, credentials, and escapes outside workspace).
- Endpoints: `POST /workspace/open`, `POST /workspace/reveal` (`src/bud/core/server.py`, backed by `src/bud/apps.py`).
- Authentication and authorization: Both routes require `require_current_binding()`. Opening files also requires `apps_available()` and allows only extensions listed in `DOCUMENT_TYPES`.

### Task Controls vs. Queue Controls

| Scope | `ComponentAction` Variant | Route | Effect |
|---|---|---|---|
| Background work item | `CancelTask` | `POST sessions/{session}/background/{item_id}/cancel` | Cancels one tracked background item |
| Conversation queue | `PauseQueue` | `POST sessions/{session}/queue/pause` | Pauses queued follow-up prompts |
| Conversation queue | `ResumeQueue` | `POST sessions/{session}/queue/resume` | Resumes queued follow-up prompts |
| Active session turn | `StopSession` | `POST sessions/{session}/stop` | Stops the current generation |

### Local UI State Persistence

Home triage state (`home_selected`, `snoozed`, `dismissed`, `show_snoozed`, `last_dismissed`) is persisted locally by `desktop-rune/src/state.rs` via `BUD_UI_STATE_PATH` or `$HOME/.cache/bud-rune/ui-state.json`. Reversible triage actions route through `SnoozeItem`, `RestoreItem`, `DismissItem`, and `UndoDismiss`.

## Stitch Design Token Surface (`desktop-rune/src/theme.rs`)

Visual styling reads exclusively from semantic tokens in `Theme` so Stitch design updates require token and renderer edits without rewriting schema or action logic:

- `SpaceTokens` (`xs`, `sm`, `md`, `lg`, `xl`, `xxl`)
- `RadiusTokens` (`sm`, `md`, `lg`, `card`, `pill`)
- `IconTokens` (`sm`, `md`, `stroke`)
- `ElevationTokens` (`card_y`, `card_blur`, `card_shadow`, `floating_y`, `floating_blur`, `floating_shadow`)
- `InteractionTokens` (`hover`, `press`, `focus_ring`)
- Semantic roles: `canvas`, `canvas_border`, `rail`, `rail_icon`, `card`, `card_border`, `tint_header`, `composer`, `composer_border`, `well`, `code`, `code_border`, `floating`, `ink`, `secondary`, `muted`, `accent`, `good`, `warn`, `error`, `rose`
- Modes and motion: `dark`, `reduced_motion`, `lifecycle_color()`, and `lifecycle_label()`

## Capability Inventory and Missing Integrations

### Implemented in This Architecture

- Shared schema v2 contract (`ui_catalog.py` and `schema.rs`) with 16 primitives and 8 lifecycle states
- Surface persistence across session turns (`projection.py`), restarts, and Home triage UI state (`state.rs`)
- Workspace-contained `POST /workspace/open` and `POST /workspace/reveal` endpoints
- Native question (`questions.rs`), editable email draft (`cards.rs`), approval receipt (`receipt_card`), access setup (`permission_card`), and task bar (`task_bar`) components routed through `actions::dispatch`
- Deterministic two-mode component gallery (`gallery.rs`) covering primitive scenarios and the full lifecycle state matrix in light and dark appearance

### Missing Backend Integrations (Not Fabricated)

1. **Apple Photos library integration**: `photo_collection` works only with workspace-relative image files. No backend connector reads Apple Photos albums or PhotoKit metadata yet.
2. **Live Contacts directory lookup**: `choice_list` supports contextual contact disambiguation candidates provided by the agent turn, but no live Apple Contacts or Google Contacts directory tool exists yet.
3. **Server-synced UI surface dismissal and snooze state**: `snoozed`, `dismissed`, `home_selected`, and `last_dismissed` persist locally in `desktop-rune/src/state.rs` (`ui-state.json`). Multi-device server synchronization for dismissed or snoozed surfaces is not implemented yet.

## Verification Commands

Run deterministic gallery renders (2x Retina offscreen PNGs):

```sh
cargo build --manifest-path desktop-rune/Cargo.toml --offline --locked
/tmp/bud-cargo-target-rune/debug/bud-rune --snap-cpu gallery-light /tmp/gallery_light.png
/tmp/bud-cargo-target-rune/debug/bud-rune --snap-cpu gallery /tmp/gallery_dark.png
/tmp/bud-cargo-target-rune/debug/bud-rune --snap-cpu gallery-states-light /tmp/gallery_states_light.png
/tmp/bud-cargo-target-rune/debug/bud-rune --snap-cpu gallery-states-dark /tmp/gallery_states_dark.png
```

Run Python and Rust quality checks:

```sh
uv run ruff check src tests
uv run ruff format --check src tests
uv run ty check
uv run pytest
cargo fmt --manifest-path desktop-rune/Cargo.toml --check
cargo clippy --manifest-path desktop-rune/Cargo.toml --offline --locked --all-targets -- -D warnings
cargo test --manifest-path desktop-rune/Cargo.toml --offline --locked
```
