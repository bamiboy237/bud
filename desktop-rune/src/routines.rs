use reqwest::Method;
use rune::{El, Key, Tx, col, row};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    review_motion,
    state::{State, items, string},
    theme::{
        BODY, LABEL, META, Theme, WORKSPACE_TOP, action, button, card, catalog_ghost_icon,
        catalog_icon, inline, input, label, paragraph, space, toggle,
    },
};

const FIELDS: [&str; 9] = [
    "routine-title",
    "routine-prompt",
    "routine-cron",
    "routine-timezone",
    "routine-skill",
    "routine-repeat",
    "routine-time",
    "routine-day",
    "routine-source-id",
];
const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const ADVANCED: &str = "routine-advanced";
const CREATE_SCOPE: &str = "routine-create";
const ROUTINE_COLUMN_WIDTH: f32 = 488.0;

fn system_zone() -> String {
    // Use the local machine's IANA zone (not an offset that would go stale with DST).
    iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".to_owned())
}

pub fn start_form(s: &mut State) {
    s.form_open = true;
    s.settings_errors.remove(CREATE_SCOPE);
    // Keep the same creation identity across a lost response and retry.
    s.fields
        .entry(FIELDS[8].to_owned())
        .or_insert_with(|| rune::TextEdit::new(Uuid::new_v4().simple().to_string()));
    s.fields
        .entry(FIELDS[3].to_owned())
        .or_insert_with(|| rune::TextEdit::new(system_zone()));
    for (key, value) in [
        (FIELDS[4], "research"),
        (FIELDS[5], "Weekdays"),
        (FIELDS[6], "09:00"),
        (FIELDS[7], "Mon"),
    ] {
        s.fields
            .entry(key.to_owned())
            .or_insert_with(|| rune::TextEdit::new(value));
    }
}

fn schedule(s: &State) -> Option<String> {
    let day = match s.field(FIELDS[5]) {
        "Daily" => "*".into(),
        "Weekdays" => "1-5".into(),
        "Weekly" => (DAYS.iter().position(|d| *d == s.field(FIELDS[7]))? + 1).to_string(),
        "Custom" => {
            let fields: Vec<_> = s.field(FIELDS[2]).split_whitespace().collect();
            return (fields.len() == 5 && s.field(FIELDS[2]).chars().count() <= 120)
                .then(|| fields.join(" "));
        }
        _ => return None,
    };
    let time = chrono::NaiveTime::parse_from_str(s.field(FIELDS[6]), "%H:%M").ok()?;
    Some(format!("{} * * {day}", time.format("%-M %-H")))
}

fn form_composing(s: &State) -> bool {
    FIELDS.iter().any(|key| s.field_is_composing(key))
}

fn creation_request(s: &State) -> Option<Value> {
    if !s.form_open || s.busy || form_composing(s) {
        return None;
    }
    // These are the same limits as the server's NewRoutine schema. The
    // backend remains the authority for cron syntax, timezone and skill names.
    let bounded = |value: &str, max| !value.is_empty() && value.chars().count() <= max;
    for (value, max) in [
        (s.primary_session.as_str(), 128),
        (s.field(FIELDS[0]), 120),
        (s.field(FIELDS[1]), 10_000),
        (s.field(FIELDS[3]), 128),
        (s.field(FIELDS[4]), 64),
        (s.field(FIELDS[8]), 128),
    ] {
        if !bounded(value, max) {
            return None;
        }
    }
    Some(json!({
        "feed_id": s.primary_session,
        "title": s.field(FIELDS[0]),
        "prompt": s.field(FIELDS[1]),
        "cron": schedule(s)?,
        "timezone": s.field(FIELDS[3]),
        "skill": s.field(FIELDS[4]),
        "source_id": s.field(FIELDS[8]),
    }))
}

fn choices(s: &State, key: &'static str, options: &[&'static str], t: Theme) -> El {
    row()
        .gap(3.0)
        .padding(3.0)
        .radius(11.0)
        .fill(t.fill)
        .children(options.iter().map(|&option| {
            let active = s.field(key) == option;
            action(option, t)
                .role("radio")
                .press_on_return()
                .checked(active)
                .a11y_selected(active)
                .disabled(s.busy)
                .px(11.0)
                .h(30.0)
                .radius(8.0)
                .center()
                .fill(if active {
                    t.card
                } else {
                    rune::Color::TRANSPARENT
                })
                .child(label(
                    option,
                    LABEL,
                    if active { t.ink } else { t.secondary },
                ))
                .on_press(move |s: &mut State| {
                    s.fields.insert(key.to_owned(), rune::TextEdit::new(option));
                })
        }))
}

const DETAIL: &str = "routine-detail";

fn unresolved(run: &Value) -> bool {
    run["execution_status"] == "needs_review" || run["delivery_status"] == "needs_review"
}

fn runs(routine: &Value) -> impl Iterator<Item = &Value> {
    let mut seen = std::collections::HashSet::new();
    [&routine["active_occurrence"], &routine["latest_occurrence"]]
        .into_iter()
        .chain(items(&routine["recent_occurrences"]))
        .filter(move |run| run.is_object() && seen.insert(string(run, "occurrence_id")))
}

pub fn needs_review(routine: &Value) -> bool {
    routine["pause_reason"] == "uncertain" || runs(routine).any(unresolved)
}

pub fn open(s: &mut State, id: &str) {
    s.navigate(crate::state::Page::Routines);
    s.form_open = false;
    s.docs.insert(
        DETAIL,
        json!({"id":id,"generation":Uuid::new_v4().simple().to_string()}),
    );
}

pub(crate) fn dismiss_confirmation_on_leave(s: &mut State) {
    if let Some(detail) = s.docs.get_mut(DETAIL) {
        detail["confirm_resume"] = Value::Null;
        // An already-open report can remain visible; a late request from the
        // previous visit cannot reopen it.
        detail["generation"] = json!(Uuid::new_v4().simple().to_string());
    }
}

fn time(raw: &str) -> Option<String> {
    chrono::DateTime::parse_from_rfc3339(raw).ok().map(|dt| {
        dt.with_timezone(&chrono::Local)
            .format("%a, %b %-d at %H:%M")
            .to_string()
    })
}

fn run_status(run: &Value) -> &'static str {
    match (
        string(run, "execution_status"),
        string(run, "delivery_status"),
    ) {
        ("needs_review", _) => "Run needs review",
        (_, "needs_review") => "Delivery unconfirmed",
        ("awaiting_approval", _) => "Waiting for approval",
        ("queued", _) => "Queued",
        ("pending", _) => "Starting",
        ("running", _) => "Running",
        ("failed", _) => "Run failed",
        ("cancelled", _) => "Cancelled",
        ("skipped", _) => "Skipped",
        (_, "failed") => "Delivery failed",
        (_, "confirmed") => "Delivery confirmed",
        ("quiet", _) | (_, "quiet") => "No updates",
        (_, "pending" | "claimed" | "dispatched") => "Delivery pending",
        ("completed", _) => "Completed",
        _ => "Status unavailable",
    }
}

fn summary(routine: &Value) -> String {
    if let Some(run) = runs(routine).find(|run| unresolved(run)) {
        return run_status(run).into();
    }
    if needs_review(routine) {
        return "Paused for review".into();
    }
    if routine["active_occurrence"].is_object() {
        return run_status(&routine["active_occurrence"]).into();
    }
    if routine["status"] == "paused" {
        return match string(routine, "pause_reason") {
            "repeated_failures" => "Paused after repeated failures",
            "stopped" => "Stopped",
            _ => "Paused",
        }
        .into();
    }
    let next = chrono::DateTime::parse_from_rfc3339(string(routine, "next_run_at"))
        .ok()
        .map(|when| {
            format!(
                "Next {}",
                when.with_timezone(&chrono::Local).format("%b %-d")
            )
        })
        .unwrap_or_else(|| "No next run scheduled".into());
    let latest = &routine["latest_occurrence"];
    if latest["execution_status"] == "failed" || latest["delivery_status"] == "failed" {
        return format!("{}. {}", run_status(latest), next);
    }
    next
}

fn schedule_label(routine: &Value, detail: bool, local_zone: &str) -> String {
    let schedule = cadence(string(routine, "cron"));
    let zone = string(routine, "timezone").trim();
    if !zone.is_empty() && (detail || zone != local_zone) {
        format!("{schedule} ({zone})")
    } else {
        schedule
    }
}

fn heading(routine: &Value, detail: bool, local_zone: &str, t: Theme) -> El {
    let schedule = schedule_label(routine, detail, local_zone);
    let review = needs_review(routine);
    let status = summary(routine);
    let mut meta = row().items_center().gap(8.0).flex_wrap().min_w(0.0);
    if review && !detail {
        meta = meta.child(label(&status, META, t.rose).wrap_anywhere());
    }
    let caption = if detail || review || status == "Paused" {
        schedule
    } else {
        format!("{schedule}. {status}")
    };
    let meta = meta.child(label(caption, META, t.secondary).wrap_anywhere());
    let title = label(
        string(routine, "title"),
        if detail {
            crate::theme::TITLE
        } else {
            crate::theme::ROW_TITLE
        },
        t.ink,
    )
    .wrap_anywhere();
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(if detail { 4.0 } else { 2.0 })
        .child(title.w_full())
        .child(meta)
}
fn show_detail(id: &str, title: &str, review: bool, t: Theme) -> El {
    let key = id.to_owned();
    let control = if review {
        action(title, t)
            .label(format!("Review {title}"))
            .help("Review run")
    } else {
        action(title, t).label(format!("View {title}"))
    };
    control
        .key(format!("routine-open-{id}"))
        .press_on_return()
        .on_press(move |s: &mut State, tx: &mut Tx| {
            open(s, &key);
            tx.focus("routine-back", true);
            tx.animated();
        })
}
fn operation_scope(id: &str) -> String {
    format!("routine-action:{id}")
}

fn operation_error(s: &State, id: &str, t: Theme) -> Option<El> {
    let scope = operation_scope(id);
    if s.settings_pending.contains(&scope) {
        return None;
    }
    s.settings_errors.get(&scope).map(|error| {
        label(error, META, t.error)
            .key(format!("routine-error-{id}"))
            .role("status")
            .w_full()
            .wrap_anywhere()
            .max_lines(3)
            .help(error)
    })
}

fn schedule_controls(s: &State, routine: &Value, t: Theme) -> El {
    let id = string(routine, "routine_id");
    let title = string(routine, "title");
    let running = routine["active_occurrence"].is_object();
    let paused = routine["status"] == "paused";
    let control = if running {
        button("Stop and pause", t, false).label(format!("Stop and pause {title}"))
    } else {
        let label = if paused { "Resume" } else { "Pause" };
        toggle(&format!("{label} {title}"), !paused, t).key("routine-toggle")
    };
    let endpoint = if running {
        "stop"
    } else if paused {
        "resume"
    } else {
        "pause"
    };
    let path = format!("routines/{id}/{endpoint}");
    let scope = operation_scope(id);
    let control = control
        .press_on_return()
        .disabled(s.busy)
        .opacity(if s.busy { 0.55 } else { 1.0 })
        .on_press(move |s: &mut State| {
            s.mutate_scoped(
                Method::POST,
                &path,
                None,
                Some("routines"),
                Some(scope.clone()),
                |_, _, _| {},
            );
        });
    if running {
        return control;
    }
    let run = format!("routines/{id}/run-now");
    let run_key = id.to_owned();
    row().gap(8.0).items_center().child(control).child(
        catalog_ghost_icon("Run now", format!("Run {title} now"), "play", t)
            .size(28.0, 28.0)
            .press_on_return()
            .disabled(s.busy)
            .opacity(if s.busy { 0.55 } else { 1.0 })
            .on_press(move |s: &mut State| {
                let trigger = s
                    .routine_triggers
                    .entry(run_key.clone())
                    .or_insert_with(|| Uuid::new_v4().simple().to_string());
                let body = json!({"trigger_id": trigger});
                let key = run_key.clone();
                s.mutate_scoped(
                    Method::POST,
                    &run,
                    Some(body),
                    Some("routines"),
                    Some(operation_scope(&key)),
                    move |s, _, _| {
                        s.routine_triggers.remove(&key);
                    },
                );
            }),
    )
}

fn scroll_column(body: El) -> El {
    crate::scroll(crate::theme::workspace_frame().items_center().child(body))
}

pub fn view(s: &State, t: Theme) -> El {
    let doc = s.doc("routines");
    let records = items(&doc["routines"]);
    let selected = string(s.doc(DETAIL), "id");
    if !selected.is_empty() {
        let routine = records
            .iter()
            .find(|routine| string(routine, "routine_id") == selected);
        return detail(s, routine, t);
    }
    let mut body = col()
        .w_full()
        .max_w(ROUTINE_COLUMN_WIDTH)
        .pt(WORKSPACE_TOP)
        .pb(16.0)
        .gap(8.0);
    if s.form_open {
        return scroll_column(review_motion::reveal_without_exit(
            body.key("routines-create")
                .child(label("New routine", crate::theme::TITLE, t.ink).key("routine-form-heading"))
                .child(form(s, t).key("routine-form"))
                .on_key_preview(|s: &mut State, event, tx| {
                    if event.key != Key::Escape || s.busy || form_composing(s) {
                        return false;
                    }
                    cancel_form(s, tx);
                    true
                }),
            t,
        ));
    }
    let empty = records.is_empty() && !doc.is_null();
    let failed = s.settings_errors.contains_key("routines");
    let create = |s: &mut State, tx: &mut Tx| {
        if s.busy {
            return;
        }
        start_form(s);
        tx.focus(FIELDS[0], true);
        tx.animated();
    };
    let mut index_heading = row()
        .key("routine-index-heading")
        .w_full()
        .gap(8.0)
        .items_center()
        .child(label("Routines", crate::theme::TITLE, t.ink));
    if !empty {
        index_heading = index_heading.child(space()).child(
            catalog_ghost_icon("New routine", "New routine", "plus", t)
                .size(28.0, 28.0)
                .press_on_return()
                .disabled(s.busy)
                .on_press(create),
        );
    }
    body = body.child(index_heading);
    if failed && !doc.is_null() {
        body = body.child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    label("Routines couldn’t refresh.", BODY, t.secondary)
                        .grow(1.0)
                        .wrap_anywhere(),
                )
                .child(
                    catalog_ghost_icon(
                        "routines-refresh-retry",
                        "Retry loading routines",
                        "rotate-ccw",
                        t,
                    )
                    .press_on_return()
                    .on_press(|s: &mut State| {
                        s.settings_errors.remove("routines");
                        s.load("routines");
                    }),
                ),
        );
    }
    if empty {
        body = body.child(
            col()
                .w_full()
                .items_center()
                .pt(40.0)
                .gap(12.0)
                .child(
                    label(
                        if failed {
                            "No routines in the last update."
                        } else {
                            "No routines yet."
                        },
                        BODY,
                        t.secondary,
                    )
                    .key("routines-empty"),
                )
                .child(
                    button("Create routine", t, true)
                        .key("New routine")
                        .press_on_return()
                        .disabled(s.busy)
                        .opacity(if s.busy { 0.55 } else { 1.0 })
                        .on_press(create),
                ),
        );
    } else if records.is_empty() {
        let mut status = row().w_full().items_center().gap(8.0).child(
            label(
                if failed || s.error.is_some() {
                    "Routines unavailable."
                } else {
                    "Loading routines…"
                },
                BODY,
                t.secondary,
            )
            .key("routines-empty"),
        );
        if failed || s.error.is_some() {
            status = status.child(
                catalog_ghost_icon("Retry", "Retry loading routines", "rotate-ccw", t)
                    .press_on_return()
                    .on_press(|s: &mut State| {
                        s.settings_errors.remove("routines");
                        s.error = None;
                        s.load("routines");
                    }),
            );
        }
        body = body.child(status.key("routines-load-state"));
    }
    let local_zone = system_zone();
    body = body.child(col().key("routine-index-list").w_full().gap(4.0).children(
        records.iter().map(|routine| {
            let id = string(routine, "routine_id");
            let title = string(routine, "title");
            let review = needs_review(routine);
            let mut info = show_detail(id, title, review, t)
                .grow(1.0)
                .min_w(0.0)
                .child(heading(routine, false, &local_zone, t));
            let mut item = row().w_full().py(4.0).min_h(32.0).gap(8.0).items_center();
            if review {
                info = info.gap(8.0).child(
                    row()
                        .size(28.0, 28.0)
                        .shrink_by(0.0)
                        .center()
                        .a11y_hidden()
                        .child(catalog_icon("chevron-right", t.icon.md, t.secondary)),
                );
                item = item.child(info);
            } else {
                item = item
                    .child(info)
                    .child(schedule_controls(s, routine, t).shrink_by(0.0));
            }
            col()
                .key(id)
                .w_full()
                .child(item)
                .children(operation_error(s, id, t))
        }),
    ));
    scroll_column(review_motion::reveal_without_exit(
        body.key("routines-index"),
        t,
    ))
}

fn back(s: &mut State, tx: &mut Tx) {
    if let Some(detail) = s.docs.remove(DETAIL) {
        let id = string(&detail, "id");
        tx.focus(format!("routine-open-{id}"), true);
    }
}

fn back_interactively(s: &mut State, tx: &mut Tx) {
    back(s, tx);
    tx.animated();
}

fn detail(s: &State, routine: Option<&Value>, t: Theme) -> El {
    let mut body = col()
        .w_full()
        .max_w(ROUTINE_COLUMN_WIDTH)
        .pt(WORKSPACE_TOP)
        .pb(16.0)
        .gap(8.0)
        .on_key_preview(|s: &mut State, event, tx| {
            if !matches!(event.key, Key::Escape) {
                return false;
            }
            back_interactively(s, tx);
            true
        });
    let back_button = catalog_ghost_icon("routine-back", "Back to routines", "chevron-left", t)
        .press_on_return()
        .size(28.0, 28.0)
        .on_press(back_interactively);
    let Some(routine) = routine else {
        body = body.child(back_button);
        let failed = s.settings_errors.contains_key("routines");
        if failed {
            body = body.child(
                catalog_ghost_icon(
                    "routine-detail-retry",
                    "Retry loading routines",
                    "rotate-ccw",
                    t,
                )
                .press_on_return()
                .on_press(|s: &mut State| {
                    s.settings_errors.remove("routines");
                    s.load("routines");
                }),
            );
        }
        return scroll_column(review_motion::reveal_without_exit(
            body.key("routines-detail").child(label(
                if s.doc("routines").is_null() && s.error.is_none() && !failed {
                    "Loading routine…"
                } else {
                    "Routine unavailable."
                },
                BODY,
                t.secondary,
            )),
            t,
        ));
    };
    let review = needs_review(routine);
    let mut header = row()
        .w_full()
        .items_start()
        .gap(12.0)
        .child(back_button)
        .child(heading(routine, true, "", t));
    if !review {
        header = header.child(schedule_controls(s, routine, t).shrink_by(0.0));
    }
    body = body
        .child(header)
        .children(operation_error(s, string(routine, "routine_id"), t));
    if s.settings_errors.contains_key("routines") {
        body = body.child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    label("Routines couldn’t refresh.", BODY, t.secondary)
                        .grow(1.0)
                        .wrap_anywhere(),
                )
                .child(
                    catalog_ghost_icon(
                        "routine-detail-retry",
                        "Retry loading routines",
                        "rotate-ccw",
                        t,
                    )
                    .press_on_return()
                    .on_press(|s: &mut State| {
                        s.settings_errors.remove("routines");
                        s.load("routines");
                    }),
                ),
        );
    }
    let prompt = string(routine, "prompt");
    if !prompt.is_empty() {
        body = body.child(
            paragraph(prompt, t.secondary)
                .wrap_anywhere()
                .selectable(true),
        );
    }
    let id = string(routine, "routine_id");
    if review {
        body = body.child(
            card(t)
                .key("routine-review-card")
                .w_full()
                .padding(16.0)
                .gap(12.0)
                .children(
                    runs(routine)
                        .filter(|run| unresolved(run))
                        .map(|run| run_card(s, id, run, t)),
                )
                .child(recovery(s, routine, t)),
        );
    }
    let mut history = runs(routine).filter(|run| !unresolved(run)).peekable();
    if history.peek().is_some() {
        body = body
            .child(label("Recent runs", LABEL, t.ink))
            .children(history.map(|run| run_card(s, id, run, t)));
    } else if !review {
        body = body.child(label("No runs yet.", BODY, t.secondary));
    }
    scroll_column(review_motion::reveal_without_exit(
        body.key("routines-detail"),
        t,
    ))
}

fn routine_by_id<'a>(s: &'a State, id: &str) -> Option<&'a Value> {
    items(&s.doc("routines")["routines"])
        .iter()
        .find(|item| string(item, "routine_id") == id)
}

fn recovery(s: &State, routine: &Value, t: Theme) -> El {
    let id = string(routine, "routine_id").to_owned();
    let reviewed = routine.clone();
    let generation = string(s.doc(DETAIL), "generation").to_owned();
    // Resume resolves every uncertain occurrence, including any outside the recent page.
    let pending = runs(routine).any(unresolved)
        || items(&routine["recent_occurrences"]).len() >= 10
        || routine["latest_occurrence"]["delivery_status"] != "confirmed";
    let action = if pending {
        "Skip and resume"
    } else {
        "Resume schedule"
    };
    let disabled = s.busy || routine["active_occurrence"].is_object();
    // The confirmation must describe the exact run/delivery state the owner reviewed.
    // A new occurrence or externally confirmed delivery requires a fresh decision.
    if s.doc(DETAIL)["confirm_resume"] != reviewed {
        return row().w_full().justify_end().child(
            inline(
                if pending {
                    "Skip and resume…"
                } else {
                    "Resume schedule…"
                },
                t,
            )
            .key("recover-routine")
            .press_on_return()
            .disabled(disabled)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if s.doc(DETAIL)["id"] != id || routine_by_id(s, &id) != Some(&reviewed) {
                    return;
                }
                if let Some(detail) = s.docs.get_mut(DETAIL) {
                    detail["confirm_resume"] = reviewed.clone();
                }
                tx.focus("keep-paused", true);
            }),
        );
    }
    let panel = col().w_full().gap(6.0).child(paragraph(
        if pending {
            "Cancel unresolved runs and mark unconfirmed deliveries failed? Nothing will be retried."
        } else {
            "Resume the schedule without rerunning the last occurrence?"
        },
        t.ink,
    ));
    let controls = row().w_full().gap(8.0).justify_end().child(
        inline("Keep paused", t)
            .key("keep-paused")
            .press_on_return()
            .disabled(s.busy)
            .on_press(|s: &mut State, tx: &mut Tx| {
                if let Some(detail) = s.docs.get_mut(DETAIL) {
                    detail["confirm_resume"] = Value::Null;
                }
                tx.focus("recover-routine", true);
            }),
    );
    panel.child(
        controls.child(
            button(action, t, !pending)
                .key("confirm-resume")
                .press_on_return()
                .disabled(disabled)
                .on_press(move |s: &mut State| {
                    let id = id.clone();
                    let generation = generation.clone();
                    if s.doc(DETAIL)["id"] != id
                        || s.doc(DETAIL)["confirm_resume"] != reviewed
                        || routine_by_id(s, &id) != Some(&reviewed)
                    {
                        return;
                    }
                    s.mutate_scoped(
                        Method::POST,
                        format!("routines/{id}/resume"),
                        Some(json!({"acknowledge_uncertain":true})),
                        Some("routines"),
                        Some(operation_scope(&id)),
                        move |s, _, tx| {
                            if s.error.is_none()
                                && !s.settings_errors.contains_key("routines")
                                && s.page == crate::state::Page::Routines
                                && s.doc(DETAIL)["id"] == id
                                && s.doc(DETAIL)["generation"] == generation
                            {
                                back(s, tx);
                            }
                        },
                    );
                }),
        ),
    )
}
fn run_card(s: &State, routine_id: &str, run: &Value, t: Theme) -> El {
    let id = string(run, "occurrence_id");
    let mut panel = (if unresolved(run) {
        col().w_full()
    } else {
        col()
            .w_full()
            .py(6.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], t.rule)
    })
    .key(format!("run-{id}"))
    .gap(6.0);
    let mut header = row()
        .w_full()
        .items_center()
        .gap(4.0)
        .flex_wrap()
        .child(label(
            run_status(run),
            LABEL,
            if unresolved(run) { t.rose } else { t.ink },
        ));
    if let Some(date) = time(string(run, "triggered_at")) {
        header = header.child(label(date, META, t.secondary));
    }
    panel = panel.child(header);
    let error = string(run, "error").trim();
    let note = string(run, "quiet_note").trim();
    if !error.is_empty() {
        panel = panel.child(paragraph(error, t.secondary).wrap_anywhere());
    }
    if !note.is_empty() && note != error {
        panel = panel.child(paragraph(note, t.secondary).wrap_anywhere());
    }
    if run["execution_status"] == "needs_review" {
        let mut tools: Vec<_> = items(&run["uncertain_tools"])
            .iter()
            .filter_map(Value::as_str)
            .chain(
                items(&run["unconfirmed_actions"])
                    .iter()
                    .map(|a| string(a, "tool")),
            )
            .filter(|name| !name.is_empty())
            .collect();
        tools.sort_unstable();
        tools.dedup();
        let message = if tools.is_empty() {
            "Check whether the last actions took effect.".into()
        } else {
            format!(
                "Check whether these actions took effect: {}",
                tools.join(", ")
            )
        };
        panel = panel.child(paragraph(message, t.secondary).wrap_anywhere());
    }
    let delivery = run["delivery_status"] == "needs_review";
    let session = string(run, "session_id").to_owned();
    let report = !string(run, "report_path").is_empty() && !id.is_empty();
    let mut report_content = None;
    let mut actions = row().w_full().items_center().flex_wrap().gap(8.0);
    if !session.is_empty() {
        let title = if run["execution_status"] == "awaiting_approval" {
            "Review approval"
        } else {
            "Run details"
        };
        actions = actions.child(
            inline(title, t)
                .press_on_return()
                .disabled(s.busy || s.sending)
                .on_press(move |s: &mut State| s.open_activity(session.clone())),
        );
    }
    if report {
        let path = format!("routines/{routine_id}/occurrences/{id}/report");
        let selected = s.doc(DETAIL)["report_path"] == path;
        let generation = string(s.doc(DETAIL), "generation").to_owned();
        let scope = operation_scope(routine_id);
        actions = actions.child(
            inline(
                if selected {
                    "Hide report"
                } else {
                    "View report"
                },
                t,
            )
            .key("View report")
            .press_on_return()
            .expanded(selected)
            .disabled(s.busy)
            .on_press(move |s: &mut State| {
                if selected {
                    if let Some(detail) = s.docs.get_mut(DETAIL) {
                        detail["report_path"] = Value::Null;
                        detail["report"] = Value::Null;
                    }
                    return;
                }
                let request = path.clone();
                let generation = generation.clone();
                s.mutate_scoped(
                    Method::GET,
                    &path,
                    None,
                    None,
                    Some(scope.clone()),
                    move |s, doc, _| {
                        if s.page == crate::state::Page::Routines
                            && let Some(detail) = s.docs.get_mut(DETAIL)
                            && detail["generation"] == generation
                            && request.starts_with(&format!("routines/{}/", string(detail, "id")))
                        {
                            detail["report_path"] = json!(request);
                            detail["report"] = doc;
                        }
                    },
                );
            }),
        );
        if selected {
            let content = string(&s.doc(DETAIL)["report"], "content");
            report_content = Some(
                paragraph(
                    if content.is_empty() {
                        "Empty report."
                    } else {
                        content
                    },
                    t.prose,
                )
                .key("routine-report")
                .wrap_anywhere()
                .selectable(true),
            );
        }
    }
    if delivery && !id.is_empty() {
        let path = format!("routines/{routine_id}/occurrences/{id}/confirm-delivery");
        let scope = operation_scope(routine_id);
        actions = actions.child(space()).child(
            button("Confirm delivery", t, true)
                .press_on_return()
                .help("Confirm receipt without resending or resuming")
                .disabled(s.busy)
                .on_press(move |s: &mut State| {
                    s.mutate_scoped(
                        Method::POST,
                        &path,
                        None,
                        Some("routines"),
                        Some(scope.clone()),
                        |_, _, _| {},
                    );
                }),
        );
    }
    if report || delivery || !string(run, "session_id").is_empty() {
        panel = panel.child(actions);
    }
    if let Some(content) = report_content {
        panel = panel.child(content);
    }
    panel
}

fn cancel_form(s: &mut State, tx: &mut Tx) {
    s.form_open = false;
    s.clear_fields(&FIELDS);
    s.flags.remove(ADVANCED);
    s.settings_errors.remove(CREATE_SCOPE);
    tx.focus("New routine", true);
    tx.animated();
}

fn zone_summary(s: &State, t: Theme) -> El {
    label(s.field(FIELDS[3]), META, t.secondary)
        .key("time-zone-summary")
        .min_w(0.0)
        .truncate_fade()
        .help(s.field(FIELDS[3]).to_owned())
}

fn form(s: &State, t: Theme) -> El {
    let field_row = |key, name, hint, max| {
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(6.0)
            .child(label(name, LABEL, t.ink))
            .child(
                input(s, key, hint, t)
                    .label(name)
                    .single_line()
                    .max_len(max)
                    .read_only(s.busy)
                    .min_h(30.0)
                    .w_full(),
            )
    };
    let cron = schedule(s);
    let payload = creation_request(s);
    let enabled = payload.is_some();
    let advanced = s.flags.contains(ADVANCED);
    let advanced_control = || {
        catalog_ghost_icon(
            ADVANCED,
            if advanced {
                "Hide advanced settings"
            } else {
                "Advanced settings"
            },
            "sliders-horizontal",
            t,
        )
        .expanded(advanced)
        .fill(if advanced {
            t.hover
        } else {
            rune::Color::TRANSPARENT
        })
        .press_on_return()
        .disabled(s.busy)
        .on_press(|s: &mut State, tx: &mut Tx| {
            crate::actions::dispatch(
                s,
                tx,
                crate::actions::ComponentAction::ToggleFlag {
                    key: ADVANCED.into(),
                },
            )
        })
    };
    let mut options = col().w_full().gap(8.0).child(
        row()
            .key("repeat-row")
            .items_center()
            .w_full()
            .gap(8.0)
            .child(label("Repeat", LABEL, t.ink))
            .child(space())
            .child(choices(
                s,
                FIELDS[5],
                &["Daily", "Weekdays", "Weekly", "Custom"],
                t,
            )),
    );
    if s.field(FIELDS[5]) == "Custom" {
        options = options.child(
            col()
                .key("cron-row")
                .w_full()
                .gap(6.0)
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .items_center()
                        .child(label("Cron expression", LABEL, t.ink))
                        .child(advanced_control())
                        .child(space())
                        .children((!advanced).then(|| zone_summary(s, t))),
                )
                .child(
                    input(s, FIELDS[2], "0 9 * * 1", t)
                        .label("Cron expression")
                        .help("Minute, hour, day, month, weekday")
                        .single_line()
                        .max_len(120)
                        .read_only(s.busy)
                        .w_full(),
                ),
        );
        if cron.is_none() && !s.field(FIELDS[2]).is_empty() {
            options = options
                .child(label("Enter all five cron fields.", META, t.error).key("cron-error"));
        }
    } else {
        if s.field(FIELDS[5]) == "Weekly" {
            options = options.child(
                row()
                    .key("day-row")
                    .items_center()
                    .w_full()
                    .child(label("On", LABEL, t.ink))
                    .child(space())
                    .child(choices(s, FIELDS[7], &DAYS, t)),
            );
        }
        let mut time_row = row()
            .key("time-row")
            .items_center()
            .w_full()
            .gap(6.0)
            .child(label("Time", LABEL, t.ink).key("time-label"))
            .child(advanced_control())
            .child(space().key("time-spacer"));
        if !advanced {
            time_row = time_row.child(zone_summary(s, t));
        }
        options = options.child(
            time_row.child(
                input(s, FIELDS[6], "HH:MM", t)
                    .label("Time")
                    .max_len(5)
                    .read_only(s.busy)
                    .w(82.0)
                    .single_line(),
            ),
        );
        if cron.is_none() {
            options = options
                .child(label("Enter a time in 24-hour format.", META, t.error).key("time-error"));
        }
    }
    if advanced {
        options = options.child(review_motion::reveal_without_exit(
            row()
                .key("advanced-fields")
                .w_full()
                .gap(8.0)
                .child(field_row(FIELDS[3], "Time zone", "UTC", 128))
                .child(field_row(FIELDS[4], "Skill", "research", 64)),
            t,
        ));
    }
    let mut create = button("Create routine", t, enabled)
        .opacity(if enabled { 1.0 } else { 0.42 })
        .key("Create routine")
        .press_on_return()
        .disabled(!enabled);
    if let Some(payload) = payload {
        create = create.on_press(move |s: &mut State| {
            if creation_request(s) != Some(payload.clone()) {
                return;
            }
            s.mutate_scoped(
                Method::POST,
                "routines",
                Some(payload.clone()),
                Some("routines"),
                Some(CREATE_SCOPE.to_owned()),
                |s, _, tx| {
                    s.form_open = false;
                    s.flags.remove(ADVANCED);
                    s.clear_fields(&FIELDS);
                    s.load("home");
                    if s.page == crate::state::Page::Routines {
                        tx.focus("New routine", true);
                    }
                },
            );
        });
    }
    let footer = row()
        .w_full()
        .justify_end()
        .items_center()
        .gap(8.0)
        .child(
            catalog_ghost_icon("Cancel", "Cancel new routine", "x", t)
                .press_on_return()
                .disabled(s.busy)
                .on_press(cancel_form),
        )
        .child(crate::cards::review_intent_button(
            create,
            "routine-create",
            enabled,
        ));
    col()
        .w_full()
        .gap(12.0)
        .child(field_row(FIELDS[0], "Name", "Weekly research brief", 120))
        .child(
            col()
                .gap(6.0)
                .child(label("Instructions", LABEL, t.ink))
                .child(
                    rune::auto_grow(
                        input(s, FIELDS[1], "What should Bud do?", t)
                            .label("Instructions")
                            .w_full()
                            .wrap_anywhere()
                            .max_len(10_000)
                            .read_only(s.busy)
                            .min_h(68.0)
                            .py(8.0)
                            .fill(rune::Color::TRANSPARENT)
                            .border(0.0, rune::Color::TRANSPARENT)
                            .focus_ring(0.0, 0.0, rune::Color::TRANSPARENT),
                        3,
                        5,
                    )
                    .min_h(68.0)
                    .key("routine-prompt-viewport")
                    .fill(t.well)
                    .radius(t.radius.sm)
                    .border(1.0, t.strong_rule)
                    .focus_within_ring(1.0, 0.0, t.interaction.focus_ring),
                ),
        )
        .child(options)
        .children(
            (!s.busy)
                .then(|| s.settings_errors.get(CREATE_SCOPE))
                .flatten()
                .map(|error| {
                    label(error, META, t.error)
                        .key(CREATE_SCOPE)
                        .role("status")
                        .w_full()
                        .wrap_anywhere()
                        .max_lines(3)
                        .help(error)
                }),
        )
        .child(footer)
}
fn cadence(cron: &str) -> String {
    if cron.trim().is_empty() {
        return "Schedule unavailable".into();
    }
    let fields: Vec<_> = cron.split_whitespace().collect();
    if let [minute, hour, "*", "*", day] = fields.as_slice()
        && let (Ok(minute), Ok(hour)) = (minute.parse::<u8>(), hour.parse::<u8>())
        && minute < 60
        && hour < 24
    {
        let day = match *day {
            "*" => "Daily",
            "1-5" => "Weekdays",
            "1" => "Mondays",
            "2" => "Tuesdays",
            "3" => "Wednesdays",
            "4" => "Thursdays",
            "5" => "Fridays",
            "6" => "Saturdays",
            "0" | "7" => "Sundays",
            _ => return cron.to_owned(),
        };
        return format!(
            "{day} at {}:{minute:02} {}",
            (hour + 11) % 12 + 1,
            if hour < 12 { "AM" } else { "PM" }
        );
    }
    cron.to_owned()
}

pub fn preview(s: &mut State) {
    crate::home::preview(s);
    s.page = crate::state::Page::Routines;
    s.docs.insert("routines",json!({"routines":[
        {"routine_id":"daily","title":"Morning inbox digest","cron":"0 8 * * 1-5","timezone":"America/Chicago","status":"active","next_run_at":"2026-12-11T08:00:00-06:00"},
        {"routine_id":"weekly","title":"Weekly project brief","cron":"0 9 * * 1","timezone":"America/Chicago","status":"paused","pause_reason":"uncertain","latest_occurrence":{"occurrence_id":"brief","execution_status":"completed","delivery_status":"needs_review","triggered_at":"2026-12-07T09:00:00-06:00","report_path":"brief.md"}},
        {"routine_id":"handoff","title":"Friday handoff","cron":"0 16 * * 5","timezone":"America/Chicago","status":"paused"}
    ]}));
}

#[test]
fn unloaded_routines_retry_sits_next_to_status_and_supports_keyboard() {
    for (width, height) in [(720.0, 510.0), (1120.0, 780.0)] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s.docs.remove("routines");
                s.error = Some("Connection interrupted".into());
                s
            })
            .headless_runtime((width, height), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        let ([x, y, w, h], _) = rt.presented("routines-empty").unwrap();
        let ([rx, ry, rw, rh], _) = rt.presented("Retry").unwrap();
        assert!(rx >= x + w && rx + rw <= width);
        assert!((y + h / 2.0 - ry - rh / 2.0).abs() < 1.0);
        rt.update(|_, tx| tx.focus("Retry", true));
        rt.frame(0.0);
        rt.key(rune::KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.0);
        assert!(rt.state.error.is_none());
        assert!(rt.find("Retry").is_none());
        assert!(rt.find("routines-empty").is_some());
    }
}

#[test]
fn repeat_controls_preserve_custom_input() {
    let mut s = State::default();
    preview(&mut s);
    start_form(&mut s);
    let mut rt = crate::app()
        .init(move || s)
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.frame(0.0);
    assert_eq!(schedule(&rt.state).as_deref(), Some("0 9 * * 1-5"));
    assert!(rt.find("routine-cron").is_none());
    rt.click("Daily");
    assert_eq!(schedule(&rt.state).as_deref(), Some("0 9 * * *"));
    for key in ["Weekly", "Fri"] {
        rt.update(|_, tx| tx.focus(key, true));
        rt.frame(0.05);
        rt.key(rune::KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.05);
    }
    assert_eq!(schedule(&rt.state).as_deref(), Some("0 9 * * 5"));
    rt.click("Custom");
    rt.click("routine-cron");
    rt.key(rune::KeyEvent {
        key: Key::Text("25 17 * * 3".into()),
        mods: Default::default(),
    });
    rt.frame(0.1);
    rt.click("Daily");
    rt.click("Custom");
    assert_eq!(schedule(&rt.state).as_deref(), Some("25 17 * * 3"));
    rt.click("routine-advanced");
    assert_eq!(rt.state.field(FIELDS[3]), system_zone());
    assert_eq!(rt.state.field(FIELDS[4]), "research");
    rt.wheel(480.0, 440.0, -800.0);
    rt.settle_all();
    rt.frame(0.2);
    rt.click("Cancel");
    assert!(rt.find("New routine").is_some());
}
#[test]
fn routine_sections_share_a_bounded_column_and_keyboard_back() {
    for w in [720.0, 1120.0] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s
            })
            .headless_runtime((w, 510.0), rune::Env::default());
        rt.frame(0.);
        let workspace = rt.presented("workspace").unwrap().0;
        let check_center = |rect: [f32; 4]| {
            assert!((rect[2] - ROUTINE_COLUMN_WIDTH).abs() < 0.5);
            assert!(
                (rect[0] + rect[2] / 2.0 - (workspace[0] + workspace[2] / 2.0)).abs() < 1.0,
                "routine column {rect:?} should center in workspace {workspace:?}"
            );
        };
        check_center(rt.presented("routine-index-list").unwrap().0);
        rt.click("routine-open-daily");
        rt.settle_all();
        rt.frame(0.);
        assert_eq!(rt.presented_focus_key(), Some("routine-back"));
        check_center(rt.presented("routines-detail").unwrap().0);
        rt.key(rune::KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        });
        rt.settle_all();
        rt.frame(0.);
        assert!(rt.find("routine-index-list").is_some());
        rt.click("New routine");
        rt.settle_all();
        rt.frame(0.);
        check_center(rt.presented("routines-create").unwrap().0);
    }
}
#[test]
fn long_pending_title_keeps_its_keyboard_review_control_inside_the_compact_window() {
    let mut state = State::default();
    preview(&mut state);
    let title = "Review before the next important Northwind handoff ".repeat(5);
    state.docs.get_mut("routines").unwrap()["routines"][0]["title"] = json!(title);
    let mut rt = crate::app()
        .init(move || state)
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    let ([x, y, width, height], _) = rt.presented("routine-open-weekly").unwrap();
    assert!(x >= 0.0 && x + width <= 720.0 && y >= 0.0 && y + height <= 510.0);
    assert!(rt.find("weekly/Run now").is_none());
    rt.update(|_, tx| tx.focus("routine-open-weekly", true));
    rt.frame(0.0);
    rt.key(rune::KeyEvent {
        key: Key::Enter,
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert!(rt.find("run-brief/Confirm delivery").is_some());
    rt.key(rune::KeyEvent {
        key: Key::Escape,
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert_eq!(rt.presented_focus_key(), Some("routine-open-weekly"));
    assert!(!rt.state.busy);
}

#[test]
fn review_never_resumes_or_runs_a_routine() {
    let mut state = State::default();
    preview(&mut state);
    let mut rt = crate::app()
        .init(move || state)
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.frame(0.0);
    assert!(rt.find("weekly/routine-toggle").is_none());
    assert!(rt.find("weekly/Run now").is_none());
    assert!(rt.find("handoff/routine-toggle").is_some());
    assert!(rt.find("daily/Run now").is_some());
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| { node.label() == Some("Review Weekly project brief") })
    );
    let before = rt.state.doc("routines").clone();
    rt.click("routine-open-weekly");
    assert!(rt.find("run-brief/Confirm delivery").is_some());
    assert!(rt.find("run-brief/View report").is_some());
    assert!(rt.find("recover-routine").is_some());
    assert!(rt.state.routine_triggers.is_empty());
    assert!(rt.find("confirm-resume").is_none());
    rt.click("recover-routine");
    assert!(rt.find("confirm-resume").is_some());
    rt.click("keep-paused");
    assert!(rt.find("confirm-resume").is_none());
    rt.click("routine-back");
    assert_eq!(rt.state.doc("routines"), &before);
    assert!(rt.find("routine-open-weekly").is_some());
}

#[test]
fn earlier_uncertain_execution_requires_review_without_delivery_confirmation() {
    let mut state = State::default();
    preview(&mut state);
    let routine = &mut state.docs.get_mut("routines").unwrap()["routines"][0];
    routine["latest_occurrence"] = json!({"occurrence_id":"latest","execution_status":"skipped"});
    routine["recent_occurrences"] = json!([
        {"occurrence_id":"latest","execution_status":"skipped"},
        {"occurrence_id":"older","execution_status":"needs_review","uncertain_tools":["save_file"]}
    ]);
    assert!(needs_review(routine));
    assert_eq!(runs(routine).count(), 2);
    open(&mut state, "daily");
    let mut rt = crate::app()
        .init(move || state)
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.frame(0.0);
    assert!(rt.find("run-older").is_some());
    assert!(rt.find("Confirm delivery").is_none());
    assert!(rt.find("confirm-resume").is_none());
    rt.click("recover-routine");
    assert!(rt.find("confirm-resume").is_some());
    assert!(rt.find("Run now").is_none());
    assert!(rt.find("recover-routine").is_none());
}

#[test]
fn confirmed_delivery_does_not_clear_an_uncertain_pause() {
    let mut state = State::default();
    preview(&mut state);
    let routine = &mut state.docs.get_mut("routines").unwrap()["routines"][1];
    routine["latest_occurrence"]["delivery_status"] = json!("confirmed");
    assert!(needs_review(routine));
    open(&mut state, "weekly");
    let mut rt = crate::app()
        .init(move || state)
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.frame(0.0);
    assert!(rt.find("Confirm delivery").is_none());
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| { node.label() == Some("Resume schedule…") })
    );
    assert!(rt.find("confirm-resume").is_none());
    rt.click("recover-routine");
    assert!(rt.find("confirm-resume").is_some());
}

#[test]
fn loaded_empty_routines_has_create_but_no_retry_or_mutating_row_control() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s.docs.insert("routines", json!({"routines":[]}));
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.frame(0.0);
    assert!(rt.find("New routine").is_some());
    assert!(rt.find("routines-empty").is_some());
    assert!(rt.find("Retry").is_none());
    assert!(rt.find("Run now").is_none());
    assert!(!rt.state.busy);
}

#[test]
fn routine_zone_default_is_local_and_explicit_zone_survives_schedule_changes() {
    let mut state = State::default();
    preview(&mut state);
    start_form(&mut state);
    assert_eq!(state.field(FIELDS[3]), system_zone());
    assert!(!state.field(FIELDS[3]).is_empty());
    state
        .fields
        .insert(FIELDS[3].to_owned(), rune::TextEdit::new("Europe/Dublin"));
    start_form(&mut state);
    assert_eq!(state.field(FIELDS[3]), "Europe/Dublin");

    let mut rt = crate::app()
        .init(move || state)
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    assert!(rt.find("time-zone-summary").is_some());
    rt.click("Custom");
    assert!(rt.find("time-zone-summary").is_some());
    rt.click("routine-advanced");
    assert!(rt.find("time-zone-summary").is_none());
    assert_eq!(rt.state.field(FIELDS[3]), "Europe/Dublin");
    rt.click("routine-advanced");
    assert!(rt.find("time-zone-summary").is_some());
}

#[test]
fn recurring_wall_clock_schedule_displays_the_foreign_zone_only_when_needed() {
    let routine = json!({"cron":"30 17 * * 1-5","timezone":"America/Chicago"});
    assert_eq!(
        schedule_label(&routine, false, "America/Chicago"),
        "Weekdays at 5:30 PM"
    );
    assert_eq!(
        schedule_label(&routine, false, "Europe/Dublin"),
        "Weekdays at 5:30 PM (America/Chicago)"
    );
    assert_eq!(
        schedule_label(&routine, true, ""),
        "Weekdays at 5:30 PM (America/Chicago)"
    );
    let no_zone = json!({"cron":"0 9 * * *"});
    assert_eq!(
        schedule_label(&no_zone, true, "America/Chicago"),
        "Daily at 9:00 AM"
    );
}

#[test]
fn next_occurrence_day_matches_machine_local_display_for_both_dst_seasons() {
    for raw in ["2026-01-04T00:15:00Z", "2026-07-04T00:15:00Z"] {
        let routine = json!({"next_run_at":raw,"status":"active"});
        let expected = chrono::DateTime::parse_from_rfc3339(raw)
            .unwrap()
            .with_timezone(&chrono::Local);
        assert_eq!(
            summary(&routine),
            format!("Next {}", expected.format("%b %-d"))
        );
    }
}

#[test]
fn empty_routines_has_one_visible_create_action_and_keyboard_focus() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s.docs.insert("routines", json!({"routines":[]}));
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    let ([x, _, w, _], _) = rt.presented("New routine").unwrap();
    let ([wx, _, ww, _], _) = rt.presented("workspace").unwrap();
    assert!((x + w / 2.0 - (wx + ww / 2.0)).abs() < 1.0);
    assert_eq!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .filter(|(_, node)| node.label() == Some("Create routine"))
            .count(),
        1
    );
    rt.update(|_, tx| tx.focus("New routine", true));
    rt.frame(0.0);
    rt.key(rune::KeyEvent {
        key: Key::Enter,
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert!(rt.find("routines-create").is_some());
    assert_eq!(rt.presented_focus_key(), Some(FIELDS[0]));
    assert!(!rt.state.busy);
}

#[test]
fn routine_review_card_shares_full_column_and_keyboard_cancel_is_local() {
    for size in [(720.0, 510.0), (1120.0, 780.0)] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                open(&mut s, "weekly");
                s
            })
            .headless_runtime(size, rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        let ([x, _, w, _], _) = rt.presented("routine-review-card").unwrap();
        let ([detail_x, _, detail_w, _], _) = rt.presented("routines-detail").unwrap();
        assert!((x - detail_x).abs() < 1.0 && (w - detail_w).abs() < 1.0);
        rt.update(|_, tx| tx.focus("recover-routine", true));
        rt.frame(0.0);
        rt.key(rune::KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.0);
        assert!(rt.find("confirm-resume").is_some());
        assert_eq!(rt.presented_focus_key(), Some("keep-paused"));
        rt.key(rune::KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.0);
        assert!(rt.find("confirm-resume").is_none());
        assert_eq!(rt.presented_focus_key(), Some("recover-routine"));
        assert!(!rt.state.busy);
    }
}

#[test]
fn routine_recovery_confirmation_cannot_apply_to_a_different_occurrence() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            open(&mut s, "weekly");
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    rt.click("recover-routine");
    assert!(rt.find("confirm-resume").is_some());
    rt.update(|s, _| {
        s.docs.get_mut("routines").unwrap()["routines"][1]["latest_occurrence"] =
            json!({"occurrence_id":"new-run","execution_status":"needs_review"});
    });
    rt.frame(0.0);
    assert!(rt.find("recover-routine").is_some());
    assert!(rt.find("confirm-resume").is_none());
    assert!(!rt.state.busy);
    rt.click("recover-routine");
    assert!(rt.find("confirm-resume").is_some());
}

#[test]
fn routine_review_matrix_keeps_the_card_in_scope_in_every_palette() {
    for theme in ["studio", "paper", "stone"] {
        for mode in ["light", "dark"] {
            for size in [(720.0, 510.0), (1120.0, 780.0)] {
                let mut rt = crate::app()
                    .init(move || {
                        let mut s = State::default();
                        preview(&mut s);
                        s.docs.get_mut("settings").unwrap()["appearance"] =
                            json!({"theme":theme,"mode":mode});
                        s.docs.get_mut("routines").unwrap()["routines"][1]["title"] =
                            json!("Quarterly operational review · Aleksandra Wiśniewska-Kowalczyk");
                        open(&mut s, "weekly");
                        s
                    })
                    .headless_runtime(size, rune::Env::default());
                rt.set_system_reduced_motion(true);
                rt.frame(0.0);
                let ([wx, _, ww, _], _) = rt.presented("workspace").unwrap();
                let ([x, _, w, _], _) = rt.presented("routine-review-card").unwrap();
                assert!((x + w / 2.0 - (wx + ww / 2.0)).abs() < 1.0);
                assert!((w - ROUTINE_COLUMN_WIDTH).abs() < 1.0);
                for key in [
                    "routine-back",
                    "run-brief/Confirm delivery",
                    "recover-routine",
                ] {
                    let ([x, y, w, h], _) = rt.presented(key).unwrap();
                    assert!(x >= wx && x + w <= wx + ww && y >= 0.0 && y + h <= size.1);
                }
                if let Some(dir) = std::env::var_os("BUD_HOME_ROUTINES_QA_IMAGES") {
                    let path = std::path::PathBuf::from(dir)
                        .join(format!("routine-review-{theme}-{mode}-{}.png", size.0));
                    let physical = (size.0 as u32, size.1 as u32);
                    let pixels = crate::cpu_frame(&mut rt, physical).unwrap();
                    rune::render::write_png(&path, physical.0, physical.1, &pixels).unwrap();
                }
            }
        }
    }
}

#[test]
fn creation_request_has_stable_identity_and_enforces_backend_bounds() {
    let mut s = State::default();
    preview(&mut s);
    start_form(&mut s);
    s.fields
        .insert(FIELDS[0].into(), rune::TextEdit::new("Brief"));
    s.fields
        .insert(FIELDS[1].into(), rune::TextEdit::new("Review the week."));
    let request = creation_request(&s).unwrap();
    assert!(
        request["source_id"]
            .as_str()
            .is_some_and(|id| id.len() == 32)
    );
    assert_eq!(creation_request(&s), Some(request.clone()));
    s.fields
        .insert(FIELDS[0].into(), rune::TextEdit::new("🧪".repeat(121)));
    assert!(creation_request(&s).is_none());
    s.fields
        .insert(FIELDS[0].into(), rune::TextEdit::new("Brief"));
    s.fields
        .insert(FIELDS[1].into(), rune::TextEdit::new("a".repeat(10_001)));
    assert!(creation_request(&s).is_none());
    s.fields
        .insert(FIELDS[1].into(), rune::TextEdit::new("Review the week."));
    assert_eq!(creation_request(&s), Some(request.clone()));
    s.fields
        .get_mut(FIELDS[1])
        .unwrap()
        .ime(&rune::Ime::Preedit("candidate".into(), None, Vec::new()));
    assert!(creation_request(&s).is_none());
    s.fields
        .get_mut(FIELDS[1])
        .unwrap()
        .ime(&rune::Ime::Preedit(String::new(), None, Vec::new()));
    s.clear_fields(&FIELDS);
    s.form_open = false;
    start_form(&mut s);
    assert_ne!(s.field(FIELDS[8]), request["source_id"].as_str().unwrap());
}

#[test]
fn leaving_routine_detail_disarms_exact_recovery_and_invalidates_pending_report() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            open(&mut s, "weekly");
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    rt.click("recover-routine");
    assert!(rt.find("confirm-resume").is_some());
    let old = rt.state.doc(DETAIL)["generation"].clone();
    rt.click("Settings");
    rt.frame(0.0);
    assert!(rt.state.doc(DETAIL)["confirm_resume"].is_null());
    assert_ne!(rt.state.doc(DETAIL)["generation"], old);
    rt.click("Routines");
    rt.frame(0.0);
    assert!(rt.find("recover-routine").is_some());
    assert!(rt.find("confirm-resume").is_none());
    assert!(!rt.state.busy);
}

#[test]
fn routine_create_action_does_not_gain_intent_when_pointer_blur_commits_ime() {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let _guard = tokio.enter();
    let app = crate::app();
    let handle = app.handle();
    let api = crate::api::Api::approval_fixture(listener.local_addr().unwrap());
    let mut rt = app
        .init(move || {
            let mut s = State::with_handle(handle);
            s.api = Some(api);
            preview(&mut s);
            start_form(&mut s);
            s.fields
                .insert(FIELDS[0].into(), rune::TextEdit::new("Brief"));
            s.fields
                .insert(FIELDS[1].into(), rune::TextEdit::new("Review the week."));
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    rt.click(FIELDS[1]);
    rt.ime(rune::Ime::Preedit("candidate".into(), None, Vec::new()));
    rt.frame(0.0);
    assert!(creation_request(&rt.state).is_none());
    let [x, y, w, h] = rt.presented("Create routine").unwrap().0;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.frame(0.0);
    if form_composing(&rt.state) {
        rt.ime(rune::Ime::Commit(" committed".into()));
        rt.frame(0.0);
    }
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.0);
    assert!(!rt.state.busy);
    assert!(creation_request(&rt.state).is_some());
    assert!(rt.state.form_open);
    assert!(
        listener.accept().is_err(),
        "unavailable press must not create a network request"
    );
}

#[test]
fn routine_form_multiline_editor_stays_bounded_in_compact_and_wide_palettes() {
    for theme in ["studio", "paper", "stone"] {
        for mode in ["light", "dark"] {
            for size in [(720., 510.), (1120., 780.)] {
                let mut rt = crate::app()
                    .init(move || {
                        let mut s = State::default();
                        preview(&mut s);
                        start_form(&mut s);
                        s.docs.get_mut("settings").unwrap()["appearance"] =
                            json!({"theme":theme,"mode":mode});
                        s.fields
                            .insert(FIELDS[0].into(), rune::TextEdit::new("Research brief"));
                        s
                    })
                    .headless_runtime(size, rune::Env::default());
                rt.set_system_reduced_motion(true);
                rt.frame(0.0);
                let empty = rt.presented("routine-prompt-viewport").unwrap().0;
                let field = rt.presented(FIELDS[1]).unwrap().0;
                assert!(
                    empty[3] >= 68.0 && field[3] >= 68.0,
                    "empty multiline should fill its bounds: {empty:?}, {field:?}"
                );
                rt.update(|s, _| {
                    s.fields.insert(
                        FIELDS[1].into(),
                        rune::TextEdit::new("unbroken🧪".repeat(1000)),
                    );
                });
                rt.frame(0.0);
                let long = rt.presented("routine-prompt-viewport").unwrap().0;
                assert!(
                    long[3] >= empty[3] && long[3] <= 112.0,
                    "unbounded editor: {long:?}"
                );
                rt.update(|_, tx| tx.scroll_into_view("Create routine"));
                rt.frame(0.0);
                let [_, y, _, h] = rt.presented("Create routine").unwrap().0;
                assert!(
                    y >= 0.0 && y + h <= size.1,
                    "create not reachable at {size:?}: {y}, {h}"
                );
                assert!(creation_request(&rt.state).is_some());
                if let Some(dir) = std::env::var_os("BUD_HOME_ROUTINES_QA_IMAGES") {
                    let path = std::path::PathBuf::from(dir)
                        .join(format!("routine-form-long-{theme}-{mode}-{}.png", size.0));
                    let physical = (size.0 as u32, size.1 as u32);
                    let pixels = crate::cpu_frame(&mut rt, physical).unwrap();
                    rune::render::write_png(&path, physical.0, physical.1, &pixels).unwrap();
                }
            }
        }
    }
}

#[test]
fn routine_operation_error_stays_with_the_affected_row_and_detail() {
    for size in [(720.0, 510.0), (1120.0, 780.0)] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s.settings_errors.insert(
                    operation_scope("daily"),
                    "Could not pause. Try again.".into(),
                );
                s
            })
            .headless_runtime(size, rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        assert!(rt.find("daily/routine-error-daily").is_some());
        assert!(rt.find("weekly/routine-error-weekly").is_none());
        assert!(rt.find("daily/routine-toggle").is_some());
        assert!(rt.state.error.is_none());
        if let Some(dir) = std::env::var_os("BUD_HOME_ROUTINES_QA_IMAGES") {
            let path =
                std::path::PathBuf::from(dir).join(format!("routine-local-error-{}.png", size.0));
            let physical = (size.0 as u32, size.1 as u32);
            let pixels = crate::cpu_frame(&mut rt, physical).unwrap();
            rune::render::write_png(&path, physical.0, physical.1, &pixels).unwrap();
        }
        rt.click("routine-open-daily");
        rt.frame(0.0);
        assert!(rt.find("routine-error-daily").is_some());
        rt.click("Settings");
        rt.frame(0.0);
        assert!(rt.find("routine-error-daily").is_none());
        assert!(rt.state.error.is_none());
    }
}

#[test]
fn routine_failed_pause_can_retry_without_claiming_success_or_global_error() {
    use std::io::{BufRead, BufReader, Write};
    use std::time::{Duration, Instant};
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let respond = |expect: &str, status: &str, body: &str| {
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("missing fixture request: {e}"),
            }
        };
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(line.starts_with(expect), "unexpected request: {line}");
        while line != "\r\n" {
            line.clear();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        }
        write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    };
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let _guard = tokio.enter();
    let app = crate::app();
    let handle = app.handle();
    let api = crate::api::Api::approval_fixture(listener.local_addr().unwrap());
    let mut rt = app
        .init(move || {
            let mut s = State::with_handle(handle);
            preview(&mut s);
            s.api = Some(api);
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    let scope = operation_scope("daily");
    rt.click("daily/routine-toggle");
    assert!(rt.state.settings_pending.contains(&scope));
    respond(
        "POST /routines/daily/pause ",
        "503 Service Unavailable",
        "{}",
    );
    while rt.state.busy {
        assert!(Instant::now() < deadline);
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        routine_by_id(&rt.state, "daily").unwrap()["status"],
        "active"
    );
    assert!(rt.state.settings_errors.contains_key(&scope));
    assert!(rt.state.error.is_none());
    assert!(rt.find("routine-error-daily").is_some());
    rt.click("daily/routine-toggle");
    assert!(rt.state.settings_pending.contains(&scope));
    respond("POST /routines/daily/pause ", "200 OK", "{}");
    let mut doc = rt.state.doc("routines").clone();
    doc["routines"][0]["status"] = json!("paused");
    respond("GET /routines ", "200 OK", &doc.to_string());
    while rt.state.busy {
        assert!(Instant::now() < deadline);
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        routine_by_id(&rt.state, "daily").unwrap()["status"],
        "paused"
    );
    assert!(!rt.state.settings_errors.contains_key(&scope));
    assert!(rt.find("routine-error-daily").is_none());
    assert!(rt.state.error.is_none());
}
