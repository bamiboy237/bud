use chrono::DateTime;
use rune::{El, ScrollSpec, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    actions::{ComponentAction, answer_path, dispatch, origin_json},
    cards::{approval_button, approve_reviewed, can_approve, review_details, reviewable},
    schema::{PhotoEntry, bounded, safe_rel_path},
    state::{State, items, string},
    theme::{
        CARD_HEAD, ICON_USER, LABEL, META, MICRO, Theme, action, button, card, catalog_ghost_icon,
        catalog_icon, copy_icon, hairline, icon, inline, input, label, paragraph,
    },
};

fn heading(symbol: El, title: &str, t: Theme) -> El {
    row().w_full().items_center().gap(8.0).child(symbol).child(
        label(title, CARD_HEAD, t.ink)
            .grow(1.0)
            .min_w(0.0)
            .wrap_anywhere(),
    )
}

fn panel(id: &str, t: Theme) -> El {
    card(t)
        .key(format!("approval-{id}"))
        .w_full()
        .max_w(520.0)
        .radius(t.radius.card)
        .gap(8.0)
}

fn warm(light: &str, dark: rune::Color, t: Theme) -> rune::Color {
    if t.dark {
        dark
    } else {
        rune::color::hex(light).expect("Stitch color")
    }
}

fn calendar_tile(date: Option<DateTime<chrono::FixedOffset>>, t: Theme) -> El {
    let date = date.map(|date| {
        (
            date.format("%b").to_string().to_uppercase(),
            date.format("%-d").to_string(),
        )
    });
    let Some((month, day)) = date else {
        return row()
            .size(32.0, 32.0)
            .center()
            .radius(8.0)
            .fill(t.fill)
            .child(catalog_icon("calendar", t.icon.md, t.secondary));
    };
    col()
        .size(32.0, 32.0)
        .shrink_by(0.0)
        .clip_rounded(8.0)
        .fill(warm("#F7F6F2", t.fill, t))
        .child(
            row()
                .w_full()
                .h(10.0)
                .center()
                .fill(warm("#A94942", t.error, t))
                .child(label(
                    month,
                    rune::tok::TextStyle::new(8.0, 700.0).lh(10.0),
                    rune::Color::WHITE,
                )),
        )
        .child(
            row()
                .w_full()
                .h(22.0)
                .center()
                .child(label(day, LABEL, t.ink)),
        )
}

pub fn approval(s: &State, item: &Value, t: Theme) -> Option<El> {
    if !s.snapshot.pending_approvals.contains(item)
        || item["require_full_preview"] == true
        || item["review"]["require_full_preview"] == true
    {
        return None;
    }
    match string(item, "tool") {
        "ask_user" => contact(s, item, t),
        "create_event" | "GOOGLECALENDAR_CREATE_EVENT" => event(s, item, t),
        "list_events" | "GOOGLECALENDAR_EVENTS_LIST" => {
            if !reviewable(item) {
                return None;
            }
            let args = &item["args"];
            let (start, end) = if item["tool"] == "list_events" {
                ("start", "end")
            } else {
                ("time_min", "time_max")
            };
            let date = DateTime::parse_from_rfc3339(string(args, start)).ok();
            let mut body = panel(string(item, "approval_id"), t)
                .max_w(420.0)
                .padding(12.0)
                .child(
                    row()
                        .w_full()
                        .gap(7.0)
                        .items_center()
                        .child(calendar_tile(date, t))
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(3.0)
                                .child(
                                    label("Allow Calendar access?", CARD_HEAD, t.ink)
                                        .wrap_anywhere(),
                                )
                                .child(
                                    label(
                                        "Bud needs to check your availability.",
                                        META,
                                        t.secondary,
                                    )
                                    .wrap_anywhere(),
                                ),
                        ),
                );
            let scope = event_time(string(args, start), string(args, end))?;
            body = body.child(
                label(scope, META, t.ink)
                    .w_full()
                    .wrap_anywhere()
                    .selectable(true),
            );
            for (key, title) in [("calendar_id", "Calendar"), ("timezone", "Time zone")] {
                if let Some(value) = args[key].as_str() {
                    body = body.child(
                        label(format!("{title}: {value}"), META, t.secondary)
                            .w_full()
                            .wrap_anywhere()
                            .selectable(true),
                    );
                }
            }
            if let Some(max) = args["max_results"].as_u64() {
                body = body.child(label(format!("Up to {max} results"), META, t.secondary));
            }
            if args["single_events"] == true {
                body = body.child(label(
                    "Include individual recurring events",
                    META,
                    t.secondary,
                ));
            }
            Some(review_details(body, item, t).child(decision_buttons(
                s,
                item,
                "Allow once",
                "Don’t allow",
                None,
                t,
            )))
        }
        _ => None,
    }
}

fn contact(s: &State, item: &Value, t: Theme) -> Option<El> {
    let id = string(item, "approval_id");
    answer_path(s, &s.session, id)?;
    let [question] = items(&item["args"]["questions"]) else {
        return None;
    };
    let header = string(question, "header");
    let options = items(&question["options"]);
    if !matches!(
        header.trim().to_ascii_lowercase().as_str(),
        "contact" | "recipient" | "who" | "which contact" | "send to"
    ) || question["multi_select"] == true
        || !(2..=6).contains(&options.len())
        || !bounded(string(question, "question"), 500)
    {
        return None;
    }
    let key = format!("recipient-{id}");
    let mut prompt = col()
        .w_full()
        .gap(8.0)
        .child(paragraph(string(question, "question"), t.ink));
    if let Some(context) = question["context"].as_str() {
        prompt = prompt.child(paragraph(context, t.secondary));
    }
    let mut body = panel(id, t).max_w(356.0).padding(6.0).gap(2.0);
    let mut seen = std::collections::HashSet::new();
    for (index, option) in options.iter().enumerate() {
        let name = string(option, "label");
        if !bounded(name, 80) || !seen.insert(name) {
            return None;
        }
        let initials: String = name
            .split_whitespace()
            .filter_map(|p| p.chars().next())
            .take(2)
            .collect();
        let detail = string(option, "description");
        let mut copy = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(label(name, LABEL, t.ink).wrap_anywhere());
        if !detail.is_empty() {
            copy = copy.child(label(detail, META, t.secondary).wrap_anywhere());
        }
        let choice = action(&format!("Choose {name}, {detail}"), t)
            .key(format!("{key}-{index}"))
            .w_full()
            .min_h(44.0)
            .radius(8.0)
            .gap(7.0)
            .padding(6.0)
            .child(
                row()
                    .size(32.0, 32.0)
                    .shrink_by(0.0)
                    .center()
                    .radius(16.0)
                    .fill(warm("#EFECE5", t.fill, t))
                    .child(label(initials, META, t.secondary)),
            )
            .child(copy)
            .child(catalog_icon("chevron-right", 14.0, t.secondary));
        body = body.child(answer_button(
            choice,
            s,
            item,
            json!({"header":header, "selected":[name]}),
        ));
    }
    let custom = s.field(&key);
    let submit = button("Continue", t, true).key(format!("{key}-submit"));
    let custom_key = format!("{key}-custom");
    body = body.child(hairline(t));
    if s.flags.contains(&custom_key) {
        body = body
            .child(
                input(s, key.clone(), "Someone else", t)
                    .w_full()
                    .single_line()
                    .max_len(2000),
            )
            .child(
                answer_button(
                    submit,
                    s,
                    item,
                    json!({"header":header, "selected":[], "custom":custom}),
                )
                .disabled(s.busy || custom.trim().is_empty()),
            );
    } else {
        body = body.child(
            action("Someone else", t)
                .key(custom_key.clone())
                .w_full()
                .min_h(40.0)
                .px(8.0)
                .gap(7.0)
                .child(icon(ICON_USER, t.secondary))
                .child(label("Someone else", LABEL, t.ink))
                .on_press(move |st: &mut State, tx: &mut Tx| {
                    st.flags.insert(custom_key.clone());
                    tx.focus(key.clone(), false);
                }),
        );
    }
    Some(prompt.child(body))
}

fn answer_button(el: El, s: &State, item: &Value, answer: Value) -> El {
    let session = s.session.clone();
    let request = item.clone();
    el.disabled(s.busy || s.approval_in_flight.is_some())
        .press_on_return()
        .on_press(move |st: &mut State, tx: &mut Tx| {
            if !st.busy && st.session == session && st.snapshot.pending_approvals.contains(&request)
            {
                dispatch(
                    st,
                    tx,
                    ComponentAction::SubmitQuestion {
                        session: session.clone(),
                        approval_id: string(&request, "approval_id").to_owned(),
                        payload: json!({"answers":[answer], "origin":origin_json()}),
                    },
                );
            }
        })
}

fn decision_buttons(
    s: &State,
    item: &Value,
    yes: &str,
    no: &str,
    extra: Option<El>,
    t: Theme,
) -> El {
    let id = string(item, "approval_id");
    let request = item.clone();
    let session = s.session.clone();
    let cancel = inline(no, t)
        .h(28.0)
        .key(format!("decision-cancel-{id}"))
        .disabled(s.busy || s.approval_in_flight.is_some())
        .press_on_return()
        .on_press(move |st: &mut State, tx: &mut Tx| {
            if !st.busy
                && st.approval_in_flight.is_none()
                && st.session == session
                && st.snapshot.pending_approvals.contains(&request)
            {
                dispatch(
                    st,
                    tx,
                    ComponentAction::DeclineAction {
                        session: session.clone(),
                        approval_id: string(&request, "approval_id").to_owned(),
                    },
                );
            }
        });
    let session = s.session.clone();
    let request = item.clone();
    let confirm = approval_button(yes, t, can_approve(s, item))
        .h(28.0)
        .key(format!("decision-confirm-{id}"))
        .press_on_return()
        .on_press(move |st: &mut State, tx: &mut Tx| {
            if !st
                .flags
                .contains(&format!("change-time-{}", string(&request, "approval_id")))
            {
                approve_reviewed(st, tx, &session, &request, false);
            }
        });
    let mut actions = row()
        .key(format!("decision-actions-{id}"))
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(8.0);
    if let Some(extra) = extra {
        actions = actions.child(extra).child(crate::theme::space());
    } else {
        actions = actions.justify_end();
    }
    actions.child(cancel).child(confirm)
}

fn event_time(start: &str, end: &str) -> Option<String> {
    let start = DateTime::parse_from_rfc3339(start).ok()?;
    let end = DateTime::parse_from_rfc3339(end).ok()?;
    if start >= end {
        return None;
    }
    let clock = |dt: &DateTime<chrono::FixedOffset>| {
        dt.format(if dt.timestamp_subsec_nanos() != 0 {
            "%-I:%M:%S%.f %p"
        } else if dt.timestamp() % 60 == 0 {
            "%-I:%M %p"
        } else {
            "%-I:%M:%S %p"
        })
        .to_string()
    };
    let date = "%a, %b %-d, %Y";
    if start.date_naive() == end.date_naive() && start.offset() == end.offset() {
        Some(format!(
            "{} · {} – {} {}",
            start.format(date),
            clock(&start),
            clock(&end),
            end.offset()
        ))
    } else {
        Some(format!(
            "{} · {} {} – {} · {} {}",
            start.format(date),
            clock(&start),
            start.offset(),
            end.format(date),
            clock(&end),
            end.offset()
        ))
    }
}

fn event(s: &State, item: &Value, t: Theme) -> Option<El> {
    let id = string(item, "approval_id");
    let args = &item["args"];
    let simulated = item["tool"] == "create_event";
    let (title, start, end) = if simulated {
        ("title", "start", "end")
    } else {
        ("summary", "start_datetime", "end_datetime")
    };
    let when = event_time(string(args, start), string(args, end))?;
    let name = args[title].as_str().filter(|v| !v.trim().is_empty())?;
    let attendees = args["attendees"]
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<Vec<_>>>()?;
    let header = row()
        .w_full()
        .px(12.0)
        .py(8.0)
        .items_center()
        .gap(8.0)
        .fill(t.well)
        .child(calendar_tile(
            DateTime::parse_from_rfc3339(string(args, start)).ok(),
            t,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(label(
                    if simulated {
                        "Simulated Calendar"
                    } else {
                        "Calendar"
                    },
                    LABEL,
                    t.ink,
                ))
                .child(label("Proposed event", MICRO, t.secondary)),
        );
    let mut event_details = col()
        .w_full()
        .gap(4.0)
        .child(
            label(name, CARD_HEAD, t.ink)
                .w_full()
                .wrap_anywhere()
                .selectable(true),
        )
        .child(
            label(when, META, t.secondary)
                .w_full()
                .wrap_anywhere()
                .selectable(true),
        );
    let calendar = if simulated {
        args["timezone"]
            .as_str()
            .unwrap_or("America/Chicago")
            .to_owned()
    } else {
        if args["create_meeting_room"] != false || args["exclude_organizer"] != true {
            return None;
        }
        format!(
            "{} · {}",
            args["calendar_id"].as_str()?,
            args["timezone"].as_str()?
        )
    };
    event_details =
        event_details.child(label(calendar, MICRO, t.secondary).w_full().wrap_anywhere());
    if let Some(location) = args["location"]
        .as_str()
        .filter(|location| !location.trim().is_empty())
    {
        event_details = event_details.child(
            label(location, META, t.secondary)
                .w_full()
                .wrap_anywhere()
                .selectable(true),
        );
    }
    event_details = event_details.child(
        paragraph(
            if attendees.is_empty() {
                "No guests".to_owned()
            } else {
                format!("Guests: {}", attendees.join(", "))
            },
            t.ink,
        )
        .selectable(true),
    );
    if let Some(description) = args["description"].as_str().filter(|text| !text.is_empty()) {
        event_details = event_details.child(
            col()
                .key(format!("event-description-{id}"))
                .w_full()
                .gap(2.0)
                .child(label("Description", META, t.secondary))
                .child(
                    col()
                        .key(format!("event-description-scroll-{id}"))
                        .w_full()
                        .max_h(if t.short_viewport { 100.0 } else { 180.0 })
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .scroll_edge_fade(16.0)
                        .child(paragraph(description, t.prose).selectable(true)),
                ),
        );
    }
    if !simulated {
        let updates = match args["send_updates"].as_str()? {
            "all" => "Notify all guests",
            "externalOnly" => "Notify external guests only",
            "none" => "No guest notifications",
            _ => return None,
        };
        event_details = event_details.child(label(updates, META, t.secondary).wrap_anywhere());
    }
    let shell = panel(id, t)
        .max_w(480.0)
        .gap(0.0)
        .clip_rounded(t.radius.card)
        .child(header);
    let body = review_details(
        col().w_full().padding(12.0).gap(8.0).child(event_details),
        item,
        t,
    );
    let change = format!("change-time-{id}");
    let field = format!("revise-{id}");
    if !s.flags.contains(&change) && s.field(&field).is_empty() {
        return Some(
            shell.child(
                body.child(decision_buttons(
                    s,
                    item,
                    "Add to Calendar",
                    "Cancel",
                    Some(
                        inline("Change time", t)
                            .h(28.0)
                            .key(change.clone())
                            .press_on_return()
                            .disabled(s.busy || s.approval_in_flight.is_some())
                            .on_press(move |st: &mut State, tx: &mut Tx| {
                                st.flags.insert(change.clone());
                                tx.focus(field.clone(), false);
                            }),
                    ),
                    t,
                )),
            ),
        );
    }
    let session = s.session.clone();
    let request = item.clone();
    let reset = [change.clone(), field.clone()];
    Some(
        shell.child(
            body.child(
                input(s, field.clone(), "Preferred date and time", t)
                    .single_line()
                    .max_len(500)
                    .w_full(),
            )
            .child(
                row()
                    .w_full()
                    .flex_wrap()
                    .justify_end()
                    .gap(8.0)
                    .child(
                        catalog_ghost_icon(
                            format!("time-back-{id}"),
                            "Back to proposed event",
                            "chevron-left",
                            t,
                        )
                        .disabled(s.busy)
                        .on_press(move |st: &mut State| {
                            st.flags.remove(&reset[0]);
                            st.fields.remove(&reset[1]);
                        }),
                    )
                    .child(
                        approval_button(
                            "Request new time",
                            t,
                            !s.busy
                                && s.approval_in_flight.is_none()
                                && !s.field(&field).is_empty(),
                        )
                        .key(format!("time-submit-{id}"))
                        .press_on_return()
                        .on_press(move |st: &mut State, tx: &mut Tx| {
                            let value = st.field(&field);
                            if !value.is_empty()
                                && !st.busy
                                && st.session == session
                                && st.snapshot.pending_approvals.contains(&request)
                            {
                                let text = format!(
                                    "Please propose a different time for this event: {value}"
                                );
                                dispatch(
                                    st,
                                    tx,
                                    ComponentAction::ReviseAction {
                                        session: session.clone(),
                                        approval_id: string(&request, "approval_id").to_owned(),
                                        text,
                                        clear_keys: vec![change.clone(), field.clone()],
                                    },
                                );
                            }
                        }),
                    ),
            ),
        ),
    )
}

fn receipt_title(receipt: &Value) -> Option<&'static str> {
    match (
        string(receipt, "label"),
        string(receipt, "decision"),
        string(receipt, "status"),
    ) {
        ("Create event", "approved", "confirmed") => Some("Added to your simulated Calendar"),
        ("Googlecalendar create event", "approved", "confirmed") => Some("Added to your Calendar"),
        ("List events" | "Googlecalendar events list", "denied", "denied") => {
            Some("Calendar access declined")
        }
        _ => None,
    }
}

pub fn receipt(s: &State, receipt: &Value, t: Theme) -> Option<El> {
    let title = receipt_title(receipt)?;
    let denied = receipt["decision"] == "denied";
    let id = string(receipt, "approval_id");
    let mut body = card(t)
        .key(format!("receipt-{id}"))
        .padding(8.0)
        .max_w(400.0)
        .gap(8.0)
        .child(heading(
            if denied {
                catalog_icon("lock", t.icon.md, t.secondary)
            } else {
                crate::theme::confirmed_receipt_icon(
                    s,
                    &format!("receipt-{id}"),
                    t.icon.md,
                    t.good,
                    t,
                )
            },
            title,
            t,
        ));
    if let Ok(at) = DateTime::parse_from_rfc3339(string(receipt, "decided_at")) {
        body = body.child(
            label(
                format!("Decision · {}", at.format("%b %-d, %Y · %-I:%M %p %:z")),
                META,
                t.secondary,
            )
            .wrap_anywhere(),
        );
    }
    if denied && !s.in_activity() {
        let key = format!("manual-time-{id}");
        body = body
            .child(
                input(s, key.clone(), "What time works for you?", t)
                    .single_line()
                    .w_full()
                    .max_len(500),
            )
            .child(
                button("Use in chat", t, false)
                    .key(format!("manual-draft-{id}"))
                    .disabled(s.field(&key).is_empty())
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        let prompt = format!(
                            "Without checking Calendar, use this time: {}",
                            st.field(&key)
                        );
                        dispatch(st, tx, ComponentAction::AddToDraft { prompt });
                    }),
            );
    }
    Some(body)
}

fn photo_count(count: usize) -> String {
    format!("{count} photo{}", if count == 1 { "" } else { "s" })
}

pub(crate) fn photo_review_key(s: &State, group: &str) -> String {
    format!("share-{}-{group}", s.session)
}

fn photos_back(key: &str, t: Theme) -> El {
    let handoff = key.to_owned();
    catalog_ghost_icon(
        format!("{key}-back"),
        "Back to selected photos",
        "chevron-left",
        t,
    )
    .press_on_return()
    .on_press(move |st: &mut State, tx: &mut Tx| {
        // Return to the original selection. The exact path selection and
        // the manual draft remain unchanged unless Cancel was requested.
        st.flags.remove(&handoff);
        st.flags.remove(&format!("{handoff}-cancelled"));
        let review = format!("{handoff}-review");
        tx.focus(&review, true);
        tx.scroll_into_view(review);
    })
}

pub fn photo_handoff(
    s: &State,
    group: &str,
    photos: &[PhotoEntry],
    selected: &[String],
    t: Theme,
) -> El {
    let mut paths = Vec::new();
    for photo in photos {
        if selected.contains(&photo.path)
            && safe_rel_path(&photo.path)
            && !paths.contains(&photo.path)
        {
            paths.push(photo.path.clone());
        }
    }
    let key = photo_review_key(s, group);
    let count = photo_count(paths.len());
    let open = key.clone();
    if !s.flags.contains(&key) {
        let review = button(format!("Review {count}"), t, false)
            .key(format!("{key}-review"))
            .disabled(paths.is_empty())
            .press_on_return()
            .on_press(move |st: &mut State, tx: &mut Tx| {
                st.flags.remove(&format!("{open}-cancelled"));
                st.flags.insert(open.clone());
                let back = format!("{open}-back");
                tx.focus(&back, true);
                tx.scroll_into_view(back);
            });
        if s.flags.contains(&format!("{key}-cancelled")) {
            return card(t)
                .key(format!("{key}-cancelled-card"))
                .w_full()
                .max_w(520.0)
                .padding(12.0)
                .gap(8.0)
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(8.0)
                        .child(photos_back(&key, t))
                        .child(
                            label("Nothing was sent", CARD_HEAD, t.ink)
                                .grow(1.0)
                                .min_w(0.0)
                                .wrap_anywhere(),
                        ),
                )
                .child(row().w_full().justify_end().child(review));
        }
        return review;
    }
    let recipient = format!("{key}-recipient");
    let channel = format!("{key}-channel");
    let caption = format!("{key}-caption");
    let mut body = card(t)
        .key(key.clone())
        .w_full()
        .max_w(520.0)
        .padding(12.0)
        .gap(8.0)
        .child(
            row()
                .key(format!("{key}-heading"))
                .w_full()
                .items_center()
                .gap(8.0)
                .child(photos_back(&key, t))
                .child(
                    label(format!("Share {count} manually"), CARD_HEAD, t.ink)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere(),
                ),
        )
        .child(
            row()
                .key(format!("{key}-envelope"))
                .w_full()
                .gap(8.0)
                .child(
                    col()
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(label("Recipient", META, t.secondary))
                        .child(
                            input(s, recipient.clone(), "Recipient", t)
                                .single_line()
                                .max_len(160)
                                .w_full(),
                        ),
                )
                .child(
                    col()
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(label("Channel", META, t.secondary))
                        .child(
                            input(s, channel.clone(), "Email or messaging app", t)
                                .single_line()
                                .max_len(100)
                                .w_full(),
                        ),
                ),
        );
    // These are exact workspace paths, not rendered images. Present a real
    // file list and allow the person to inspect them in their chosen apps.
    let mut files = col()
        .key(format!("{key}-file-list"))
        .w_full()
        .max_h(if t.short_viewport { 132.0 } else { 224.0 })
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(16.0)
        .gap(4.0);
    if paths.is_empty() {
        files = files.child(label("No photos selected", META, t.secondary));
    }
    for (index, path) in paths.iter().enumerate() {
        let open_path = path.clone();
        let reveal_path = path.clone();
        let locked = s.busy || s.approval_in_flight.is_some();
        files = files.child(
            row()
                .key(format!("{key}-file-{index}"))
                .w_full()
                .min_h(36.0)
                .items_center()
                .gap(4.0)
                .radius(t.radius.sm)
                .fill(t.well)
                .px(8.0)
                .py(2.0)
                .child(
                    label(path, META, t.ink)
                        .key(format!("{key}-path-{index}"))
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere()
                        .selectable(true),
                )
                .child(
                    catalog_ghost_icon(
                        format!("{key}-open-{index}"),
                        format!("Open {path}"),
                        "external-link",
                        t,
                    )
                    .press_on_return()
                    .disabled(locked)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::OpenWorkspaceFile {
                                path: open_path.clone(),
                            },
                        );
                    }),
                )
                .child(
                    catalog_ghost_icon(
                        format!("{key}-reveal-{index}"),
                        format!("Show {path} in Finder"),
                        "folder-open",
                        t,
                    )
                    .press_on_return()
                    .disabled(locked)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::RevealInFinder {
                                path: reveal_path.clone(),
                            },
                        );
                    }),
                ),
        );
    }
    body = body
        .child(
            col()
                .key(format!("{key}-files"))
                .w_full()
                .gap(4.0)
                .child(label("Selected files", META, t.secondary))
                .child(files),
        )
        .child(
            col()
                .key(format!("{key}-caption-field"))
                .w_full()
                .gap(4.0)
                .child(label("Caption", META, t.secondary))
                .child(
                    rune::auto_grow(
                        input(s, caption.clone(), "Caption", t)
                            .max_len(2000)
                            .wrap_anywhere()
                            .w_full(),
                        1,
                        if t.short_viewport { 3 } else { 6 },
                    )
                    .key(format!("{key}-caption-viewport"))
                    .scroll_edge_fade(16.0),
                ),
        );
    let copied = format!("{key}-copy");
    let cancel_copy = copied.clone();
    let fields = [recipient, channel, caption.clone()];
    body.child(
        row()
            .key(format!("{key}-actions"))
            .w_full()
            .items_center()
            .gap(8.0)
            .child(
                catalog_ghost_icon(format!("{key}-cancel"), "Cancel photo handoff", "x", t)
                    .press_on_return()
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        st.flags.remove(&open);
                        st.flags.insert(format!("{open}-cancelled"));
                        for field in &fields {
                            st.fields.remove(field);
                        }
                        st.clear_copied(&cancel_copy);
                        tx.focus(format!("{open}-back"), true);
                    }),
            )
            .child(crate::theme::space())
            .child(
                copy_icon(s, &copied, "Copy caption", t)
                    .key(copied.clone())
                    .disabled(paths.is_empty() || s.field(&caption).is_empty())
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        let text = st.field(&caption).to_owned();
                        dispatch(
                            st,
                            tx,
                            ComponentAction::CopyText {
                                block_id: copied.clone(),
                                text,
                            },
                        );
                    }),
            ),
    )
}

pub fn preview(s: &mut State) {
    crate::home::preview(s);
    s.page = crate::state::Page::Chat;
    s.snapshot.pending_approvals = vec![json!({"approval_id":"meeting","tool":"create_event",
        "args":{"title":"Northwind handoff","start":"2026-12-18T14:00:00-06:00",
            "end":"2026-12-18T14:30:00-06:00","timezone":"America/Chicago","attendees":["jordan@example.com"]}})];
}

pub fn preview_application_access(s: &mut State) {
    crate::questions::preview_chat(
        s,
        "Calendar availability",
        "Find a time for lunch with Alex next Thursday.",
    );
    s.snapshot.pending_approvals.push(json!({
        "approval_id": "availability", "tool": "list_events",
        "args": {"start":"2026-12-17T12:00:00-06:00","end":"2026-12-17T14:00:00-06:00"}
    }));
}

pub fn preview_application_access_granted(s: &mut State) {
    preview_application_access(s);
    s.snapshot.pending_approvals = vec![json!({
        "approval_id":"lunch", "tool":"create_event",
        "args":{"title":"Lunch with Alex","start":"2026-12-17T12:30:00-06:00",
            "end":"2026-12-17T13:30:00-06:00","timezone":"America/Chicago","attendees":[]}
    })];
    crate::questions::preview_turn(
        s,
        "assistant",
        "You’re free at 12:30 PM. Should I add lunch to your Calendar?",
        Vec::new(),
    );
}

pub fn preview_event_added(s: &mut State) {
    preview_application_access(s);
    s.snapshot.pending_approvals.clear();
    crate::questions::preview_turn(
        s,
        "assistant",
        "Lunch with Alex, Thursday, December 17, 12:30–1:30 PM.",
        vec![json!({
            "approval_id":"lunch", "label":"Create event", "decision":"approved", "status":"confirmed"
        })],
    );
}

pub fn preview_permission_declined(s: &mut State) {
    preview_application_access(s);
    s.snapshot.pending_approvals.clear();
    crate::questions::preview_turn(
        s,
        "assistant",
        "",
        vec![json!({
            "approval_id":"availability", "label":"List events", "decision":"denied", "status":"denied"
        })],
    );
}

fn preview_photos(s: &mut State) {
    crate::questions::preview_chat(
        s,
        "Saturday photos",
        "Send the photos from Saturday to Alex.",
    );
    s.snapshot.surfaces = vec![json!({
        "surface_id":"saturday", "title":"Saturday photos", "surface":"chat", "status":"awaiting_input",
        "root":{"kind":"photo_collection", "items":(1..=6).map(|i| json!({
            "title":format!("Photo {i}"), "path":format!("Saturday/IMG_000{i}.jpg"), "selected":true
        })).collect::<Vec<_>>()}
    })];
}

pub fn preview_photo_review(s: &mut State) {
    preview_photos(s);
    let key = format!("share-{}-saturday-photos-1", s.session);
    s.flags.insert(key.clone());
    for (field, value) in [
        ("recipient", "Alex Morgan"),
        ("channel", "Messages"),
        ("caption", "Here are the photos from Saturday!"),
    ] {
        s.fields
            .insert(format!("{key}-{field}"), rune::TextEdit::new(value));
    }
}

pub fn preview_no_photo_receipt(s: &mut State) {
    preview_photos(s);
    s.snapshot.surfaces.clear();
    crate::questions::preview_turn(s, "assistant", "6 photos ready to share.", Vec::new());
}

pub fn preview_photo_cancelled(s: &mut State) {
    preview_photos(s);
    s.flags.insert(format!(
        "{}-cancelled",
        photo_review_key(s, "saturday-photos-1")
    ));
}

#[test]
fn changing_time_never_confirms_and_full_preview_cannot_be_bypassed() {
    let mut s = State::default();
    preview(&mut s);
    let mut rt = crate::app()
        .init(move || s)
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.frame(0.0);
    rt.click("change-time-meeting");
    assert!(rt.find("decision-confirm-meeting").is_none());
    assert!(rt.find("time-submit-meeting").is_some());
    rt.click("time-back-meeting");
    assert!(rt.find("decision-confirm-meeting").is_some());
    rt.update(|s, _| s.snapshot.pending_approvals[0]["require_full_preview"] = json!(true));
    rt.frame(0.1);
    assert!(rt.find("decision-confirm-meeting").is_none());
    assert!(rt.find("full-preview-meeting").is_some());
    assert!(
        receipt_title(&json!({"label":"Create event","decision":"approved","status":"unknown"}))
            .is_none()
    );
}

#[test]
fn contact_choice_does_not_offer_send_or_approve() {
    let mut s = State::default();
    crate::questions::preview(&mut s);
    s.snapshot.pending_approvals[0]["args"]["questions"][0]["header"] = json!("Recipient");
    let mut rt = crate::app()
        .init(move || s)
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.frame(0.0);
    assert!(rt.find("recipient-deck-audience-0").is_some());
    assert!(rt.find("recipient-deck-audience-submit").is_none());
    rt.click("recipient-deck-audience-custom");
    assert!(rt.find("recipient-deck-audience-submit").is_some());
    assert!(rt.find("approval-ok-deck-audience").is_none());
    assert!(rt.find("send").is_some());
    assert!(!rt.state.can_send());
}

#[cfg(test)]
#[test]
fn calendar_review_keeps_exact_description_scrollable_and_decisions_visible() {
    let text = "The attendee will see this exact event description.\n".repeat(30);
    for size in [(720., 510.), (1120., 780.)] {
        let draft = text.clone();
        let mut rt =
            crate::app()
                .init(move || {
                    let mut s = State::default();
                    crate::questions::preview_chat(&mut s, "Calendar review", "Schedule an event.");
                    s.snapshot.pending_approvals.push(json!({"approval_id":"external-calendar",
                "tool":"GOOGLECALENDAR_CREATE_EVENT","args":{
                    "summary":"Planning meeting","start_datetime":"2026-12-18T14:00:00-06:00",
                    "end_datetime":"2026-12-18T14:30:00-06:00","calendar_id":"primary",
                    "timezone":"America/Chicago","attendees":["review@example.invalid"],
                    "send_updates":"all","create_meeting_room":false,"exclude_organizer":true,
                    "description":draft
                }}));
                    s
                })
                .headless_runtime(size, rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        let key = "event-description-scroll-external-calendar";
        let [x, y, w, h] = rt.presented(key).unwrap().0;
        assert!(h <= if size.1 < 600. { 100. } else { 180. });
        let [_, ay, _, ah] = rt
            .presented("decision-confirm-external-calendar")
            .unwrap()
            .0;
        assert!(y + h <= ay && ay + ah <= size.1);
        assert_eq!(rt.scroll_at_bottom(key), Some(false));
        rt.wheel(x + w / 2., y + h / 2., -20000.);
        rt.frame(0.1);
        rt.settle_all();
        rt.frame(0.0);
        assert_eq!(rt.scroll_at_bottom(key), Some(true));
        assert_eq!(
            rt.state.snapshot.pending_approvals[0]["args"]["description"],
            text
        );
    }
}

#[cfg(test)]
#[test]
fn manual_photo_handoff_returns_to_selection_without_inventing_a_send() {
    let group = "saturday-photos-1";
    let key = "share-preview-saturday-photos-1";
    let long_path = "Saturday/International research event/".to_owned() + &"x".repeat(100) + ".jpg";
    for size in [(720., 510.), (1120., 780.)] {
        for mode in ["light", "dark"] {
            let long = long_path.clone();
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    preview_photo_review(&mut s);
                    s.docs.get_mut("settings").unwrap()["appearance"] =
                        json!({"theme":"studio","mode":mode});
                    s.snapshot.surfaces[0]["root"]["items"][0]["path"] = json!(long);
                    s.choices.insert(
                        "saturday-photos-1".into(),
                        vec![
                            s.snapshot.surfaces[0]["root"]["items"][0]["path"]
                                .as_str()
                                .unwrap()
                                .to_owned(),
                            "Saturday/IMG_0006.jpg".into(),
                        ],
                    );
                    s
                })
                .headless_runtime(size, rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(0.0);
            let selected = rt.state.choices[group].clone();
            let caption = rt.state.field(&format!("{key}-caption")).to_owned();
            assert!(rt.find(&format!("{key}-path-0")).is_some());
            let nodes = rt.accessibility_tree();
            assert!(
                nodes
                    .nodes
                    .iter()
                    .any(|(_, n)| n.label() == Some(format!("Open {long_path}").as_str()))
            );
            assert!(nodes.nodes.iter().any(|(_,n)|n.label()==Some(format!("Show {long_path} in Finder").as_str())));
            let [_, hy, _, hh] = rt.presented(&format!("{key}-heading")).unwrap().0;
            let [_, cy, _, ch] = rt.presented(&format!("{key}-copy")).unwrap().0;
            assert!(hy >= 0. && hy + hh < cy && cy + ch <= size.1);
            if let Ok(dir) = std::env::var("BUD_PHOTO_PROOF_DIR") {
                rt.set_viewport(size, 2.0);
                let pixels =
                    crate::cpu_frame(&mut rt, (size.0 as u32 * 2, size.1 as u32 * 2)).unwrap();
                rune::render::write_png(
                    &std::path::Path::new(&dir).join(format!("photo-review-{mode}-{}.png", size.0)),
                    size.0 as u32 * 2,
                    size.1 as u32 * 2,
                    &pixels,
                )
                .unwrap();
                rt.set_viewport(size, 1.0);
                rt.frame(0.0);
            }
            rt.window_focus(true);
            rt.update(|_, tx| tx.focus(format!("{key}-back"), true));
            rt.frame(0.0);
            rt.key(rune::KeyEvent {
                key: rune::Key::Enter,
                mods: Default::default(),
            });
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(0.0);
            assert!(!rt.state.flags.contains(key));
            assert!(rt.find(&format!("{group}-select-2")).is_some());
            assert_eq!(rt.state.choices[group], selected);
            assert_eq!(rt.state.field(&format!("{key}-caption")), caption);
            assert_eq!(
                rt.presented_focus_key(),
                Some(format!("{key}-review").as_str())
            );
            rt.update(|_, tx| {
                tx.scroll_into_view(format!("{group}-select-2"));
                tx.focus(format!("{group}-select-2"), true);
            });
            rt.frame(0.0);
            rt.key(rune::KeyEvent {
                key: rune::Key::Enter,
                mods: Default::default(),
            });
            rt.frame(0.0);
            assert!(rt.state.choices[group].contains(&"Saturday/IMG_0003.jpg".to_owned()));
            assert_eq!(rt.state.choices[group].len(), 3);
            rt.update(|_, tx| tx.scroll_into_view(format!("{key}-review")));
            rt.frame(0.0);
            rt.settle_all();
            rt.click(&format!("{key}-review"));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(0.0);
            assert!(rt.state.flags.contains(key));
            assert!(rt.find(&format!("{key}-path-2")).is_some());
            assert_eq!(rt.state.field(&format!("{key}-caption")), caption);
            let selected = rt.state.choices[group].clone();
            rt.click(&format!("{key}-cancel"));
            rt.frame(0.0);
            assert!(rt.state.flags.contains(&format!("{key}-cancelled")));
            assert_eq!(rt.state.choices[group], selected);
            assert!(rt.state.field(&format!("{key}-caption")).is_empty());
            rt.click(&format!("{key}-back"));
            rt.frame(0.0);
            assert!(!rt.state.flags.contains(&format!("{key}-cancelled")));
            assert!(rt.find(&format!("{group}-select-2")).is_some());
            assert_eq!(rt.state.choices[group], selected);
            assert!(!rt.state.sending && rt.state.snapshot.pending_approvals.is_empty());
        }
    }
}

#[cfg(test)]
#[test]
fn selected_photo_list_scrolls_in_short_windows_and_preserves_each_exact_path() {
    let key = "share-preview-saturday-photos-1";
    for mode in ["light", "dark"] {
        for theme in ["studio", "paper", "stone"] {
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    preview_photo_review(&mut s);
                    s.docs.get_mut("settings").unwrap()["appearance"] =
                        json!({"theme":theme,"mode":mode});
                    s
                })
                .headless_runtime((720., 510.), rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(0.0);
            let list = format!("{key}-file-list");
            let [x, y, w, h] = rt.presented(&list).unwrap().0;
            assert!(h <= 132.);
            assert_eq!(rt.scroll_at_bottom(&list), Some(false));
            rt.wheel(x + w / 2., y + h / 2., -20000.);
            rt.frame(0.1);
            rt.settle_all();
            rt.frame(0.0);
            assert_eq!(rt.scroll_at_bottom(&list), Some(true));
            let [_, py, _, ph] = rt.presented(&format!("{key}-path-5")).unwrap().0;
            assert!(py + ph <= y + h + 1.);
            let [_, hy, _, hh] = rt.presented(&format!("{key}-heading")).unwrap().0;
            let [_, cy, _, ch] = rt.presented(&format!("{key}-copy")).unwrap().0;
            assert!(hy >= 0. && hy + hh < cy && cy + ch <= 510.);
            assert_eq!(
                rt.state.snapshot.surfaces[0]["root"]["items"][5]["path"],
                "Saturday/IMG_0006.jpg"
            );
            assert!(!rt.state.sending && rt.state.snapshot.pending_approvals.is_empty());
        }
    }
}
