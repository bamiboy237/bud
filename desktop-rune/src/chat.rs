use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use rune::{El, ScrollSpec, Span, TextEdit, auto_grow, col, el, row, text_input};
use serde_json::{Value, json};

use crate::{
    state::{Page, State, items, string},
    theme::{
        BODY, LABEL, MARKDOWN_WEIGHT, META, ROW_TITLE, Theme, button, card, content, dot, icon,
        input, label, paragraph, space,
    },
};

const SEND: &str = "M10 15V5 M5.5 9.5 10 5l4.5 4.5";

pub fn view(s: &State, t: Theme) -> El {
    let mut timeline = content(592.0).pt(32.0).pb(22.0).gap(22.0);
    for (index, turn) in s.snapshot.transcript.iter().enumerate() {
        let key = format!(
            "turn-{}",
            turn.seq
                .map_or_else(|| format!("local-{index}"), |seq| seq.to_string())
        );
        timeline = timeline.child(if turn.role == "user" {
            row().key(key).w_full().justify_end().child(
                label(&turn.text, BODY, t.prose)
                    .max_w(475.0)
                    .wrap()
                    .selectable(true)
                    .px(14.0)
                    .py(9.0)
                    .radius(10.0)
                    .fill(t.fill),
            )
        } else {
            col()
                .key(key)
                .w_full()
                .gap(5.0)
                .child(label("Bud", LABEL, t.secondary))
                .child(markdown(&turn.text, t))
        });
    }
    if !s.stream.is_empty() {
        timeline = timeline.child(
            col()
                .key("live-reply")
                .w_full()
                .gap(5.0)
                .child(label("Bud", LABEL, t.secondary))
                .child(markdown(
                    &s.stream
                        .iter()
                        .map(|(_, text)| text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n\n"),
                    t,
                )),
        );
    }
    for card in &s.snapshot.pending_approvals {
        timeline = timeline.child(approval(s, card, t));
    }
    for item in &s.snapshot.pending_setup {
        let capability = string(item, "capability");
        let site = string(item, "url").to_owned();
        let check = format!("setup/{capability}/check");
        let cancel = format!("setup/{capability}/cancel");
        let mut actions = row().gap(8.0).child(
            button("Dismiss setup", t, false)
                .disabled(s.busy)
                .on_press(move |s: &mut State| s.session_action(&cancel, None)),
        );
        if !site.is_empty() {
            actions = actions.child(button("Open setup", t, false).on_press(
                move |s: &mut State, tx: &mut rune::Tx| crate::onboarding::open_link(s, tx, &site),
            ));
        }
        timeline = timeline.child(
            card(t)
                .key(format!("setup-{capability}"))
                .gap(8.0)
                .padding(15.0)
                .child(label(string(item, "label"), LABEL, t.ink))
                .child(paragraph(string(item, "reason"), t.secondary))
                .child(
                    actions.child(
                        button("Check connection", t, true)
                            .disabled(s.busy)
                            .on_press(move |s: &mut State| s.session_action(&check, None)),
                    ),
                ),
        );
    }
    if s.snapshot.run_active && s.stream.is_empty() {
        timeline = timeline.child(
            row()
                .key("working")
                .items_center()
                .gap(8.0)
                .child(dot(t.accent, 5.0))
                .child(label("Working…", META, t.secondary)),
        );
    } else if s.snapshot.transcript.is_empty()
        && s.snapshot.pending_approvals.is_empty()
        && s.snapshot.pending_setup.is_empty()
    {
        timeline = timeline.child(
            label("Start a conversation", BODY, t.secondary)
                .key("empty")
                .pt(32.0),
        );
    }

    col()
        .w_full()
        .min_h(0.0)
        .grow(1.0)
        .items_center()
        .child(
            col()
                .key("transcript")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .items_center()
                .scroll(ScrollSpec::stick_bottom())
                .child(timeline),
        )
        .child(composer(s, t))
}

pub fn composer(s: &State, t: Theme) -> El {
    let active = s.snapshot.run_active;
    let paused = s.snapshot.queue_paused;
    let enabled = !s.sending && !s.draft.text.trim().is_empty();
    let hint = if active {
        "Send a follow-up"
    } else {
        "Ask Bud"
    };
    let field = text_input(&s.draft, BODY)
        .key("draft")
        .label(hint)
        .w_full()
        .min_h(21.0)
        .color(t.prose)
        .placeholder(hint, t.muted)
        .caret(t.ink, t.accent.alpha(0.22))
        .max_len(100_000)
        .on_edit(|s: &mut State| &mut s.draft)
        .on_submit(|s: &mut State, _| s.send_message());
    let send = el()
        .key("send")
        .role("button")
        .label("Send")
        .help("Send")
        .focusable(true)
        .focus_ring(1.0, 2.0, t.accent)
        .disabled(!enabled)
        .size(28.0, 28.0)
        .shrink_by(0.0)
        .radius(14.0)
        .center()
        .fill(if enabled { t.fill } else { t.strong_rule })
        .border(1.0, t.strong_rule)
        .child(icon(SEND, if enabled { t.ink } else { t.secondary }))
        .on_press(State::send_message);
    let mut dock = content(592.0).key("composer-dock").pb(16.0).gap(8.0);
    if let Some(error) = &s.stream_error {
        dock = dock.child(label(format!("{error} Reconnecting…"), META, t.secondary).wrap());
    }
    if s.page == Page::Chat && (active || paused || !s.snapshot.queued_messages.is_empty()) {
        let queue = &s.snapshot.queued_messages;
        for item in queue {
            dock = dock.child(
                label(
                    format!("Queued · {}", string(item, "text")),
                    META,
                    t.secondary,
                )
                .key(string(item, "message_id"))
                .w_full()
                .wrap(),
            );
        }
        let mut bar = row()
            .key("queue-controls")
            .items_center()
            .gap(8.0)
            .child(label(
                if paused {
                    "Queue paused"
                } else {
                    "Bud is working"
                },
                META,
                t.secondary,
            ))
            .child(space())
            .child(
                button(if paused { "Resume" } else { "Pause" }, t, false)
                    .help(if paused {
                        "Resume queued messages"
                    } else {
                        "Pause queued messages"
                    })
                    .disabled(s.busy)
                    .on_press(move |s: &mut State| {
                        s.session_action(
                            if paused {
                                "queue/resume"
                            } else {
                                "queue/pause"
                            },
                            None,
                        )
                    }),
            );
        if active {
            bar = bar.child(
                button("Stop", t, false)
                    .disabled(s.busy)
                    .on_press(|s: &mut State| s.session_action("stop", None)),
            );
        }
        dock = dock.child(bar);
    }
    dock.child(
        row()
            .key("composer")
            .w_full()
            .items_center()
            .gap(10.0)
            .px(13.0)
            .py(10.0)
            .radius(12.0)
            .fill(t.composer)
            .border(1.0, t.composer_border)
            .child(auto_grow(field, 1, 5).grow(1.0).min_w(0.0))
            .child(send),
    )
}

fn approval(s: &State, approval: &Value, t: Theme) -> El {
    let id = string(approval, "approval_id");
    let tool = string(approval, "tool");
    let mut card = card(t)
        .key(format!("approval-{id}"))
        .max_w(460.0)
        .gap(10.0)
        .padding(12.0);
    if tool == "ask_user" {
        return card
            .child(label("Question", LABEL, t.ink))
            .child(question(s, approval, t));
    }

    let preview = &approval["preview"];
    let title = match tool {
        "GMAIL_SEND_EMAIL" | "gmail_send_email" | "send_email" => "Send email".to_owned(),
        "GMAIL_REPLY_TO_THREAD" => "Reply to email".to_owned(),
        _ => tool.to_lowercase().replace('_', " "),
    };
    card = card.child(
        row()
            .items_center()
            .gap(8.0)
            .child(dot(t.accent, 6.0))
            .child(label(title, ROW_TITLE, t.row_ink))
            .child(space())
            .child(label("Approval required", META, t.muted)),
    );
    let mut details = Vec::new();
    if let Some(subject) = preview["subject"].as_str() {
        details.push(label(subject, ROW_TITLE, t.row_ink).w_full().wrap());
    }
    for (key, name) in [("to", "To"), ("cc", "Cc"), ("bcc", "Bcc")] {
        let recipients: Vec<_> = items(&preview["messages"])
            .iter()
            .flat_map(|message| items(&message[key]))
            .filter_map(Value::as_str)
            .collect();
        if !recipients.is_empty() {
            details.push(label(format!("{name}  {}", recipients.join(", ")), META, t.muted).wrap());
        }
    }
    let body = preview["proposed_body_text"]
        .as_str()
        .or(preview["unavailable_reason"].as_str());
    if let Some(body) = body {
        details.push(paragraph(body, t.prose).selectable(true));
    } else if let Some(args) = approval["args"].as_object() {
        details.extend(args.iter().map(|(key, value)| {
            let value = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            paragraph(format!("{}  {value}", key.replace('_', " ")), t.prose).selectable(true)
        }));
    }
    if !details.is_empty() {
        card = card.child(
            col()
                .w_full()
                .gap(4.0)
                .px(12.0)
                .py(9.0)
                .radius(8.0)
                .fill(t.well)
                .border(1.0, t.rule)
                .children(details),
        );
    }
    card.child(row().justify_end().gap(8.0).children([("Deny", false), ("Approve", true)].map(|(title, approved)| {
        let endpoint = format!("approvals/{id}");
        button(title, t, approved).disabled(s.busy).on_press(move |s: &mut State| {
            s.session_action(&endpoint, Some(json!({"approved": approved, "origin": {"channel": "desktop", "client_id": "bud-rune"}})));
        })
    })))
}

fn question(s: &State, approval: &Value, t: Theme) -> El {
    let id = string(approval, "approval_id");
    let args = &approval["args"];
    let legacy;
    let questions = if args["questions"].is_array() {
        items(&args["questions"])
    } else {
        legacy = [json!({"header": "Question", "question": args["question"],
            "options": items(&args["choices"]).iter().map(|v| json!({"label":v})).collect::<Vec<_>>()})];
        &legacy
    };

    let mut body = col().w_full().gap(10.0);
    let mut answers = Vec::new();
    let mut complete = true;
    for (index, question) in questions.iter().enumerate() {
        let key = format!("answer-{id}-{index}");
        let multi = question["multi_select"] == true;
        let selected = s.choices.get(&key).cloned().unwrap_or_default();
        let custom = s.field(&key);
        complete &= !selected.is_empty() || !custom.is_empty();
        answers.push(json!({"header": question["header"],
            "selected": if custom.is_empty() { selected.clone() } else { Vec::new() },
            "custom": (!custom.is_empty()).then_some(custom)}));

        let mut options = row().gap(6.0).flex_wrap();
        for option in items(&question["options"]) {
            let value = string(option, "label").to_owned();
            let active = selected.contains(&value) && custom.is_empty();
            let key = key.clone();
            options = options.child(
                button(&value, t, active)
                    .help(string(option, "description"))
                    .on_press(move |s: &mut State| {
                        s.fields.remove(&key);
                        let picked = s.choices.entry(key.clone()).or_default();
                        if let Some(index) = picked.iter().position(|v| v == &value) {
                            picked.remove(index);
                        } else {
                            if !multi {
                                picked.clear();
                            }
                            picked.push(value.clone());
                        }
                    }),
            );
        }
        body = body
            .child(paragraph(string(question, "question"), t.ink))
            .child(options)
            .child(input(s, key, "Your answer", t).w_full().single_line());
    }
    let endpoint = format!("approvals/{id}/answer");
    body.child(row().justify_end().child(button("Answer", t, true).disabled(!complete || s.busy)
        .on_press(move |s: &mut State| {
            s.session_action(&endpoint, Some(json!({"answers": answers, "origin": {"channel": "desktop", "client_id": "bud-rune"}})));
        })))
}

fn markdown(source: &str, t: Theme) -> El {
    let mut block = String::new();
    let mut spans = Vec::new();
    let mut blocks = Vec::new();
    let mut code = None;
    let mut heading = false;
    let mut inline = Vec::new();
    let mut lists = Vec::new();
    let flush = |blocks: &mut Vec<El>, block: &mut String, spans: &mut Vec<Span>, heading| {
        if !block.is_empty() {
            blocks.push(
                label(
                    std::mem::take(block),
                    if heading { LABEL } else { BODY },
                    if heading { t.row_ink } else { t.prose },
                )
                .w_full()
                .wrap()
                .spans(std::mem::take(spans))
                .selectable(true),
            );
        }
    };
    for event in Parser::new_ext(source, Options::ENABLE_STRIKETHROUGH) {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                flush(&mut blocks, &mut block, &mut spans, heading);
                code = Some(match kind {
                    CodeBlockKind::Fenced(language) => language.into_string(),
                    CodeBlockKind::Indented => String::new(),
                });
            }
            Event::End(TagEnd::CodeBlock) => {
                let language = code.take().unwrap_or_default();
                let mut panel = col()
                    .w_full()
                    .gap(6.0)
                    .padding(12.0)
                    .radius(8.0)
                    .fill(t.rail)
                    .border(1.0, t.rule);
                if !language.is_empty() {
                    panel = panel.child(label(language, META.mono(), t.secondary));
                }
                blocks.push(
                    panel.child(
                        label(block.trim_end(), META.mono().lh(18.0), t.ink)
                            .w_full()
                            .wrap_anywhere()
                            .selectable(true),
                    ),
                );
                block.clear();
            }
            Event::Start(Tag::Heading { .. }) => heading = true,
            Event::End(TagEnd::Heading(_)) => {
                flush(&mut blocks, &mut block, &mut spans, heading);
                heading = false;
            }
            Event::Start(Tag::List(first)) => lists.push(first),
            Event::Start(Tag::Item) => match lists.last_mut() {
                Some(Some(number)) => {
                    block.push_str(&format!("{number}. "));
                    *number += 1;
                }
                _ => block.push_str("•  "),
            },
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::End(TagEnd::Paragraph | TagEnd::Item) => {
                flush(&mut blocks, &mut block, &mut spans, heading)
            }
            Event::Start(Tag::Strong | Tag::Emphasis | Tag::Link { .. }) => {
                inline.push(block.len())
            }
            Event::End(kind @ (TagEnd::Strong | TagEnd::Emphasis | TagEnd::Link)) => {
                if let Some(start) = inline.pop() {
                    let span = Span::new(start, block.len());
                    spans.push(match kind {
                        TagEnd::Strong => span.weight(MARKDOWN_WEIGHT).color(t.emphasis),
                        TagEnd::Emphasis => span.italic(),
                        _ => Span {
                            underline: Some(t.accent),
                            ..span.color(t.accent)
                        },
                    });
                }
            }
            Event::Code(value) => {
                let start = block.len();
                block.push_str(&value);
                spans.push(Span {
                    bg: Some(t.fill),
                    bg_pad: 2.0,
                    ..Span::new(start, block.len()).mono()
                });
            }
            Event::Text(value) | Event::Html(value) | Event::InlineHtml(value) => {
                block.push_str(&value)
            }
            Event::SoftBreak => block.push(' '),
            Event::HardBreak => block.push('\n'),
            Event::Rule => blocks.push(crate::theme::hairline(t)),
            _ => {}
        }
    }
    flush(&mut blocks, &mut block, &mut spans, heading);
    col().w_full().gap(7.0).children(blocks)
}

pub fn preview(s: &mut State) {
    crate::home::preview(s);
    s.page = Page::Chat;
    s.snapshot = serde_json::from_value(json!({
        "last_seq": 8, "run_active": false, "queue_paused": false, "queued_messages": [],
        "transcript": [
            {"role": "user", "seq": 2, "text": "When does Priya need the Northwind milestone list?"},
            {"role": "assistant", "seq": 3, "text": "Priya asked for a short update by **Friday afternoon** so she can set the agenda for next week’s sync."},
            {"role": "user", "seq": 6, "text": "Draft a reply with the revised handoff date."},
            {"role": "assistant", "seq": 8, "text": "I drafted a reply for your review."}
        ],
        "pending_approvals": [{"approval_id": "preview", "tool": "send_email", "args": {},
            "preview": {"subject": "Northwind milestone check-in", "messages":[{"to":["Priya Nair"]}],
                "proposed_body_text":"Hi Priya, the Northwind handoff is set for Friday. I’ll send the milestone list ahead of our sync."}}]
    })).expect("valid chat scene");
    s.draft = TextEdit::default();
}
