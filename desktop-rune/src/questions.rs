use std::collections::HashSet;

use reqwest::Method;
use rune::{El, col, row};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    state::{State, items, string},
    theme::{CHECK, LABEL, Theme, action, button, icon, input, label, paragraph},
};

const MAX_QUESTIONS: usize = 10;
const MAX_ANSWER_CHARS: usize = 2_000;

#[derive(Deserialize)]
struct Question {
    header: String,
    question: String,
    context: Option<String>,
    #[serde(default)]
    options: Vec<Choice>,
    #[serde(default)]
    multi_select: bool,
}

#[derive(Deserialize)]
struct Choice {
    label: String,
    description: Option<String>,
}

#[derive(Deserialize)]
struct LegacyQuestion {
    question: String,
    #[serde(default)]
    choices: Option<Vec<String>>,
}

#[derive(Serialize)]
struct Answer {
    header: String,
    selected: Vec<String>,
    custom: Option<String>,
}

fn bounded(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max
}

fn decode(args: &Value) -> Option<Vec<Question>> {
    let questions = if let Some(group) = args.get("questions") {
        if !(1..=MAX_QUESTIONS).contains(&group.as_array()?.len()) {
            return None;
        }
        serde_json::from_value::<Vec<Question>>(group.clone()).ok()?
    } else {
        let legacy = serde_json::from_value::<LegacyQuestion>(args.clone()).ok()?;
        vec![Question {
            header: "Question".into(),
            question: legacy.question,
            context: None,
            options: legacy
                .choices
                .unwrap_or_default()
                .into_iter()
                .map(|label| Choice {
                    label,
                    description: None,
                })
                .collect(),
            multi_select: false,
        }]
    };
    let mut headers = HashSet::new();
    questions
        .iter()
        .all(|q| {
            let mut labels = HashSet::new();
            bounded(&q.header, 24)
                && headers.insert(&q.header)
                && bounded(&q.question, 500)
                && q.context.as_ref().is_none_or(|text| bounded(text, 400))
                && ((2..=6).contains(&q.options.len()) || q.options.is_empty() && !q.multi_select)
                && q.options.iter().all(|choice| {
                    bounded(&choice.label, 80)
                        && labels.insert(&choice.label)
                        && choice
                            .description
                            .as_ref()
                            .is_none_or(|text| text.chars().count() <= 200)
                })
        })
        .then_some(questions)
}

fn answer_path(s: &State, session: &str, id: &str) -> Option<String> {
    (s.session == session
        && !session.is_empty()
        && !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && s.snapshot.pending_approvals.iter().any(|request| {
            string(request, "tool") == "ask_user" && string(request, "approval_id") == id
        }))
    .then(|| format!("sessions/{session}/approvals/{id}/answer"))
}

pub fn view(s: &State, request: &Value, t: Theme) -> El {
    let id = string(request, "approval_id");
    let args = &request["args"];
    let base = col()
        .key(format!("approval-{id}"))
        .w_full()
        .max_w(460.0)
        .gap(14.0);
    let Some(questions) = decode(args).filter(|_| answer_path(s, &s.session, id).is_some()) else {
        return base.child(fallback(args, t));
    };

    let mut answers = Vec::with_capacity(questions.len());
    let mut body = base;
    for (index, question) in questions.into_iter().enumerate() {
        let key = format!("answer-{id}-{index}");
        let custom = s.field(&key);
        let selected = if custom.is_empty() {
            s.choices.get(&key).map_or(&[][..], Vec::as_slice)
        } else {
            &[]
        };
        let custom = (!custom.is_empty()).then(|| custom.to_owned());
        let mut group = col()
            .w_full()
            .gap(8.0)
            .child(label(question.question, LABEL, t.ink).w_full().wrap());
        if let Some(context) = question.context {
            group = group.child(
                paragraph(context, t.secondary)
                    .key(format!("context-{id}-{index}"))
                    .selectable(true),
            );
        }
        let multi = question.multi_select;
        let has_options = !question.options.is_empty();
        let mut options = col().w_full().gap(2.0);
        for (option_index, option) in question.options.into_iter().enumerate() {
            let value = option.label;
            let picked = selected.contains(&value);
            let key = key.clone();
            let mut content = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(label(&value, LABEL, t.ink).wrap());
            if let Some(description) = option.description.filter(|text| !text.trim().is_empty()) {
                content = content.child(paragraph(description, t.secondary));
            }
            options = options.child(
                action(&value, t)
                    .key(format!("{key}-option-{option_index}"))
                    .label(if picked {
                        format!("{value}, selected")
                    } else {
                        value.clone()
                    })
                    .w_full()
                    .min_h(32.0)
                    .px(8.0)
                    .py(4.0)
                    .gap(8.0)
                    .fill(if picked {
                        t.fill
                    } else {
                        rune::Color::TRANSPARENT
                    })
                    .child(if picked {
                        icon(CHECK, t.ink)
                    } else {
                        rune::el().size(16.0, 16.0).center().child(
                            rune::el()
                                .size(11.0, 11.0)
                                .radius(if multi { 2.0 } else { 5.5 })
                                .border(1.0, t.muted),
                        )
                    })
                    .child(content)
                    .on_press(move |s: &mut State| {
                        s.fields.remove(&key);
                        let selected = s.choices.entry(key.clone()).or_default();
                        if let Some(index) = selected.iter().position(|v| v == &value) {
                            selected.remove(index);
                        } else {
                            if !multi {
                                selected.clear();
                            }
                            selected.push(value.clone());
                        }
                    }),
            );
        }
        if has_options {
            group = group.child(options);
        }
        body = body.child(
            group.child(
                input(s, key, "Your answer", t)
                    .w_full()
                    .single_line()
                    .max_len(MAX_ANSWER_CHARS),
            ),
        );
        answers.push(Answer {
            header: question.header,
            selected: selected.to_vec(),
            custom,
        });
    }
    let complete = answers.iter().all(|answer| {
        !answer.selected.is_empty()
            || answer
                .custom
                .as_ref()
                .is_some_and(|text| bounded(text, MAX_ANSWER_CHARS))
    });
    let session = s.session.clone();
    let id = id.to_owned();
    let payload =
        json!({"answers": answers, "origin": {"channel": "desktop", "client_id": "bud-rune"}});
    let enabled = complete && !s.busy;
    body.child(
        row().justify_end().child(
            button("Answer", t, enabled)
                .key(format!("answer-submit-{id}"))
                .disabled(!enabled)
                .on_press(move |s: &mut State| {
                    let Some(path) = answer_path(s, &session, &id) else {
                        return;
                    };
                    let id = id.clone();
                    s.mutate(
                        Method::POST,
                        path,
                        Some(payload.clone()),
                        None,
                        move |s, result, _| {
                            if let Some(answered) = result["answered"].as_bool() {
                                s.snapshot
                                    .pending_approvals
                                    .retain(|item| string(item, "approval_id") != id);
                                if !answered {
                                    s.error = Some("That question is no longer open.".into());
                                }
                            } else {
                                s.error = Some("Bud did not confirm the answer.".into());
                            }
                        },
                    );
                }),
        ),
    )
}

fn fallback(args: &Value, t: Theme) -> El {
    let mut body = col().key("question-fallback").w_full().gap(6.0);
    let mut shown = false;
    let group = args["questions"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(args));
    for item in group.iter().take(MAX_QUESTIONS) {
        for (field, limit) in [("question", 500), ("context", 400)] {
            let text = string(item, field);
            if bounded(text, limit) {
                body = body.child(paragraph(text, t.prose).selectable(true));
                shown = true;
            }
        }
        for option in items(&item["options"])
            .iter()
            .chain(items(&item["choices"]))
            .take(6)
        {
            let text = option.as_str().unwrap_or_else(|| string(option, "label"));
            if bounded(text, 80) {
                body = body.child(paragraph(text, t.secondary).selectable(true));
            }
        }
    }
    if !shown {
        body = body.child(paragraph("Bud is waiting for an answer.", t.prose));
    }
    body.child(paragraph(
        "This question can’t be answered here.",
        t.secondary,
    ))
}

pub fn preview(s: &mut State) {
    crate::home::preview(s);
    s.page = crate::state::Page::Chat;
    s.snapshot.pending_approvals.push(json!({
        "approval_id": "deck-audience",
        "tool": "ask_user",
        "args": {"questions": [{
            "header": "Audience",
            "question": "Who is the renewal deck for?",
            "context": "The client version leaves out internal pricing notes.",
            "options": [{"label": "Client"}, {"label": "Internal team"}]
        }]}
    }));
    s.snapshot.transcript.push(crate::state::Turn {
        role: "user".into(),
        text: "Make a six-slide renewal deck from the project notes.".into(),
        seq: Some(1),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Env;

    fn request() -> Value {
        json!({"approval_id": "decision", "tool": "ask_user", "args": {"questions": [{
            "header": "Audience",
            "question": "Who is the renewal deck for?",
            "context": "The client version leaves out internal pricing notes.",
            "options": [{"label": "Client"}, {"label": "Internal team"}]
        }]}})
    }

    #[test]
    fn catalog_matches_current_and_legacy_question_shapes() {
        let request = request();
        let decoded = decode(&request["args"]).unwrap();
        assert_eq!(decoded[0].options[1].label, "Internal team");
        assert_eq!(
            decoded[0].context.as_deref(),
            Some("The client version leaves out internal pricing notes.")
        );
        let free_text = decode(&json!({"questions": [{"header": "Name", "question": "Name?"}]}));
        assert!(free_text.unwrap()[0].options.is_empty());
        let legacy = decode(&json!({"question": "Which one?", "choices": ["A", "B"]})).unwrap();
        assert_eq!(legacy[0].header, "Question");
        assert_eq!(legacy[0].options[1].label, "B");

        for invalid in [
            json!({"questions": null, "question": "Don't use the legacy fallback"}),
            json!({"questions": []}),
            json!({"questions": [{"header": "A", "question": "A?", "options": [{"label": "Only"}]}]}),
            json!({"questions": [{"header": "A", "question": "A?", "context": {"url": "https://example.invalid"}}]}),
            json!({"questions": [{"header": "A", "question": "A?", "options": [{"label": "Same"}, {"label": "Same"}]}]}),
            json!({"questions": [{"header": "A", "question": "A?"}, {"header": "A", "question": "B?"}]}),
            json!({"questions": [{"header": "A", "question": "A?", "context": "x".repeat(401)}]}),
        ] {
            assert!(decode(&invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn real_chat_renders_options_and_malformed_cards_have_no_answer_control() {
        let mut invalid = request();
        invalid["approval_id"] = json!("invalid");
        invalid["args"]["questions"][0]["context"] = json!({"type": "arbitrary action"});
        let mut state = State::default();
        crate::home::preview(&mut state);
        state.page = crate::state::Page::Chat;
        state
            .snapshot
            .pending_approvals
            .extend([request(), invalid]);
        let mut runtime = crate::app()
            .init(move || state)
            .headless_runtime((720.0, 510.0), Env::default());
        runtime.frame(0.0);
        assert!(runtime.find("context-decision-0").is_some());
        assert!(runtime.find("answer-submit-decision").is_some());
        assert!(runtime.find("question-fallback").is_some());
        assert!(runtime.find("answer-submit-invalid").is_none());
        runtime.click("answer-decision-0-option-0");
        assert_eq!(runtime.state.choices["answer-decision-0"], ["Client"]);
        runtime.click("answer-decision-0-option-1");
        assert_eq!(
            runtime.state.choices["answer-decision-0"],
            ["Internal team"]
        );
    }

    #[test]
    fn answer_requires_the_viewed_session_and_pending_question() {
        let mut state = State::default();
        crate::home::preview(&mut state);
        state.snapshot.pending_approvals = vec![request()];
        assert_eq!(
            answer_path(&state, "preview", "decision").as_deref(),
            Some("sessions/preview/approvals/decision/answer")
        );
        assert!(answer_path(&state, "other", "decision").is_none());
        assert!(answer_path(&state, "preview", "../decision").is_none());
        state.snapshot.pending_approvals[0]["tool"] = json!("send_email");
        assert!(answer_path(&state, "preview", "decision").is_none());
        state.snapshot.pending_approvals.clear();
        assert!(answer_path(&state, "preview", "decision").is_none());
    }
}
