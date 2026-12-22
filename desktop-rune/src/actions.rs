use reqwest::Method;
use rune::{TextEdit, Tx};
use serde_json::{Value, json};

use crate::{
    schema::{safe_rel_path, valid_id},
    state::{State, string},
};

const ORIGIN: (&str, &str) = ("desktop", "bud-rune");

pub fn origin_json() -> Value {
    json!({"channel": ORIGIN.0, "client_id": ORIGIN.1})
}

pub fn approval_path(s: &State, session: &str, id: &str, suffix: &str) -> Option<String> {
    (s.session == session
        && !session.is_empty()
        && valid_id(id, 128)
        && s.snapshot
            .pending_approvals
            .iter()
            .any(|req| string(req, "approval_id") == id))
    .then(|| format!("sessions/{session}/approvals/{id}{suffix}"))
}

pub fn answer_path(s: &State, session: &str, id: &str) -> Option<String> {
    (s.session == session
        && !session.is_empty()
        && valid_id(id, 128)
        && s.snapshot
            .pending_approvals
            .iter()
            .any(|req| string(req, "tool") == "ask_user" && string(req, "approval_id") == id))
    .then(|| format!("sessions/{session}/approvals/{id}/answer"))
}

pub fn receipt_grant<'a>(s: &'a State, receipt: &Value) -> Option<&'a str> {
    let id = receipt["approval_id"].as_str()?;
    if s.session.is_empty() || receipt["decision"] != "approved" || receipt["status"] != "confirmed"
    {
        return None;
    }
    let tool = s.receipt_grants.get(&(s.session.clone(), id.to_owned()))?;
    (valid_id(tool, 80)
        && s.doc("grants")["tools"]
            .as_array()?
            .iter()
            .any(|entry| entry.as_str() == Some(tool.as_str())))
    .then_some(tool)
}

pub enum ComponentAction {
    Select {
        group: String,
        value: String,
        multi: bool,
    },
    SubmitQuestion {
        session: String,
        approval_id: String,
        payload: Value,
    },
    ResetDraft {
        keys: Vec<String>,
    },
    ToggleFlag {
        key: String,
    },
    ToggleActivity {
        seq: u64,
    },
    CopyText {
        block_id: String,
        text: String,
    },
    OpenWorkspaceFile {
        path: String,
    },
    RevealInFinder {
        path: String,
    },
    ApproveAction {
        session: String,
        approval_id: String,
        remember: bool,
    },
    ApproveEditedMail {
        session: String,
        approval_id: String,
        edit: Value,
    },
    DeclineAction {
        session: String,
        approval_id: String,
    },
    ReviseAction {
        session: String,
        approval_id: String,
        text: String,
        clear_keys: Vec<String>,
    },
    CheckAccess {
        capability: String,
    },
    CancelAccess {
        capability: String,
    },
    AddToDraft {
        prompt: String,
    },
    PauseQueue,
    ResumeQueue,
    StopSession,
    CancelTask {
        item_id: i64,
    },
    SnoozeItem {
        item_id: String,
    },
    RestoreItem {
        item_id: String,
    },
    DismissItem {
        item_id: String,
    },
    UndoDismiss {
        item_id: String,
    },
    RevokeGrant {
        session: String,
        approval_id: String,
        tool: String,
    },
}

fn submit_approval(
    s: &mut State,
    session: String,
    approval_id: String,
    remember: bool,
    email_edit: Option<Value>,
) {
    let Some(path) = approval_path(s, &session, &approval_id, "") else {
        return;
    };
    if s.busy
        || s.approval_in_flight.is_some()
        || s.snapshot.pending_approvals.iter().any(|item| {
            string(item, "approval_id") == approval_id
                && crate::cards::approval_fields_composing(s, item)
        })
    {
        return;
    }
    if s.api.is_none() || s.handle.is_none() {
        s.error = Some("Bud isn’t connected. Nothing was approved.".into());
        return;
    }
    let grant = if remember {
        let Some(request) = s.snapshot.pending_approvals.iter().find(|request| {
            string(request, "approval_id") == approval_id && request["grantable"] == true
        }) else {
            return;
        };
        Some(string(request, "tool").to_owned())
    } else {
        None
    };
    let mut payload = json!({"approved": true, "remember": remember, "origin": origin_json()});
    if let Some(edit) = email_edit {
        payload["email_edit"] = edit;
    }
    s.approval_in_flight = Some((approval_id.clone(), false));
    s.mutate(
        Method::POST,
        path,
        Some(payload),
        None,
        move |st, result, _| {
            if st.session == session
                && let Some((id, accepted)) = &mut st.approval_in_flight
                && id == &approval_id
            {
                if result["applied"] == true {
                    *accepted = true;
                } else {
                    st.approval_in_flight = None;
                    st.error = Some(
                        "This approval was not accepted. Bud is waiting for the latest request."
                            .into(),
                    );
                }
            }
            if result["applied"] == true
                && let Some(tool) = grant
            {
                st.receipt_grants.insert((session, approval_id), tool);
                st.docs.remove("grants");
                st.load("grants");
            }
        },
    );
}

pub fn dispatch(s: &mut State, tx: &mut Tx, action: ComponentAction) {
    match action {
        ComponentAction::Select {
            group,
            value,
            multi,
        } => {
            let picked = s.choices.entry(group).or_default();
            if let Some(idx) = picked.iter().position(|v| v == &value) {
                picked.remove(idx);
            } else {
                if !multi {
                    picked.clear();
                }
                picked.push(value);
            }
            tx.animated();
        }
        ComponentAction::SubmitQuestion {
            session,
            approval_id,
            payload,
        } => {
            if crate::questions::answer_fields_composing(s, &approval_id) {
                return;
            }
            let Some(path) = answer_path(s, &session, &approval_id) else {
                return;
            };
            s.mutate(
                Method::POST,
                path,
                Some(payload),
                None,
                move |st, result, _| {
                    if let Some(answered) = result["answered"].as_bool() {
                        st.snapshot
                            .pending_approvals
                            .retain(|item| string(item, "approval_id") != approval_id);
                        if !answered {
                            st.error = Some("That question is no longer open.".into());
                        }
                    } else {
                        st.error = Some("Bud did not confirm the answer.".into());
                    }
                },
            );
        }
        ComponentAction::ResetDraft { keys } => {
            for key in keys {
                s.fields.remove(&key);
            }
        }
        ComponentAction::ToggleFlag { key } => {
            if !s.flags.remove(&key) {
                s.flags.insert(key);
            }
            tx.animated();
        }
        ComponentAction::ToggleActivity { seq } => {
            if !s.disclosed.remove(&seq) {
                s.disclosed.insert(seq);
            }
            tx.animated();
        }
        ComponentAction::CopyText { block_id, text } => s.copy_text(block_id, text, tx),
        ComponentAction::OpenWorkspaceFile { path } => {
            if !safe_rel_path(&path) {
                return;
            }
            s.mutate(
                Method::POST,
                "workspace/open",
                Some(json!({"path": path})),
                None,
                |_, _, _| {},
            );
        }
        ComponentAction::RevealInFinder { path } => {
            if !safe_rel_path(&path) {
                return;
            }
            s.mutate(
                Method::POST,
                "workspace/reveal",
                Some(json!({"path": path})),
                None,
                |_, _, _| {},
            );
        }
        ComponentAction::ApproveAction {
            session,
            approval_id,
            remember,
        } => {
            submit_approval(s, session, approval_id, remember, None);
        }
        ComponentAction::ApproveEditedMail {
            session,
            approval_id,
            edit,
        } => {
            submit_approval(s, session, approval_id, false, Some(edit));
        }
        ComponentAction::DeclineAction {
            session,
            approval_id,
        } => {
            if s.busy || s.approval_in_flight.is_some() {
                return;
            }
            if let Some(path) = approval_path(s, &session, &approval_id, "") {
                if s.api.is_none() || s.handle.is_none() {
                    s.error = Some("Bud isn’t connected. Nothing was declined.".into());
                    return;
                }
                s.mutate(
                    Method::POST,
                    path,
                    Some(json!({"approved": false, "origin": origin_json()})),
                    None,
                    |st, result, _| {
                        if result["applied"] != true {
                            st.error = Some("This decision is no longer pending.".into());
                        }
                    },
                );
            } else {
                s.error = Some("This decision is no longer pending.".into());
            }
        }
        ComponentAction::ReviseAction {
            session,
            approval_id,
            text,
            clear_keys,
        } => {
            if s.snapshot.pending_approvals.iter().any(|item| {
                string(item, "approval_id") == approval_id
                    && crate::cards::approval_fields_composing(s, item)
            }) {
                return;
            }
            let Some(path) = approval_path(s, &session, &approval_id, "/revise") else {
                return;
            };
            s.mutate(
                Method::POST,
                path,
                Some(json!({"text": text, "origin": origin_json()})),
                None,
                move |st, result, _| {
                    if result["applied"] != true {
                        st.error = Some("The revision wasn’t applied.".into());
                        return;
                    }
                    for key in &clear_keys {
                        st.fields.remove(key);
                        st.flags.remove(key);
                    }
                },
            );
        }
        ComponentAction::CheckAccess { capability } => {
            if !valid_id(&capability, 64) {
                return;
            }
            s.session_action(&format!("setup/{capability}/check"), None);
        }
        ComponentAction::CancelAccess { capability } => {
            if !valid_id(&capability, 64) {
                return;
            }
            s.session_action(&format!("setup/{capability}/cancel"), None);
        }
        ComponentAction::AddToDraft { prompt } => {
            let clean = prompt.trim();
            if s.in_activity() || clean.is_empty() {
                return;
            }
            s.draft = if s.draft.text.trim().is_empty() {
                TextEdit::new(clean)
            } else {
                TextEdit::new(format!("{}\n{clean}", s.draft.text))
            };
            s.open_primary_chat();
            tx.focus("draft", true);
        }
        ComponentAction::PauseQueue => s.session_action("queue/pause", None),
        ComponentAction::ResumeQueue => s.session_action("queue/resume", None),
        ComponentAction::StopSession => s.session_action("stop", None),
        ComponentAction::CancelTask { item_id } => {
            if item_id <= 0 {
                return;
            }
            s.session_action(&format!("background/{item_id}/cancel"), None);
        }
        ComponentAction::SnoozeItem { item_id } => {
            s.snooze_target = Some(item_id);
        }
        ComponentAction::RestoreItem { item_id } => {
            s.snoozed.remove(&item_id);
            s.snooze_until.remove(&item_id);
            s.save_ui_state();
            tx.animated();
        }
        ComponentAction::DismissItem { item_id } => {
            crate::home::begin_resolution(s, tx, &item_id, "Marked done", None);
            s.dismissed.insert(item_id.clone());
            s.last_dismissed = Some(item_id);
            s.save_ui_state();
            tx.animated();
        }
        ComponentAction::UndoDismiss { item_id } => {
            s.dismissed.remove(&item_id);
            if s.last_dismissed.as_deref() == Some(item_id.as_str()) {
                s.last_dismissed = None;
            }
            s.save_ui_state();
            tx.animated();
        }
        ComponentAction::RevokeGrant {
            session,
            approval_id,
            tool,
        } => {
            if s.session != session
                || !s.snapshot.transcript.iter().any(|turn| {
                    turn.role == "assistant"
                        && turn.approval_receipts.iter().any(|receipt| {
                            string(receipt, "approval_id") == approval_id
                                && receipt_grant(s, receipt) == Some(tool.as_str())
                        })
                })
            {
                return;
            }
            s.mutate(
                Method::DELETE,
                format!("grants/{tool}"),
                None,
                Some("grants"),
                move |st, result, _| {
                    st.receipt_grants.retain(|_, granted| *granted != tool);
                    if result["removed"] != true {
                        st.error = Some("Bud did not confirm removal of this permission.".into());
                    }
                },
            );
        }
    }
}

#[cfg(test)]
pub(crate) fn take_test_post(
    listener: &std::net::TcpListener,
    expected: &str,
) -> (std::net::TcpStream, Value) {
    use std::io::{BufRead, BufReader, Read};
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(5);
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5))
            }
            Err(e) => panic!("No expected local POST: {e}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), expected);
    let mut len = 0;
    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = value.trim().parse().unwrap();
        }
    }
    let mut bytes = vec![0; len];
    reader.read_exact(&mut bytes).unwrap();
    (stream, serde_json::from_slice(&bytes).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_require_both_provenance_and_current_permission() {
        let mut s = State::default();
        s.session = "preview".into();
        let mut receipt = json!({"approval_id":"a1","decision":"approved","status":"confirmed"});
        let key = ("preview".to_owned(), "a1".to_owned());
        s.receipt_grants.insert(key.clone(), "read_calendar".into());
        assert_eq!(receipt_grant(&s, &receipt), None);
        s.docs
            .insert("grants", json!({"tools":["read_calendar","../bad"]}));
        assert_eq!(receipt_grant(&s, &receipt), Some("read_calendar"));
        s.session = "other".into();
        assert_eq!(receipt_grant(&s, &receipt), None);
        s.session = "preview".into();
        receipt["status"] = json!("unknown");
        assert_eq!(receipt_grant(&s, &receipt), None);
        receipt["status"] = json!("confirmed");
        s.receipt_grants.insert(key, "../bad".into());
        assert_eq!(receipt_grant(&s, &receipt), None);
    }

    #[test]
    fn route_guards_separate_questions_from_approvals() {
        let mut s = State::default();
        crate::home::preview(&mut s);
        s.snapshot.pending_approvals = vec![
            json!({"approval_id": "q1", "tool": "ask_user", "args": {}}),
            json!({"approval_id": "send1", "tool": "send_email", "args": {}}),
        ];

        assert_eq!(
            answer_path(&s, "preview", "q1").as_deref(),
            Some("sessions/preview/approvals/q1/answer")
        );
        assert!(answer_path(&s, "preview", "send1").is_none());
        assert!(answer_path(&s, "other", "q1").is_none());
        assert!(answer_path(&s, "preview", "../q1").is_none());

        assert_eq!(
            approval_path(&s, "preview", "send1", "").as_deref(),
            Some("sessions/preview/approvals/send1")
        );
        assert!(approval_path(&s, "preview", "../bad", "").is_none());
        assert!(approval_path(&s, "preview", "missing", "").is_none());
    }
}
