use rune::{
    El, TextEdit, Tx, auto_grow, col, row, text_input,
    tok::{TextStyle, motion},
};
use serde_json::Value;

use crate::{
    actions::{ComponentAction, dispatch},
    questions,
    state::{Activity, State, items, string},
    theme::{
        CARD_HEAD, CHECK, CHEVRON, EMAIL_BODY, ICON_ARROW_UP_RIGHT, ICON_CHECK_CIRCLE, ICON_CLOCK,
        ICON_COMMENT, ICON_MAIL, LABEL, META, ROW_TITLE, Theme, action, button, card, dot,
        ghost_icon, hairline, icon, input, label, paragraph, space, toggle,
    },
};

const TOOL: &str = "M4 5h12v10H4z M6.8 8l2 2-2 2 M10.5 12h2.7";

fn clean_tool_title(tool: &str) -> String {
    match tool {
        "GMAIL_SEND_EMAIL" | "gmail_send_email" | "send_email" => "Send email".into(),
        "GMAIL_REPLY_TO_THREAD" => "Reply".into(),
        "GMAIL_CREATE_EMAIL_DRAFT" | "draft_reply" => "Save email draft".into(),
        _ => {
            let clean = tool.replace('_', " ").to_lowercase();
            let mut chars = clean.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => "Action".into(),
            }
        }
    }
}

fn activity_target(args: &Value) -> Option<String> {
    let obj = args.as_object()?;
    for key in ["path", "file", "subject", "query", "url", "command", "to"] {
        if let Some(val) = obj.get(key).and_then(Value::as_str).map(str::trim)
            && !val.is_empty()
        {
            return Some(val.to_owned());
        }
    }
    None
}

pub fn activity(s: &State, call: &Activity, t: Theme) -> El {
    let seq = call.seq;
    let open = s.disclosed.contains(&seq);
    let title = clean_tool_title(&call.title);
    let (status_txt, status_col) = match call.result.as_ref().map(|(o, _)| o.as_str()) {
        Some("success") => ("Completed", t.good),
        Some("failed") => ("Failed", t.error),
        Some("denied") => ("Denied", t.error),
        Some("retried") => ("Retried", t.warn),
        Some(_) => ("Returned", t.secondary),
        None => ("Running", t.accent),
    };
    let mut trigger = action(&title, t)
        .key("activity-trigger")
        .w_full()
        .h(30.0)
        .gap(8.0)
        .px(8.0)
        .a11y_selected(open)
        .label(format!(
            "{title}, {status_txt}, {}",
            if open { "expanded" } else { "collapsed" }
        ))
        .child(dot(status_col, 6.0))
        .child(icon(TOOL, t.rail_icon))
        .child(label(&title, LABEL, t.row_ink).shrink_by(0.0));
    if let Some(target) = activity_target(&call.args) {
        trigger = trigger.child(
            label(target, META, t.muted)
                .truncate_fade()
                .grow(1.0)
                .min_w(0.0),
        );
    } else {
        trigger = trigger.child(space());
    }
    trigger = trigger
        .child(label(status_txt, META, t.muted).shrink_by(0.0))
        .child(
            icon(CHEVRON, t.muted)
                .key("disclosure")
                .size(12.0, 12.0)
                .rotate(if open { std::f32::consts::PI } else { 0.0 })
                .rotate_motion(motion::SNAPPY),
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            dispatch(s, tx, ComponentAction::ToggleActivity { seq });
        });
    let mut out = col()
        .key(format!("activity-{seq}"))
        .w_full()
        .gap(4.0)
        .growth(rune::GrowthSpec {
            spring: motion::SNAPPY,
            ..Default::default()
        })
        .child(trigger);
    if open {
        let mut details = col()
            .key("activity-details")
            .w_full()
            .gap(7.0)
            .padding(10.0)
            .ml(8.0)
            .radius(8.0)
            .fill(t.well)
            .border(1.0, t.rule);
        if !call.args.is_null() {
            details = details.child(
                label(
                    serde_json::to_string_pretty(&call.args).unwrap_or_default(),
                    META.mono(),
                    t.prose,
                )
                .w_full()
                .wrap_anywhere()
                .selectable(true),
            );
        }
        if let Some((_, res)) = &call.result {
            details = details.child(hairline(t)).child(
                label(res, META.mono(), t.secondary)
                    .w_full()
                    .wrap_anywhere()
                    .selectable(true),
            );
        }
        out = out.child(details);
    }
    out
}

pub fn approval(s: &State, item: &Value, t: Theme) -> El {
    let tool = string(item, "tool");
    if tool == "ask_user" {
        return questions::view(s, item, t);
    }
    if matches!(
        tool,
        "GMAIL_SEND_EMAIL"
            | "gmail_send_email"
            | "send_email"
            | "GMAIL_REPLY_TO_THREAD"
            | "GMAIL_CREATE_EMAIL_DRAFT"
            | "draft_reply"
    ) {
        return email_draft(s, item, t);
    }
    generic_approval(s, item, t)
}

fn email_origin(item: &Value) -> (String, String, String, String, Option<String>) {
    let preview = &item["preview"];
    let args = &item["args"];
    let msg_to: Vec<&str> = items(&preview["messages"])
        .iter()
        .flat_map(|m| items(&m["to"]))
        .filter_map(Value::as_str)
        .collect();
    let to = if !msg_to.is_empty() {
        msg_to.join(", ")
    } else {
        ["to", "recipient", "recipient_email"]
            .into_iter()
            .map(|k| string(args, k))
            .find(|v| !v.is_empty())
            .unwrap_or("")
            .to_owned()
    };
    let subject = preview["subject"]
        .as_str()
        .or_else(|| args["subject"].as_str())
        .unwrap_or("")
        .to_owned();
    let body = preview["proposed_body_text"]
        .as_str()
        .or_else(|| args["body"].as_str())
        .or_else(|| args["content"].as_str())
        .or_else(|| preview["unavailable_reason"].as_str())
        .unwrap_or("")
        .to_owned();
    let header_label = if let Some(lbl) = preview["header_label"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lbl.to_owned()
    } else if let Some(sender) = preview["sender_name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        format!("Mail · {sender}")
    } else {
        match preview["source"].as_str() {
            Some("gmail") => "Mail · Gmail".to_owned(),
            Some("simulation") => "Mail · Simulated".to_owned(),
            _ => "Mail".to_owned(),
        }
    };
    let cc_label = preview["cc_label"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    (to, subject, body, header_label, cc_label)
}

fn is_positive_status(val: &str) -> bool {
    let lower = val.trim().to_ascii_lowercase();
    lower.contains("ready")
        || lower.contains("approved")
        || lower.contains("done")
        || lower.contains("complete")
        || lower.contains("in progress")
}

fn inline_draft_field(
    s: &State,
    key: String,
    fallback: &str,
    hint: &str,
    style: TextStyle,
    t: Theme,
    single_line: bool,
) -> El {
    let default_edit = TextEdit::new(fallback);
    let edit_ref = s.fields.get(&key).unwrap_or(&default_edit);
    let seed = fallback.to_owned();
    let mut field = text_input(edit_ref, style)
        .key(key.clone())
        .label(hint.to_owned())
        .placeholder(hint, t.muted)
        .color(t.ink)
        .caret(t.ink, t.accent.alpha(0.24))
        .focus_ring(1.0, 0.0, t.accent)
        .on_edit(move |st: &mut State| {
            st.fields
                .entry(key.clone())
                .or_insert_with(|| TextEdit::new(&seed))
        });
    if single_line {
        field = field.single_line().min_h(22.0).min_w(110.0);
        return field;
    }
    auto_grow(field.w_full(), 2, 12).min_w(0.0)
}

pub fn email_draft(s: &State, item: &Value, t: Theme) -> El {
    let id = string(item, "approval_id");
    let (orig_to, orig_subject, orig_body, header_label, cc_label) = email_origin(item);
    let (k_to, k_sub, k_body) = (
        format!("draft-{id}-to"),
        format!("draft-{id}-subject"),
        format!("draft-{id}-body"),
    );
    let rev_open_key = format!("revise-open-{id}");
    let rev_input_key = format!("revise-{id}");
    let rev_open = s.flags.contains(&rev_open_key);
    let cur_to = s
        .fields
        .get(&k_to)
        .map_or(orig_to.as_str(), |e| e.text.as_str());
    let cur_sub = s
        .fields
        .get(&k_sub)
        .map_or(orig_subject.as_str(), |e| e.text.as_str());
    let cur_body = s
        .fields
        .get(&k_body)
        .map_or(orig_body.as_str(), |e| e.text.as_str());
    let edited = cur_to != orig_to || cur_sub != orig_subject || cur_body != orig_body;

    let mut to_line = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(label("To", META, t.secondary).w(56.0).shrink_by(0.0))
        .child(
            row().grow(1.0).min_w(0.0).items_center().child(
                row()
                    .min_w(0.0)
                    .px(9.0)
                    .py(2.0)
                    .radius(t.radius.pill)
                    .fill(t.well)
                    .child(inline_draft_field(
                        s,
                        k_to.clone(),
                        &orig_to,
                        "recipient@example.com",
                        META,
                        t,
                        true,
                    )),
            ),
        );
    if let Some(cc) = cc_label {
        to_line = to_line.child(label(cc, META, t.secondary).shrink_by(0.0));
    }

    let envelope = col()
        .w_full()
        .gap(7.0)
        .pb(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.rule)
        .child(to_line)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(label("Subject", META, t.secondary).w(56.0).shrink_by(0.0))
                .child(
                    inline_draft_field(
                        s,
                        k_sub.clone(),
                        &orig_subject,
                        "Subject",
                        ROW_TITLE,
                        t,
                        true,
                    )
                    .grow(1.0),
                ),
        );

    let mut body_col = col()
        .w_full()
        .px(20.0)
        .py(16.0)
        .gap(13.0)
        .child(envelope)
        .child(inline_draft_field(
            s,
            k_body.clone(),
            &orig_body,
            "Write your message…",
            EMAIL_BODY,
            t,
            false,
        ));

    if rev_open {
        let rev_txt = s.field(&rev_input_key).to_owned();
        let (s_rev, id_rev, r_key, r_open) = (
            s.session.clone(),
            id.to_owned(),
            rev_input_key.clone(),
            rev_open_key.clone(),
        );
        body_col = body_col.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    input(s, rev_input_key.clone(), "Comment on this draft…", t)
                        .grow(1.0)
                        .single_line(),
                )
                .child(
                    button("Send note", t, !rev_txt.is_empty())
                        .disabled(s.busy || rev_txt.is_empty())
                        .on_press(move |st: &mut State, tx: &mut Tx| {
                            dispatch(
                                st,
                                tx,
                                ComponentAction::ReviseAction {
                                    session: s_rev.clone(),
                                    approval_id: id_rev.clone(),
                                    text: rev_txt.clone(),
                                    clear_keys: vec![r_key.clone(), r_open.clone()],
                                },
                            );
                        }),
                ),
        );
    }

    let (session_deny, id_deny) = (s.session.clone(), id.to_owned());
    let id_snooze = id.to_owned();
    let ro = rev_open_key;

    let footer = if edited {
        let revise_text = format!(
            "Update the email draft before sending:\nTo: {cur_to}\nSubject: {cur_sub}\n\n{cur_body}"
        );
        let (session_rev, id_rev) = (s.session.clone(), id.to_owned());
        let (rt, rs, rb) = (k_to, k_sub, k_body);
        row()
            .w_full()
            .pt(2.0)
            .gap(6.0)
            .items_center()
            .child(
                button("Update & Re-verify", t, true)
                    .key(format!("email-revise-{id}"))
                    .disabled(s.busy)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::ReviseAction {
                                session: session_rev.clone(),
                                approval_id: id_rev.clone(),
                                text: revise_text.clone(),
                                clear_keys: vec![],
                            },
                        );
                    }),
            )
            .child(
                button("Reset", t, false)
                    .key(format!("email-reset-{id}"))
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::ResetDraft {
                                keys: vec![rt.clone(), rs.clone(), rb.clone()],
                            },
                        );
                    }),
            )
            .child(
                ghost_icon(format!("email-deny-{id}"), "Deny", CHECK, t)
                    .disabled(s.busy)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::DeclineAction {
                                session: session_deny.clone(),
                                approval_id: id_deny.clone(),
                            },
                        );
                    }),
            )
    } else {
        let (session_send, id_send) = (s.session.clone(), id.to_owned());
        row()
            .w_full()
            .pt(2.0)
            .gap(4.0)
            .items_center()
            .child(
                button("Send", t, true)
                    .key(format!("email-send-{id}"))
                    .mr(4.0)
                    .disabled(s.busy)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::ApproveAction {
                                session: session_send.clone(),
                                approval_id: id_send.clone(),
                                remember: false,
                            },
                        );
                    }),
            )
            .child(
                ghost_icon(format!("email-comment-{id}"), "Comment", ICON_COMMENT, t).on_press(
                    move |st: &mut State, tx: &mut Tx| {
                        dispatch(st, tx, ComponentAction::ToggleFlag { key: ro.clone() });
                    },
                ),
            )
            .child(
                ghost_icon(format!("email-snooze-{id}"), "Snooze", ICON_CLOCK, t).on_press(
                    move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::SnoozeItem {
                                item_id: format!("approval:{id_snooze}"),
                            },
                        );
                    },
                ),
            )
            .child(
                ghost_icon(format!("email-deny-{id}"), "Mark done", CHECK, t)
                    .disabled(s.busy)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::DeclineAction {
                                session: session_deny.clone(),
                                approval_id: id_deny.clone(),
                            },
                        );
                    }),
            )
    };
    body_col = body_col.child(footer);

    let orig_session = s.session.clone();
    card(t)
        .key(format!("approval-{id}"))
        .w_full()
        .clip_rounded(14.0)
        .child(
            row()
                .w_full()
                .px(20.0)
                .py(11.0)
                .items_center()
                .gap(8.0)
                .fill(t.tint_header)
                .child(icon(ICON_MAIL, t.rose))
                .child(label(header_label, LABEL, t.secondary).grow(1.0).min_w(0.0))
                .child(
                    action("Original", t)
                        .key(format!("email-original-{id}"))
                        .h(22.0)
                        .px(6.0)
                        .gap(4.0)
                        .radius(5.0)
                        .fill(rune::Color::TRANSPARENT)
                        .child(label("Original", META, t.secondary))
                        .child(icon(ICON_ARROW_UP_RIGHT, t.secondary).size(13.0, 13.0))
                        .on_press(move |st: &mut State| {
                            st.open_chat(Some(orig_session.clone()));
                        }),
                ),
        )
        .child(body_col)
}

fn generic_approval(s: &State, item: &Value, t: Theme) -> El {
    let id = string(item, "approval_id");
    let tool = string(item, "tool");
    let heading = item["title"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| clean_tool_title(tool), str::to_owned);
    let require_preview = item["require_full_preview"] == true;
    let grantable = item["grantable"] == true;
    let rem_key = format!("remember-{id}");
    let rev_open_key = format!("revise-open-{id}");
    let rev_input_key = format!("revise-{id}");
    let remember = s.flags.contains(&rem_key);
    let rev_open = s.flags.contains(&rev_open_key);

    let mut body = col().w_full().px(20.0).py(16.0).gap(12.0).child(
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(icon(
                ICON_CHECK_CIRCLE,
                if require_preview { t.warn } else { t.secondary },
            ))
            .child(label(&heading, CARD_HEAD, t.ink).grow(1.0).min_w(0.0)),
    );

    if let Some(ref_str) = item["reference"]
        .as_str()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        body = body.child(label(ref_str, META, t.secondary).truncate_fade());
    }

    let mut has_diff = false;
    let preview_rows = items(&item["preview"]["rows"]);
    if !preview_rows.is_empty() {
        let mut grid = col().w_full().gap(9.0);
        for entry in preview_rows {
            let lbl = string(entry, "label");
            let before = string(entry, "before");
            let after = string(entry, "after");
            if lbl.is_empty() {
                continue;
            }
            has_diff = true;
            let after_col = if is_positive_status(after) {
                t.good
            } else {
                t.ink
            };
            grid = grid.child(
                row()
                    .w_full()
                    .gap(10.0)
                    .items_start()
                    .child(
                        label(lbl, META, t.secondary)
                            .w(84.0)
                            .shrink_by(0.0)
                            .truncate_fade(),
                    )
                    .child(if before.len() + after.len() > 28 {
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                label(format!("{before} →"), LABEL, t.secondary)
                                    .w_full()
                                    .wrap(),
                            )
                            .child(label(after, LABEL, after_col).w_full().wrap())
                    } else {
                        row()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(6.0)
                            .items_center()
                            .child(label(before, LABEL, t.secondary).shrink_by(0.0))
                            .child(label("→", META, t.muted).shrink_by(0.0))
                            .child(label(after, LABEL, after_col).grow(1.0).min_w(0.0).wrap())
                    }),
            );
        }
        body = body.child(grid);
    } else if let Some(args) = item["args"].as_object()
        && !args.is_empty()
    {
        let mut grid = col().w_full().gap(9.0);
        for (k, v) in args {
            let row_val =
                if let (Some(before), Some(after)) = (v["before"].as_str(), v["after"].as_str()) {
                    has_diff = true;
                    let after_col = if is_positive_status(after) {
                        t.good
                    } else {
                        t.ink
                    };
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(6.0)
                        .items_center()
                        .child(label(before, LABEL, t.secondary).truncate_fade())
                        .child(label("→", META, t.muted).shrink_by(0.0))
                        .child(
                            label(after, LABEL, after_col)
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate_fade(),
                        )
                } else {
                    let txt = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(paragraph(txt, t.prose).selectable(true))
                };
            grid = grid.child(
                row()
                    .w_full()
                    .gap(12.0)
                    .items_center()
                    .child(
                        label(clean_tool_title(k), META, t.secondary)
                            .w(108.0)
                            .shrink_by(0.0)
                            .truncate_fade(),
                    )
                    .child(row_val),
            );
        }
        body = body.child(grid);
    }

    if let Some(reason) = item["review"]["reason"]
        .as_str()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        body = body.child(label(reason, META, t.secondary).w_full().wrap());
    }

    if rev_open {
        let rev_txt = s.field(&rev_input_key).to_owned();
        let (s_rev, id_rev, r_key, r_open) = (
            s.session.clone(),
            id.to_owned(),
            rev_input_key.clone(),
            rev_open_key.clone(),
        );
        let mut drawer = col().w_full().gap(10.0).pt(4.0).child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    input(
                        s,
                        rev_input_key.clone(),
                        "Comment or tell Bud what to adjust…",
                        t,
                    )
                    .grow(1.0)
                    .single_line(),
                )
                .child(
                    button("Send note", t, !rev_txt.is_empty())
                        .disabled(s.busy || rev_txt.is_empty())
                        .on_press(move |st: &mut State, tx: &mut Tx| {
                            dispatch(
                                st,
                                tx,
                                ComponentAction::ReviseAction {
                                    session: s_rev.clone(),
                                    approval_id: id_rev.clone(),
                                    text: rev_txt.clone(),
                                    clear_keys: vec![r_key.clone(), r_open.clone()],
                                },
                            );
                        }),
                ),
        );
        if grantable {
            let rk = rem_key.clone();
            drawer = drawer.child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(
                        label(format!("Always allow {heading}"), META, t.secondary)
                            .grow(1.0)
                            .min_w(0.0),
                    )
                    .child(
                        toggle("Always allow", remember, t)
                            .key(format!("always-allow-{id}"))
                            .on_press(move |st: &mut State, tx: &mut Tx| {
                                dispatch(st, tx, ComponentAction::ToggleFlag { key: rk.clone() });
                            }),
                    ),
            );
        }
        body = body.child(drawer);
    }

    let (s_deny, id_deny) = (s.session.clone(), id.to_owned());
    let id_snooze = id.to_owned();
    let (s_ok, id_ok) = (s.session.clone(), id.to_owned());
    let ro = rev_open_key;
    let primary_lbl = if has_diff || item["reference"].is_string() {
        "Apply changes"
    } else {
        "Approve"
    };
    body = body.child(
        row()
            .w_full()
            .pt(2.0)
            .gap(4.0)
            .items_center()
            .child(
                button(primary_lbl, t, true)
                    .key(format!("approval-ok-{id}"))
                    .mr(4.0)
                    .disabled(s.busy)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::ApproveAction {
                                session: s_ok.clone(),
                                approval_id: id_ok.clone(),
                                remember,
                            },
                        );
                    }),
            )
            .child(
                ghost_icon(format!("approval-comment-{id}"), "Comment", ICON_COMMENT, t).on_press(
                    move |st: &mut State, tx: &mut Tx| {
                        dispatch(st, tx, ComponentAction::ToggleFlag { key: ro.clone() });
                    },
                ),
            )
            .child(
                ghost_icon(format!("approval-snooze-{id}"), "Snooze", ICON_CLOCK, t).on_press(
                    move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::SnoozeItem {
                                item_id: format!("approval:{id_snooze}"),
                            },
                        );
                    },
                ),
            )
            .child(
                ghost_icon(format!("approval-deny-{id}"), "Mark done", CHECK, t)
                    .disabled(s.busy)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::DeclineAction {
                                session: s_deny.clone(),
                                approval_id: id_deny.clone(),
                            },
                        );
                    }),
            ),
    );
    card(t)
        .key(format!("approval-{id}"))
        .w_full()
        .clip_rounded(14.0)
        .child(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Page;
    use rune::Env;
    use serde_json::json;

    #[test]
    fn email_draft_edit_switches_primary_action_and_reset_restores_send() {
        let mut state = State::default();
        crate::home::preview(&mut state);
        state.page = Page::Chat;
        state.snapshot.pending_approvals = vec![json!({
            "approval_id": "mail1",
            "tool": "send_email",
            "args": {},
            "preview": {
                "kind": "email",
                "source": "gmail",
                "subject": "Northwind check-in",
                "messages": [{"to": ["priya@northwind.com"]}],
                "proposed_body_text": "Hi Priya, Friday works."
            }
        })];
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((900.0, 680.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("email-send-mail1").is_some());
        assert!(rt.find("email-revise-mail1").is_none());

        rt.click("draft-mail1-subject");
        rt.key(rune::KeyEvent {
            key: rune::Key::Text("!".into()),
            mods: rune::Mods::default(),
        });
        rt.frame(0.0);
        assert!(rt.find("email-revise-mail1").is_some());
        assert!(rt.find("email-reset-mail1").is_some());
        assert!(rt.find("email-send-mail1").is_none());

        rt.click("email-reset-mail1");
        rt.frame(0.0);
        assert!(rt.find("email-send-mail1").is_some());
        assert!(rt.find("email-revise-mail1").is_none());
    }

    #[test]
    fn approval_path_requires_viewed_session_and_pending_id() {
        use crate::actions::approval_path;
        let mut state = State::default();
        crate::home::preview(&mut state);
        state.snapshot.pending_approvals =
            vec![json!({"approval_id": "ok_1", "tool": "run_shell", "args": {}})];
        assert_eq!(
            approval_path(&state, "preview", "ok_1", "").as_deref(),
            Some("sessions/preview/approvals/ok_1")
        );
        assert!(approval_path(&state, "other", "ok_1", "").is_none());
        assert!(approval_path(&state, "preview", "../bad", "").is_none());
        assert!(approval_path(&state, "preview", "missing", "").is_none());
    }

    #[test]
    fn comment_icon_toggles_revise_drawer_and_always_allow() {
        let mut state = State::default();
        crate::home::preview(&mut state);
        state.page = Page::Chat;
        state.snapshot.pending_approvals = vec![json!({
            "approval_id": "linear1",
            "tool": "update_linear_issue",
            "grantable": true,
            "args": {
                "owner": {"before": "Unassigned", "after": "Dana Kim"}
            }
        })];
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((900.0, 680.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("always-allow-linear1").is_none());

        rt.click("approval-comment-linear1");
        rt.frame(0.0);
        assert!(rt.find("always-allow-linear1").is_some());
        assert!(rt.find("revise-linear1").is_some());

        rt.click("approval-comment-linear1");
        rt.frame(0.0);
        assert!(rt.find("always-allow-linear1").is_none());
    }
}
