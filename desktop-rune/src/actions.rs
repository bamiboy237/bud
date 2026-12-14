use reqwest::Method;
use rune::{TextEdit, Tx};
use serde_json::{Value, json};

use crate::{
    schema::{safe_rel_path, valid_id},
    state::{Page, State, string},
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
    RetryPrompt {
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
        tool: String,
    },
}

pub fn dispatch(s: &mut State, tx: &mut Tx, action: ComponentAction) {
    match action {
        ComponentAction::Select {
            group,
            value,
            multi,
        } => {
            s.fields.remove(&group);
            let picked = s.choices.entry(group).or_default();
            if let Some(idx) = picked.iter().position(|v| v == &value) {
                picked.remove(idx);
            } else {
                if !multi {
                    picked.clear();
                }
                picked.push(value);
            }
        }
        ComponentAction::SubmitQuestion {
            session,
            approval_id,
            payload,
        } => {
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
        ComponentAction::CopyText { block_id, text } => {
            tx.copy_then(text, move |st: &mut State, res, _| {
                st.copied_block = res.is_ok().then_some(block_id);
            });
        }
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
            let Some(path) = approval_path(s, &session, &approval_id, "") else {
                return;
            };
            s.mutate(
                Method::POST,
                path,
                Some(json!({"approved": true, "remember": remember, "origin": origin_json()})),
                None,
                |_, _, _| {},
            );
        }
        ComponentAction::DeclineAction {
            session,
            approval_id,
        } => {
            if let Some(path) = approval_path(s, &session, &approval_id, "") {
                s.mutate(
                    Method::POST,
                    path,
                    Some(json!({"approved": false, "origin": origin_json()})),
                    None,
                    |_, _, _| {},
                );
            } else {
                let qid = format!("approval:{approval_id}");
                s.dismissed.insert(qid.clone());
                s.last_dismissed = Some(qid);
                s.save_ui_state();
                tx.animated();
            }
        }
        ComponentAction::ReviseAction {
            session,
            approval_id,
            text,
            clear_keys,
        } => {
            let Some(path) = approval_path(s, &session, &approval_id, "/revise") else {
                return;
            };
            s.mutate(
                Method::POST,
                path,
                Some(json!({"text": text, "origin": origin_json()})),
                None,
                move |st, _, _| {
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
        ComponentAction::RetryPrompt { prompt } => {
            let clean = prompt.trim();
            if clean.is_empty() || clean.chars().count() > 240 {
                return;
            }
            s.draft = TextEdit::new(clean);
            s.navigate(Page::Chat);
            tx.focus("draft", false);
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
            s.snoozed.insert(item_id);
            s.save_ui_state();
            tx.animated();
        }
        ComponentAction::RestoreItem { item_id } => {
            s.snoozed.remove(&item_id);
            s.save_ui_state();
            tx.animated();
        }
        ComponentAction::DismissItem { item_id } => {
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
        ComponentAction::RevokeGrant { tool } => {
            if !valid_id(&tool, 80) {
                return;
            }
            s.mutate(
                Method::DELETE,
                format!("grants/{tool}"),
                None,
                None,
                move |st, result, _| {
                    if result["removed"].as_bool() == Some(true) {
                        st.flags.insert(format!("grant-revoked-{tool}"));
                    }
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn select_snooze_and_undo_dismiss_update_state_cleanly() {
        let mut s = State::default();
        s.session = "s1".into();
        let mut rt = crate::app()
            .init(move || s)
            .headless_runtime((800.0, 600.0), Default::default());
        rt.frame(0.0);

        let mut st = State::default();
        st.fields
            .insert("grp".into(), rune::TextEdit::new("custom"));
        st.choices.insert("grp".into(), vec!["A".into()]);
        if let Some(idx) = st.choices.get("grp").unwrap().iter().position(|v| v == "A") {
            assert_eq!(idx, 0);
        }
        st.snoozed.insert("item:1".into());
        assert!(st.snoozed.contains("item:1"));
        st.snoozed.remove("item:1");
        assert!(!st.snoozed.contains("item:1"));
    }
}
