use reqwest::Method;
use rune::{El, TextEdit, Tx, auto_grow, col, row, text_input, tok::motion};
use serde_json::{Value, json};

use crate::{
    questions,
    state::{Activity, State, items, string},
    theme::{
        BODY, CHEVRON, LABEL, META, ROW_TITLE, Theme, action, badge, button, card, dot, hairline,
        icon, input, label, paragraph, space, toggle,
    },
};

const TOOL: &str = "M4 5h12v10H4z M6.8 8l2 2-2 2 M10.5 12h2.7";
const ORIGIN: (&str, &str) = ("desktop", "bud-rune");

fn origin_json() -> Value {
    json!({"channel": ORIGIN.0, "client_id": ORIGIN.1})
}

fn approval_path(s: &State, session: &str, id: &str, suffix: &str) -> Option<String> {
    (s.session == session
        && !session.is_empty()
        && !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && s.snapshot
            .pending_approvals
            .iter()
            .any(|req| string(req, "approval_id") == id))
    .then(|| format!("sessions/{session}/approvals/{id}{suffix}"))
}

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
            if !s.disclosed.remove(&seq) {
                s.disclosed.insert(seq);
            }
            tx.animated();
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

fn email_origin(item: &Value) -> (String, String, String, &'static str) {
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
    let source = match preview["source"].as_str() {
        Some("gmail") => "Gmail",
        Some("simulation") => "Simulated email",
        _ => "Email",
    };
    (to, subject, body, source)
}

fn inline_draft_field(
    s: &State,
    key: String,
    fallback: &str,
    hint: &str,
    t: Theme,
    single_line: bool,
) -> El {
    let default_edit = TextEdit::new(fallback);
    let edit_ref = s.fields.get(&key).unwrap_or(&default_edit);
    let seed = fallback.to_owned();
    let mut field = text_input(edit_ref, BODY)
        .key(key.clone())
        .label(hint.to_owned())
        .w_full()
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
        field = field.single_line().min_h(22.0);
        return field;
    }
    auto_grow(field, 2, 10).min_w(0.0)
}

pub fn email_draft(s: &State, item: &Value, t: Theme) -> El {
    let id = string(item, "approval_id");
    let tool = string(item, "tool");
    let heading = clean_tool_title(tool);
    let (orig_to, orig_subject, orig_body, source) = email_origin(item);
    let (k_to, k_sub, k_body) = (
        format!("draft-{id}-to"),
        format!("draft-{id}-subject"),
        format!("draft-{id}-body"),
    );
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

    let mut shell = card(t)
        .key(format!("approval-{id}"))
        .max_w(540.0)
        .clip_rounded(12.0)
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(10.0)
                .items_center()
                .gap(8.0)
                .child(label(heading, ROW_TITLE, t.ink).grow(1.0).min_w(0.0))
                .child(badge(source, t.secondary, t)),
        )
        .child(hairline(t))
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(7.0)
                .items_center()
                .gap(8.0)
                .child(label("To", META, t.muted).w(54.0).shrink_by(0.0))
                .child(inline_draft_field(
                    s,
                    k_to.clone(),
                    &orig_to,
                    "recipient@example.com",
                    t,
                    true,
                )),
        )
        .child(hairline(t))
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(7.0)
                .items_center()
                .gap(8.0)
                .child(label("Subject", META, t.muted).w(54.0).shrink_by(0.0))
                .child(inline_draft_field(
                    s,
                    k_sub.clone(),
                    &orig_subject,
                    "Subject",
                    t,
                    true,
                )),
        )
        .child(hairline(t))
        .child(col().w_full().px(14.0).py(10.0).child(inline_draft_field(
            s,
            k_body.clone(),
            &orig_body,
            "Write your message…",
            t,
            false,
        )))
        .child(hairline(t));

    let session = s.session.clone();
    let id_deny = id.to_owned();
    let deny = button("Deny", t, false)
        .key(format!("email-deny-{id}"))
        .disabled(s.busy)
        .on_press(move |st: &mut State| {
            let Some(path) = approval_path(st, &session, &id_deny, "") else {
                return;
            };
            st.mutate(
                Method::POST,
                path,
                Some(json!({"approved": false, "origin": origin_json()})),
                None,
                |_, _, _| {},
            );
        });

    let footer = if edited {
        let revise_text = format!(
            "Update the email draft before sending:\nTo: {cur_to}\nSubject: {cur_sub}\n\n{cur_body}"
        );
        let (session_rev, id_rev) = (s.session.clone(), id.to_owned());
        let (rt, rs, rb) = (k_to, k_sub, k_body);
        row()
            .w_full()
            .px(14.0)
            .py(10.0)
            .gap(8.0)
            .items_center()
            .child(deny)
            .child(space())
            .child(
                button("Reset", t, false)
                    .key(format!("email-reset-{id}"))
                    .on_press(move |st: &mut State| {
                        st.fields.remove(&rt);
                        st.fields.remove(&rs);
                        st.fields.remove(&rb);
                    }),
            )
            .child(
                button("Update & Re-verify", t, true)
                    .key(format!("email-revise-{id}"))
                    .disabled(s.busy)
                    .on_press(move |st: &mut State| {
                        let Some(path) = approval_path(st, &session_rev, &id_rev, "/revise") else {
                            return;
                        };
                        st.mutate(
                            Method::POST,
                            path,
                            Some(json!({"text": revise_text, "origin": origin_json()})),
                            None,
                            |_, _, _| {},
                        );
                    }),
            )
    } else {
        let (session_send, id_send) = (s.session.clone(), id.to_owned());
        row()
            .w_full()
            .px(14.0)
            .py(10.0)
            .gap(8.0)
            .items_center()
            .child(deny)
            .child(space())
            .child(
                button("Send", t, true)
                    .key(format!("email-send-{id}"))
                    .disabled(s.busy)
                    .on_press(move |st: &mut State| {
                        let Some(path) = approval_path(st, &session_send, &id_send, "") else {
                            return;
                        };
                        st.mutate(
                            Method::POST,
                            path,
                            Some(json!({"approved": true, "origin": origin_json()})),
                            None,
                            |_, _, _| {},
                        );
                    }),
            )
    };
    shell = shell.child(footer);
    shell
}

fn generic_approval(s: &State, item: &Value, t: Theme) -> El {
    let id = string(item, "approval_id");
    let tool = string(item, "tool");
    let require_preview = item["require_full_preview"] == true;
    let grantable = item["grantable"] == true;
    let rem_key = format!("remember-{id}");
    let rev_open_key = format!("revise-open-{id}");
    let rev_input_key = format!("revise-{id}");
    let remember = s.flags.contains(&rem_key);
    let rev_open = s.flags.contains(&rev_open_key);

    let mut shell = card(t)
        .key(format!("approval-{id}"))
        .max_w(520.0)
        .clip_rounded(12.0)
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(8.0)
                .items_center()
                .fill(t.tint_header)
                .child(dot(if require_preview { t.warn } else { t.accent }, 6.0))
                .child(
                    label(clean_tool_title(tool), ROW_TITLE, t.ink)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(badge(
                    if require_preview {
                        "Review carefully"
                    } else {
                        "Approval required"
                    },
                    if require_preview { t.warn } else { t.accent },
                    t,
                )),
        )
        .child(hairline(t));

    if let Some(reason) = item["review"]["reason"]
        .as_str()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        shell = shell
            .child(
                col()
                    .w_full()
                    .px(14.0)
                    .py(9.0)
                    .fill(t.well)
                    .child(paragraph(reason, t.prose)),
            )
            .child(hairline(t));
    }

    if let Some(ref_str) = item["reference"]
        .as_str()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        shell = shell
            .child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(8.0)
                    .child(label(ref_str, META, t.accent).truncate_fade()),
            )
            .child(hairline(t));
    }

    if let Some(args) = item["args"].as_object() {
        for (i, (k, v)) in args.iter().enumerate() {
            if i > 0 {
                shell = shell.child(hairline(t));
            }
            let row_val =
                if let (Some(before), Some(after)) = (v["before"].as_str(), v["after"].as_str()) {
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(6.0)
                        .items_center()
                        .child(label(before, META, t.muted).truncate_fade())
                        .child(label("→", META, t.muted).shrink_by(0.0))
                        .child(
                            label(after, LABEL, t.ink)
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
            shell = shell.child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(7.0)
                    .gap(10.0)
                    .items_center()
                    .child(
                        label(clean_tool_title(k), META, t.muted)
                            .w(96.0)
                            .shrink_by(0.0)
                            .truncate_fade(),
                    )
                    .child(row_val),
            );
        }
        if !args.is_empty() {
            shell = shell.child(hairline(t));
        }
    }

    if grantable {
        let rk = rem_key.clone();
        shell = shell
            .child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(8.0)
                    .items_center()
                    .gap(8.0)
                    .child(
                        label(
                            format!("Always allow {}", clean_tool_title(tool)),
                            META,
                            t.secondary,
                        )
                        .grow(1.0),
                    )
                    .child(
                        toggle("Always allow", remember, t)
                            .key(format!("always-allow-{id}"))
                            .on_press(move |st: &mut State| {
                                if !st.flags.remove(&rk) {
                                    st.flags.insert(rk.clone());
                                }
                            }),
                    ),
            )
            .child(hairline(t));
    }

    if rev_open {
        let rev_txt = s.field(&rev_input_key).to_owned();
        let (s_rev, id_rev, r_key, r_open) = (
            s.session.clone(),
            id.to_owned(),
            rev_input_key.clone(),
            rev_open_key.clone(),
        );
        shell = shell
            .child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(8.0)
                    .gap(8.0)
                    .items_center()
                    .fill(t.well)
                    .child(
                        input(s, rev_input_key.clone(), "Tell Bud what to adjust…", t)
                            .grow(1.0)
                            .single_line(),
                    )
                    .child(
                        button("Send", t, !rev_txt.is_empty())
                            .disabled(s.busy || rev_txt.is_empty())
                            .on_press(move |st: &mut State| {
                                let Some(path) = approval_path(st, &s_rev, &id_rev, "/revise")
                                else {
                                    return;
                                };
                                let (rk, ro) = (r_key.clone(), r_open.clone());
                                st.mutate(
                                    Method::POST,
                                    path,
                                    Some(json!({"text": rev_txt, "origin": origin_json()})),
                                    None,
                                    move |st, _, _| {
                                        st.fields.remove(&rk);
                                        st.flags.remove(&ro);
                                    },
                                );
                            }),
                    ),
            )
            .child(hairline(t));
    }

    let (s_deny, id_deny) = (s.session.clone(), id.to_owned());
    let (s_ok, id_ok) = (s.session.clone(), id.to_owned());
    let ro = rev_open_key;
    let primary_lbl = if item["reference"].is_string() {
        "Apply changes"
    } else {
        "Approve"
    };
    shell.child(
        row()
            .w_full()
            .px(14.0)
            .py(10.0)
            .gap(8.0)
            .items_center()
            .child(button("Deny", t, false).disabled(s.busy).on_press(move |st: &mut State| {
                let Some(path) = approval_path(st, &s_deny, &id_deny, "") else { return };
                st.mutate(Method::POST, path, Some(json!({"approved": false, "origin": origin_json()})), None, |_, _, _| {});
            }))
            .child(button("Revise", t, false).on_press(move |st: &mut State| {
                if !st.flags.remove(&ro) {
                    st.flags.insert(ro.clone());
                }
            }))
            .child(space())
            .child(button(primary_lbl, t, true).disabled(s.busy).on_press(move |st: &mut State| {
                let Some(path) = approval_path(st, &s_ok, &id_ok, "") else { return };
                st.mutate(Method::POST, path, Some(json!({"approved": true, "remember": remember, "origin": origin_json()})), None, |_, _, _| {});
            })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Page;
    use rune::Env;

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
}
