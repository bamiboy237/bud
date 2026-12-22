use std::collections::HashSet;

use rune::{Color, El, TextEdit, Tx, col, el, row, tok::TextStyle};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    actions::{ComponentAction, answer_path, dispatch, origin_json},
    state::{Page, State, Turn, items, string},
    theme::{CHECK, Theme, action, card, icon_sized, input, label, paragraph},
};

const MAX_QUESTIONS: usize = 10;
const MAX_ANSWER_CHARS: usize = 2_000;
const PROMPT: TextStyle = TextStyle::new(15.5, 400.0).lh(24.0);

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

const CUSTOM_MODE: &str = "custom-answer-mode";

pub(crate) fn custom_answer_id(s: &State) -> Option<&str> {
    let [request] = s.snapshot.pending_approvals.as_slice() else {
        return None;
    };
    let id = string(request, "approval_id");
    (s.field(CUSTOM_MODE) == format!("{}:{id}", s.session)
        && !s.snoozed.contains(&format!("approval:{id}"))
        && answer_path(s, &s.session, id).is_some()
        && decode(&request["args"]).is_some_and(|questions| questions.len() == 1))
    .then_some(id)
}

pub(crate) fn answer_fields_composing(s: &State, id: &str) -> bool {
    if custom_answer_id(s) == Some(id) {
        return s.field_is_composing(&format!("custom-answer-{id}"));
    }
    let Some(request) = s
        .snapshot
        .pending_approvals
        .iter()
        .find(|request| string(request, "approval_id") == id)
    else {
        return false;
    };
    let Some(questions) = decode(&request["args"]) else {
        return false;
    };
    let standalone = questions.len() == 1
        && s.snapshot.pending_approvals.len() == 1
        && questions[0].context.is_none();
    !standalone
        && (0..questions.len()).any(|index| s.field_is_composing(&format!("answer-{id}-{index}")))
}

pub(crate) fn cancel_custom_answer(s: &mut State) {
    if let Some(id) = custom_answer_id(s) {
        s.cancel_field_composition(&format!("custom-answer-{id}"));
    }
    s.fields.remove(CUSTOM_MODE);
}

pub(crate) fn submit_custom_answer(s: &mut State, tx: &mut Tx, id: &str, answer: &str) {
    if s.busy
        || custom_answer_id(s) != Some(id)
        || answer_fields_composing(s, id)
        || !bounded(answer, MAX_ANSWER_CHARS)
    {
        return;
    }
    let Some(questions) = decode(&s.snapshot.pending_approvals[0]["args"]) else {
        return;
    };
    dispatch(
        s,
        tx,
        ComponentAction::SubmitQuestion {
            session: s.session.clone(),
            approval_id: id.to_owned(),
            payload: json!({"answers":[{"header":questions[0].header,"selected":[],"custom":answer.trim()}],"origin":origin_json()}),
        },
    );
}

pub fn view(s: &State, request: &Value, t: Theme) -> El {
    let id = string(request, "approval_id");
    let args = &request["args"];
    let Some(questions) = decode(args).filter(|_| answer_path(s, &s.session, id).is_some()) else {
        return card(t).padding(10.0).max_w(360.0).child(fallback(args, t));
    };

    let standalone = questions.len() == 1
        && s.snapshot.pending_approvals.len() == 1
        && questions[0].context.is_none();
    let custom_active = custom_answer_id(s) == Some(id);
    let locked = s.busy || s.approval_in_flight.is_some() || answer_fields_composing(s, id);
    let mut answers = Vec::with_capacity(questions.len());
    let mut body = col().key(format!("approval-{id}")).w_full().gap(8.0);
    let mut standalone_multiple = None;
    for (index, question) in questions.into_iter().enumerate() {
        let key = format!("answer-{id}-{index}");
        let selected = s.choices.get(&key).map_or(&[][..], Vec::as_slice);
        let custom =
            (selected.is_empty() && !s.field(&key).is_empty()).then(|| s.field(&key).to_owned());
        let mut group = col()
            .key(format!("question-{id}-{index}"))
            .w_full()
            .gap(6.0)
            .child(
                label(question.question, PROMPT, t.ink)
                    .w_full()
                    .wrap_anywhere(),
            );
        if let Some(context) = question.context {
            group = group.child(
                paragraph(context, t.secondary)
                    .key(format!("context-{id}-{index}"))
                    .selectable(true),
            );
        }
        let multi = question.multi_select;
        let has_options = !question.options.is_empty();
        if custom_active {
            let edit = format!("custom-answer-{id}");
            let mut chips = row().w_full().max_w(400.0).flex_wrap().gap(8.0);
            for option in question.options {
                let option = option.label;
                let edit = edit.clone();
                chips = chips.child(
                    action(&option, t)
                        .min_h(28.0)
                        .max_w(320.0)
                        .min_w(0.0)
                        .px(8.0)
                        .py(4.0)
                        .press_on_return()
                        .disabled(locked)
                        .fill(t.fill)
                        .radius(8.0)
                        .child(
                            label(&option, TextStyle::new(13.5, 400.0).lh(18.0), t.ink)
                                .min_w(0.0)
                                .wrap_anywhere(),
                        )
                        .on_press(move |st: &mut State, tx: &mut Tx| {
                            if locked || st.field_is_composing(&edit) {
                                return;
                            }
                            if st.field(&edit).trim().is_empty() {
                                st.fields.insert(edit.clone(), TextEdit::new(&option));
                            }
                            tx.focus(edit.clone(), false);
                        }),
                );
            }
            return if has_options {
                body.child(group.child(chips))
            } else {
                body.child(group)
            };
        }
        let mut options = card(t)
            .key(format!("{key}-options"))
            .w_full()
            .max_w(400.0)
            .radius(t.radius.card)
            .padding(6.0)
            .gap(2.0);
        for (option_index, option) in question.options.into_iter().enumerate() {
            let value = option.label;
            let picked = selected.contains(&value);
            let key = key.clone();
            let mut content = col()
                .key(format!("{key}-option-copy-{option_index}"))
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(label(&value, TextStyle::new(14.5, 500.0).lh(20.0), t.ink).wrap_anywhere());
            if let Some(description) = option
                .description
                .filter(|text| !text.trim().is_empty() && text.trim() != value.trim())
            {
                content = content.child(paragraph(description, t.secondary));
            }
            let commit = standalone && !multi;
            let request = request.clone();
            let session = s.session.clone();
            let header = question.header.clone();
            options = options.child(
                action(&value, t)
                    .key(format!("{key}-option-{option_index}"))
                    .role(if multi { "checkbox" } else { "radio" })
                    .disabled(locked)
                    .checked(picked)
                    .label(value.clone())
                    .press_on_return()
                    .w_full()
                    .min_h(36.0)
                    .px(8.0)
                    .py(8.0)
                    .gap(8.0)
                    .items_start()
                    .radius(t.radius.sm)
                    .fill(if picked && !multi {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .child(
                        row().key("choice-indicator").size(16.0, 20.0).shrink_by(0.0).center().child({
                            let mut indicator = el().size(16.0, 16.0).center().radius(if multi { 4.0 } else { 8.0 });
                            if picked {
                                indicator = indicator.fill(t.primary);
                                let mark = if multi {
                                    icon_sized(CHECK, 11.0, 1.8, t.on_primary)
                                } else {
                                    el().size(7.0, 7.0).radius(3.5).fill(t.on_primary)
                                };
                                indicator = indicator.child(crate::review_motion::reveal_without_exit(mark.key("choice-confirmed"), t));
                            } else {
                                indicator = indicator.border(1.0, t.secondary);
                            }
                            indicator
                        })
                    ).child(content)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        if locked { return; }
                        if commit {
                            if !s.busy && s.session == session && s.snapshot.pending_approvals.contains(&request) {
                                dispatch(s, tx, ComponentAction::SubmitQuestion {
                                    session: session.clone(),
                                    approval_id: string(&request, "approval_id").to_owned(),
                                    payload: json!({"answers":[{"header":header,"selected":[value]}],"origin":origin_json()}),
                                });
                            }
                            return;
                        }
                        dispatch(
                            s,
                            tx,
                            ComponentAction::Select {
                                group: key.clone(),
                                value: value.clone(),
                                multi,
                            },
                        );
                    }),
            );
        }
        if standalone && multi && has_options {
            standalone_multiple = Some((group, options));
        } else {
            if has_options {
                group = group.child(options);
            }
            if standalone {
                let request = request.clone();
                let session = s.session.clone();
                let mode = format!("{session}:{id}");
                let edit = format!("custom-answer-{id}");
                body = body.child(
                    group.child(
                        crate::theme::inline("Your answer", t)
                            .key(format!("{key}-custom"))
                            .disabled(s.busy)
                            .on_press(move |st: &mut State, tx: &mut Tx| {
                                if !st.busy
                                    && st.session == session
                                    && st.snapshot.pending_approvals.contains(&request)
                                {
                                    st.fields.insert(CUSTOM_MODE.into(), TextEdit::new(&mode));
                                    tx.focus(edit.clone(), false);
                                }
                            }),
                    ),
                );
                if !multi {
                    return body;
                }
            } else {
                body = body.child(
                    group.child(
                        input(s, key.clone(), "Your answer", t)
                            .on_input_change(move |st: &mut State, _| {
                                st.choices.remove(&key);
                            })
                            .w_full()
                            .max_w(360.0)
                            .single_line()
                            .max_len(MAX_ANSWER_CHARS),
                    ),
                );
            }
        }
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
    let payload = json!({"answers": answers, "origin": origin_json()});
    let enabled = complete && !locked;
    let intent_key = format!("answer-submit-{id}");
    let button = crate::cards::approval_button("Continue", t, enabled)
        .press_on_return()
        .key(&intent_key)
        .disabled(!enabled);
    let button = if enabled {
        button.on_press(move |s: &mut State, tx: &mut Tx| {
            dispatch(
                s,
                tx,
                ComponentAction::SubmitQuestion {
                    session: session.clone(),
                    approval_id: id.clone(),
                    payload: payload.clone(),
                },
            );
        })
    } else {
        button
    };
    let footer =
        row()
            .w_full()
            .max_w(400.0)
            .justify_end()
            .child(crate::cards::review_intent_button(
                button,
                &intent_key,
                enabled,
            ));
    if let Some((group, options)) = standalone_multiple {
        return body.child(
            group.child(
                options
                    .child(crate::theme::hairline(t))
                    .child(footer.padding(6.0)),
            ),
        );
    }
    body.child(footer)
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

pub(crate) fn preview_chat(s: &mut State, _title: &str, text: &str) {
    crate::home::preview(s);
    s.page = Page::Chat;
    s.snapshot.pending_approvals.clear();
    s.snapshot.transcript.clear();
    preview_turn(s, "user", text, Vec::new());
}

pub(crate) fn preview_turn(s: &mut State, role: &str, text: &str, receipts: Vec<Value>) {
    s.snapshot.transcript.push(Turn {
        role: role.into(),
        text: text.into(),
        message_id: None,
        seq: Some(s.snapshot.transcript.len() as u64 + 1),
        approval_receipts: receipts,
        memory_used: Vec::new(),
        browser_frames: Vec::new(),
        attachments: Vec::new(),
    });
}

fn preview_question(s: &mut State, id: &str, question: Value) {
    s.snapshot.pending_approvals.push(json!({
        "approval_id": id, "tool": "ask_user", "args": {"questions": [question]}
    }));
}

pub fn preview(s: &mut State) {
    preview_chat(
        s,
        "Renewal deck",
        "Make a six-slide renewal deck from the project notes.",
    );
    preview_question(
        s,
        "deck-audience",
        json!({
            "header":"Audience", "question":"Who is the renewal deck for?",
            "context":"The client version leaves out internal pricing notes.",
            "options":[{"label":"Client"}, {"label":"Internal team"}]
        }),
    );
}

pub fn preview_single_choice(s: &mut State) {
    preview_chat(
        s,
        "Dinner tonight",
        "Can you find me a good restaurant for tonight?",
    );
    preview_question(
        s,
        "dinner",
        json!({
            "header":"Dining companion", "question":"Who are you going with?",
            "options": (["Just me", "A date", "Friends", "Family"].map(|label| json!({"label":label})))
        }),
    );
    s.choices
        .insert("answer-dinner-0".into(), vec!["A date".into()]);
}

pub fn preview_multiple_choice(s: &mut State) {
    preview_chat(s, "Chicago weekend", "Help me plan my weekend in Chicago.");
    preview_question(
        s,
        "chicago",
        json!({
            "header":"Weekend preferences", "question":"What would you like to make time for?",
            "multi_select":true, "options": (["Restaurants", "Museums & galleries", "Live music",
                "Outdoor activities", "Shopping", "Architecture"].map(|label| json!({"label":label})))
        }),
    );
    s.choices.insert(
        "answer-chicago-0".into(),
        ["Restaurants", "Live music", "Architecture"]
            .map(str::to_owned)
            .into(),
    );
}

pub fn preview_contextual_clarification(s: &mut State) {
    preview_chat(
        s,
        "Saturday photos",
        "Send the photos from Saturday to Alex.",
    );
    preview_question(
        s,
        "alex",
        json!({
            "header":"Recipient", "question":"Which Alex?",
            "options":[{"label":"Alex Morgan", "description":"Messages"},
                {"label":"Alex Chen", "description":"Email"},
                {"label":"Alex Rivera", "description":"Messages"}]
        }),
    );
}

pub fn preview_custom_answer(s: &mut State) {
    preview_chat(
        s,
        "Interview prep",
        "Help me prepare for my interview tomorrow.",
    );
    preview_question(
        s,
        "interview",
        json!({
            "header":"Role", "question":"What role are you interviewing for?",
            "options":[{"label":"Product designer"},{"label":"Software engineer"},{"label":"Product manager"}]
        }),
    );
    s.fields.insert(
        CUSTOM_MODE.into(),
        TextEdit::new(format!("{}:interview", s.session)),
    );
    s.fields.insert(
        "custom-answer-interview".into(),
        TextEdit::new("Product design lead"),
    );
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
        runtime.click("answer-decision-0");
        runtime.key(rune::KeyEvent {
            key: rune::Key::Text("Custom".into()),
            mods: Default::default(),
        });
        runtime.frame(0.0);
        runtime.click("answer-decision-0-option-0");
        assert_eq!(runtime.state.field("answer-decision-0"), "Custom");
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

#[cfg(test)]
#[test]
fn long_option_selection_keeps_label_geometry_and_focus_stable() {
    for size in [(720., 510.), (1120., 780.)] {
        let mut rt = crate::app().init(|| {
            let mut s=State::default();
            preview_chat(&mut s,"Choose recipient","Which account?");
            preview_question(&mut s,"long-choice",json!({
                "header":"Account","question":"Which account?",
                "context":"The recipient and account are separate.",
                "options":[{"label":"a".repeat(65),"description":"Use this account to send email."},{"label":"Another account"}]
            }));
            s
        }).headless_runtime(size,rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        let key = "answer-long-choice-0-option-copy-0";
        let before = rt.presented(key).unwrap().0;
        rt.window_focus(true);
        rt.update(|_, tx| tx.focus("answer-long-choice-0-option-0", true));
        rt.frame(0.0);
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.0);
        let after = rt.presented(key).unwrap().0;
        assert_eq!(
            rt.state.choices["answer-long-choice-0"],
            vec!["a".repeat(65)]
        );
        assert!(
            (before[0] - after[0]).abs() < 1.
                && (before[2] - after[2]).abs() < 1.
                && (before[3] - after[3]).abs() < 1.
        );
        assert_eq!(
            rt.presented_focus_key(),
            Some("answer-long-choice-0-option-0")
        );
        assert!(!rt.state.busy);
    }
}

#[cfg(test)]
#[test]
fn inline_question_continue_waits_for_its_own_native_ime_candidate() {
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
            s.fields.insert(
                "answer-deck-audience-0".into(),
                TextEdit::new("Client review"),
            );
            s
        })
        .headless_runtime((1120., 780.), rune::Env::default());
    rt.frame(0.0);
    rt.click("answer-deck-audience-0");
    rt.ime(rune::Ime::Preedit("candidate".into(), None, Vec::new()));
    rt.frame(0.0);
    assert!(answer_fields_composing(&rt.state, "deck-audience"));
    assert!(!answer_fields_composing(&rt.state, "unrelated-request"));
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Continue") && node.is_disabled())
    );
    let [x, y, w, h] = rt.presented("answer-submit-deck-audience").unwrap().0;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.frame(0.0);
    if rt.state.field_is_composing("answer-deck-audience-0") {
        rt.ime(rune::Ime::Commit(" committed".into()));
        rt.frame(0.0);
    }
    assert!(!rt.state.field_is_composing("answer-deck-audience-0"));
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.0);
    assert!(
        !rt.state.busy,
        "disabled Continue cannot submit after preedit blur"
    );
    rt.click("answer-deck-audience-0");
    rt.ime(rune::Ime::Preedit(String::new(), None, Vec::new()));
    rt.frame(0.0);
    assert!(!answer_fields_composing(&rt.state, "deck-audience"));
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Continue") && !node.is_disabled())
    );
}
