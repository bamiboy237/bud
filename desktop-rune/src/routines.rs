use reqwest::Method;
use rune::{El, col, row};
use serde_json::json;
use uuid::Uuid;

use crate::{
    state::{State, items, string},
    theme::{
        BODY, LABEL, META, TITLE, Theme, button, content, hairline, input, label, paragraph, space,
        toggle,
    },
};

const FIELDS: [&str; 5] = [
    "routine-title",
    "routine-prompt",
    "routine-cron",
    "routine-timezone",
    "routine-skill",
];

pub fn view(s: &State, t: Theme) -> El {
    let mut body = content(640.0).pt(44.0).gap(20.0).child(
        row()
            .w_full()
            .items_center()
            .child(label("Routines", TITLE, t.ink))
            .child(space())
            .child(
                button(
                    if s.form_open { "Cancel" } else { "New routine" },
                    t,
                    !s.form_open,
                )
                .on_press(|s: &mut State| s.form_open = !s.form_open),
            ),
    );
    if s.form_open {
        body = body.child(form(s, t).key("routine-form"));
    }
    let doc = s.doc("routines");
    let records = items(&doc["routines"]);
    if records.is_empty() {
        body = body.child(label(
            if doc.is_null() {
                "Loading routines…"
            } else {
                "No routines yet."
            },
            BODY,
            t.secondary,
        ));
    }
    body = body.children(records.iter().map(|routine| {
        let id = string(routine, "routine_id");
        let status = string(routine, "status");
        let active = status == "active";
        let reason = string(routine, "pause_reason");
        let latest = &routine["latest_occurrence"];
        let uncertain = reason == "uncertain"
            || latest["execution_status"] == "needs_review"
            || latest["delivery_status"] == "needs_review";
        let shown_status = if uncertain {
            "Delivery or execution needs review"
        } else {
            routine["active_occurrence"]["execution_status"]
                .as_str()
                .unwrap_or(status)
        };
        let toggle_path = format!("routines/{id}/{}", if active { "pause" } else { "resume" });
        let run = format!("routines/{id}/run-now");
        let run_key = id.to_owned();
        col().key(id).gap(9.0).child(hairline(t)).child(
            row()
                .gap(10.0)
                .items_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(
                            label(string(routine, "title"), LABEL, t.ink)
                                .w_full()
                                .wrap(),
                        )
                        .child(
                            label(
                                format!(
                                    "{} · {} · {}",
                                    shown_status.replace('_', " "),
                                    string(routine, "cron"),
                                    string(routine, "timezone")
                                ),
                                META,
                                t.secondary,
                            )
                            .w_full()
                            .wrap(),
                        ),
                )
                .child(
                    (if uncertain && !active {
                        button("Acknowledge and resume", t, false)
                    } else {
                        toggle(&format!("Enable {}", string(routine, "title")), active, t)
                    })
                    .disabled(s.busy)
                    .on_press(move |s: &mut State| {
                        let body = uncertain.then_some(json!({"acknowledge_uncertain": true}));
                        s.mutate(
                            Method::POST,
                            &toggle_path,
                            body,
                            Some("routines"),
                            |_, _, _| {},
                        )
                    }),
                )
                .child(
                    button("Run now", t, false)
                        .disabled(s.busy || uncertain)
                        .on_press(move |s: &mut State| {
                            let id = s
                                .routine_triggers
                                .entry(run_key.clone())
                                .or_insert_with(|| Uuid::new_v4().simple().to_string());
                            let body = json!({"trigger_id": id});
                            let key = run_key.clone();
                            s.mutate(
                                Method::POST,
                                &run,
                                Some(body),
                                Some("routines"),
                                move |s, _, _| {
                                    s.routine_triggers.remove(&key);
                                },
                            );
                        }),
                ),
        )
    }));
    crate::scroll(body)
}

fn form(s: &State, t: Theme) -> El {
    let field_row = |key, name, hint| {
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(5.0)
            .child(label(name, META, t.secondary))
            .child(input(s, key, hint, t).single_line().w_full())
    };
    col().w_full().padding(15.0).gap(11.0).radius(10.0).fill(t.card).border(1.0, t.rule)
        .child(label("New routine", LABEL, t.ink))
        .child(field_row(FIELDS[0], "Name", "Weekly research brief"))
        .child(input(s, FIELDS[1], "What should Bud do?", t).w_full().min_h(69.0))
        .child(row().w_full().gap(8.0)
            .child(field_row(FIELDS[2], "Schedule · cron", "0 9 * * 1"))
            .child(field_row(FIELDS[3], "Time zone", "UTC"))
            .child(field_row(FIELDS[4], "Skill", "research")))
        .child(paragraph("Cron uses five fields: minute, hour, day of month, month, and day of week.", t.secondary))
        .child(row().justify_end().child(button("Create routine", t, true).disabled(s.busy ||
            FIELDS[..3].iter().any(|key| s.field(key).is_empty()))
            .on_press(|s: &mut State| {
                let fallback = |key, default| { let value = s.field(key); if value.is_empty() { default } else { value } };
                let body = json!({"feed_id":s.primary_session, "title":s.field(FIELDS[0]), "prompt":s.field(FIELDS[1]),
                    "cron":s.field(FIELDS[2]), "timezone":fallback(FIELDS[3], "UTC"), "skill":fallback(FIELDS[4], "research")});
                s.mutate(Method::POST, "routines", Some(body), Some("routines"), |s, _, _| {
                    s.form_open = false;
                    s.clear_fields(&FIELDS);
                    s.load("home");
                });
            })))
}
