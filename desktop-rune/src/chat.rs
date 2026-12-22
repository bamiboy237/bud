use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use reqwest::Method;
use rune::{
    El, Key, Link, LinkPaint, ScrollSpec, Span, TextEdit, Tx, auto_grow, col, row, text_input,
};
use serde_json::{Value, json};

use crate::{
    actions::{ComponentAction, dispatch},
    cards,
    components::{permission_card, receipt_card, render_surface, task_bar, task_status},
    state::{Activity, Page, ReviewLane, ReviewStep, State, items, string},
    theme::{
        BODY as COMPOSER_BODY, EMAIL_BODY as BODY, ICON_CLOSE, ICON_FILE, LABEL, MARKDOWN_WEIGHT,
        META, Theme, action, content, ghost_icon, hairline, icon, inline, label, space,
    },
};

const READING_WIDTH: f32 = 620.0;

pub(crate) const SEND_MOTION_SECONDS: f64 = 0.22;

pub(crate) fn poll_send_motion(s: &mut State, now: f64) -> bool {
    if s.send_motion_until.is_some_and(|deadline| {
        now >= deadline || !s.draft.text.trim().is_empty() || !s.attachments.is_empty()
    }) {
        s.send_motion_until = None;
        true
    } else {
        false
    }
}

fn composer_send(
    key: &str,
    title: &str,
    enabled: bool,
    sending: bool,
    accepted: Option<u64>,
    t: Theme,
) -> El {
    let color = if enabled {
        t.on_primary
    } else if accepted.is_some() || sending {
        t.secondary
    } else {
        t.disabled_ink
    };
    let arrow = crate::icon_motion::lookup("arrow-up").expect("catalog arrow-up");
    let glyph = if let Some(token) = accepted.filter(|_| !t.reduced_motion && !enabled && !sending)
    {
        arrow
            .play(
                t.icon.md,
                color,
                rune::AnimPlayback::play()
                    .once()
                    .speed(arrow.period_ms as f32 / (1000.0 * SEND_MOTION_SECONDS as f32))
                    .restart(token),
            )
            .key("composer-send-flight")
    } else {
        let symbol = arrow.still(t.icon.md, color).key("composer-send-symbol");
        if sending {
            crate::review_motion::running(symbol, t)
        } else {
            symbol
        }
    };
    let button = action(title, t)
        .key(key.to_owned())
        .help(if enabled { title } else { "" })
        // Keep the editing caret for pointer sends, while preserving Tab / Return.
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .press_on_return()
        .disabled(!enabled)
        .size(32.0, 32.0)
        .shrink_by(0.0)
        .radius(16.0)
        .clip_rounded(16.0)
        .center()
        .fill(if enabled { t.primary } else { t.send_idle })
        .hover_fill(t.primary.alpha(0.87))
        .press_fill(t.primary.alpha(0.76))
        .child(glyph);
    if enabled && !t.reduced_motion {
        button.press_scale(0.97).press_motion(
            rune::tok::motion::INSTANT,
            rune::Curve::tween(0.12, rune::Easing::EASE_OUT),
        )
    } else {
        button
    }
}

// A pointer release belongs to the control that was pressed down. A
// disabled action must not inherit the ready handler if the native input
// method commits on focus loss (or a request settles) before release.
fn committed_input_intent(button: El, blocked: bool) -> El {
    let shell = row()
        .key(if blocked {
            "send-ime-composing"
        } else {
            "send-ime-ready"
        })
        .size(32.0, 32.0)
        .shrink_by(0.0)
        .child(button);
    if blocked {
        // The unavailable control should keep the editing field focused, too.
        shell
            .preserve_focus_on_press(true)
            .on_press(|_: &mut State, tx: &mut Tx| tx.live_only())
    } else {
        shell
    }
}

#[cfg(test)]
#[test]
fn disabled_send_does_not_cover_the_latest_reply_with_a_tooltip() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview_empty(&mut s);
            s.draft = TextEdit::new("A message");
            s
        })
        .headless_runtime((720., 510.), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.);
    let [x, y, w, h] = rt.presented("send").unwrap().0;
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.frame(0.01);
    rt.frame(2.0);
    assert_eq!(rt.help_tooltip().map(|(text, _)| text), Some("Send"));
    rt.update(|s, _| s.draft = TextEdit::default());
    rt.frame(0.01);
    rt.frame(2.0);
    assert!(
        rt.help_tooltip().is_none(),
        "inactive Send covered the latest reply"
    );
}

#[cfg(test)]
#[test]
fn send_flight_is_one_shot_after_acceptance_and_respects_reduce_motion() {
    for reduce in [true, false] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s.draft = rune::TextEdit::default();
                s
            })
            .headless_runtime((840., 540.), rune::Env::default());
        rt.set_system_reduced_motion(reduce);
        rt.frame(0.);
        rt.update(|s, _| s.sending = true);
        rt.frame(0.);
        assert!(
            rt.find("composer-send-flight").is_none(),
            "pending is not accepted"
        );
        rt.update(|s, tx| {
            s.sending = false;
            s.show_accepted_send(tx);
        });
        rt.frame(0.01);
        assert_eq!(rt.find("composer-send-flight").is_some(), !reduce);
        rt.frame(0.41);
        assert!(
            rt.find("composer-send-flight").is_none(),
            "flight outlived its receipt"
        );
    }
}

#[cfg(test)]
#[test]
fn chat_reading_and_composing_share_a_column_with_long_content() {
    for width in [720., 1560.] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                let code = format!("Here is the result.\n\n```text\n{}\n```", "x".repeat(1400));
                s.snapshot.transcript = serde_json::from_value(json!([
                    {"role":"assistant","text":code}
                ]))
                .unwrap();
                s
            })
            .headless_runtime((width, 540.), rune::Env::default());
        rt.frame(0.);
        let ([x, _, w, _], _) = rt.presented("chat-reading-column").unwrap();
        let ([input_x, _, input_w, _], _) = rt.presented("composer-dock").unwrap();
        assert!((x - input_x).abs() < 0.5 && (w - input_w).abs() < 0.5);
        assert!(w <= READING_WIDTH + 56.5 && x + w <= width);
        let ([send_x, _, send_w, _], _) = rt.presented("send").unwrap();
        assert!(send_x + send_w <= input_x + input_w);
    }
}

#[cfg(test)]
#[test]
fn first_chat_composer_stays_bottom_docked_through_first_turn() {
    for (width, height) in [(720., 510.), (1120., 780.)] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_empty(&mut s);
                s
            })
            .headless_runtime((width, height), rune::Env::default());
        rt.frame(0.);
        let bottom = |rt: &rune::Runtime<State>| {
            let [_, y, _, h] = rt.presented("composer-dock").unwrap().0;
            y + h
        };
        let initial = bottom(&rt);
        let [x, y, w, h] = rt.presented("transcript").unwrap().0;
        let [px, py, pw, ph] = rt.presented("chat-empty-prompt").unwrap().0;
        assert!((px + pw / 2.0 - x - w / 2.0).abs() < 1.0);
        assert!((py + ph / 2.0 - y - h / 2.0).abs() < 1.0);
        if let Some(folder) = std::env::var_os("BUD_CHAT_EMPTY_QA_DIR") {
            let path =
                std::path::PathBuf::from(folder).join(format!("chat-empty-{}.png", width as u32));
            let size = (width as u32, height as u32);
            let rgba = crate::cpu_frame(&mut rt, size).unwrap();
            rune::render::write_png(&path, size.0, size.1, &rgba).unwrap();
        }

        assert!(initial > height - 40.0, "composer bottom: {initial}");
        rt.click("draft");
        rt.key(rune::KeyEvent {
            key: Key::Text("Hello Bud".into()),
            mods: Default::default(),
        });
        rt.frame(0.01);
        assert_eq!(rt.state.draft.text, "Hello Bud");
        assert!((bottom(&rt) - initial).abs() < 0.5);
        rt.update(|s, _| {
            s.snapshot.run_active = true;
        });
        rt.settle_all();
        rt.frame(0.65);
        assert!((bottom(&rt) - initial).abs() < 0.5);
        assert!(rt.find("chat-empty").is_none());
        rt.update(|s, _| {
            s.snapshot.run_active = false;
            s.snapshot.transcript =
                serde_json::from_value(json!([{"role":"user","text":"Hello Bud"}])).unwrap();
        });
        rt.settle_all();
        rt.frame(1.3);
        assert!((bottom(&rt) - initial).abs() < 0.5);
        assert_eq!(rt.presented_focus_key(), Some("draft"));
    }
}

#[cfg(test)]
#[test]
fn known_empty_chat_prompt_is_absent_during_hydration_and_error() {
    for preset in ["studio", "paper", "stone"] {
        for mode in ["light", "dark"] {
            for (w, h) in [(720., 510.), (1120., 780.)] {
                let mut rt = crate::app()
                    .init(move || {
                        let mut s = State::default();
                        preview_empty(&mut s);
                        s.docs.insert(
                            "settings",
                            json!({"appearance":{"theme":preset,"mode":mode}}),
                        );
                        s
                    })
                    .headless_runtime((w, h), rune::Env::default());
                rt.set_system_reduced_motion(mode == "dark");
                rt.frame(0.0);
                let dock = rt.presented("composer-dock").unwrap().0;
                assert!(rt.find("chat-empty-prompt").is_some());
                assert!(
                    rt.accessibility_tree()
                        .nodes
                        .iter()
                        .any(|(_, node)| node.label() == Some("What’s on your mind?"))
                );
                let capture = |rt: &mut rune::Runtime<State>, state: &str| {
                    if let Some(base) = std::env::var_os("BUD_CHAT_EMPTY_QA_DIR") {
                        let path = std::path::PathBuf::from(base)
                            .join(format!("{preset}-{mode}-{}-{state}.png", w as u32));
                        let size = (w as u32, h as u32);
                        let rgba = crate::cpu_frame(rt, size).unwrap();
                        rune::render::write_png(&path, size.0, size.1, &rgba).unwrap();
                    }
                };
                capture(&mut rt, "first");
                rt.update(|s, _| {
                    s.starting = true;
                    s.busy = true;
                });
                rt.frame(1.0 / 60.0);
                assert!(rt.find("chat-empty").is_none());
                assert_eq!(rt.presented("composer-dock").unwrap().0, dock);
                capture(&mut rt, "loading-existing");
                rt.update(|s,_| {
                    s.starting=false;s.busy=false;
                    s.snapshot.transcript=serde_json::from_value(json!([
                        {"role":"user","seq":1,"text":"What changed in the review?"},
                        {"role":"assistant","seq":2,"text":"The report is ready. All three milestones are confirmed."}
                    ])).unwrap();
                });
                rt.frame(1.0 / 60.0);
                assert!(rt.find("chat-empty").is_none());
                assert_eq!(rt.presented("composer-dock").unwrap().0, dock);
                capture(&mut rt, "hydrated");
                rt.update(|s, _| {
                    s.snapshot.transcript.clear();
                    s.stream_error = Some("Synthetic reconnect".into());
                });
                rt.frame(1.0 / 60.0);
                assert!(rt.find("chat-empty").is_none());
                assert!(rt.find("chat-reconnecting").is_some());
                rt.update(|s, _| {
                    s.stream_error = None;
                    s.snapshot.recent_runs.push(crate::state::RunOutcome {
                        status: "failed".into(),
                        kind: Some("network".into()),
                    });
                });
                rt.frame(1.0 / 60.0);
                assert!(rt.find("chat-empty").is_none());
            }
        }
    }
}

#[cfg(test)]
#[test]
fn typing_during_a_response_never_moves_stop_or_send() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s.snapshot.run_active = true;
            s.snapshot.pending_approvals.clear();
            s
        })
        .headless_runtime((720., 510.), rune::Env::default());
    rt.frame(0.);
    let stop = rt.presented("Stop").unwrap().0;
    let send = rt.presented("send").unwrap().0;
    rt.click("draft");
    rt.key(rune::KeyEvent {
        key: Key::Text("A follow-up".into()),
        mods: Default::default(),
    });
    rt.frame(0.08);
    assert_eq!(rt.presented("Stop").unwrap().0, stop);
    assert_eq!(rt.presented("send").unwrap().0, send);
    assert!(rt.state.can_send());
}

pub(crate) fn has_primary_composer(s: &State) -> bool {
    let detail = s.doc("task-detail");
    let showing_task =
        string(detail, "parent") == s.session && detail["task"]["task_id"].as_i64().is_some();
    s.page == Page::Chat
        && !s.session.is_empty()
        && !s.needs_onboarding
        && !s.onboarding_open
        && !crate::artifacts::is_open(s)
        && !s.in_activity()
        && !showing_task
}

pub fn view(s: &State, t: Theme, viewport_width: f32, viewport_height: f32) -> El {
    if let Some(view) = crate::artifacts::view(s, t, viewport_width) {
        return view;
    }
    if let Some(detail) = task_detail(s, t) {
        return detail;
    }
    let compact = viewport_height < 620.0;
    let inline_capture = crate::computer_flow::chat_preview(s, t);
    let has_inline_capture = inline_capture.is_some();
    let mut timeline = content(READING_WIDTH)
        .key("chat-reading-column")
        .pt(if compact {
            t.space.xl
        } else {
            t.space.xxl + 4.0
        })
        .pb(t.space.xl)
        .gap(t.space.sm);
    let mut activities = s.activities.as_slice();
    let mut review_slot = review_lane(s, t);
    for (index, turn) in s.snapshot.transcript.iter().enumerate() {
        let key = format!(
            "turn-{}",
            turn.seq
                .map_or_else(|| format!("local-{index}"), |seq| seq.to_string())
        );
        let count = activities.partition_point(|call| turn.seq.is_some_and(|seq| call.seq < seq));
        let (group, following) = activities.split_at(count);
        activities = following;
        if turn.role == "user"
            && (index == 0 || s.snapshot.transcript[index - 1].role != "assistant")
            && let Some(drafts) = turn
                .message_id
                .as_ref()
                .and_then(|id| s.previous_mail.get(id))
        {
            timeline =
                timeline.children(drafts.iter().map(|item| cards::previous_draft(s, item, t)));
        }
        // Keep short consecutive messages close without compressing the exchange
        // between the owner and Bud. Attachments belong to the same turn.
        let role_changed = index > 0 && s.snapshot.transcript[index - 1].role != turn.role;
        let turn_margin = if role_changed { t.space.xl } else { 0.0 };
        let mut block = if turn.role == "user" {
            if let Some(activity) = cards::activity(s, group, t) {
                timeline = timeline.child(activity);
            }
            col()
                .key(key)
                .w_full()
                .items_end()
                .gap(t.space.xs)
                .mt(turn_margin)
                .children(turn.attachments.iter().map(|file| attachment(file, t)))
                .children((!turn.text.is_empty()).then(|| {
                    label(&turn.text, BODY, t.ink)
                        .key("user-bubble")
                        .max_w(520.0)
                        .min_w(0.0)
                        .wrap_anywhere()
                        .selectable(true)
                        .px(12.0)
                        .py(8.0)
                        .radius(16.0)
                        .fill(t.user_bubble)
                }))
        } else {
            let mut block = col()
                .key(key.clone())
                .w_full()
                .gap(t.space.sm)
                .mt(turn_margin);
            if let Some(activity) = cards::activity(s, group, t) {
                block = block.child(activity);
            }
            if !turn.text.is_empty() {
                block = block.child(markdown(s, &key, &turn.text, t));
            }
            if let Some(drafts) = s
                .snapshot
                .transcript
                .get(index + 1)
                .filter(|next| next.role == "user")
                .and_then(|next| next.message_id.as_ref())
                .and_then(|id| s.previous_mail.get(id))
            {
                block = block.children(drafts.iter().map(|item| cards::previous_draft(s, item, t)));
            }
            let receipts = turn
                .approval_receipts
                .iter()
                .filter(|r| !s.review_lane.contains(string(r, "approval_id")))
                .collect::<Vec<_>>();
            if all_confirmed(s, &receipts) {
                block = block.child(receipt_group(s, &key, &receipts, t));
            } else {
                for receipt in receipts {
                    block = block.child(receipt_card(s, receipt, t));
                }
            }
            if inline_capture.is_none() && !turn.browser_frames.is_empty() {
                block = block.child(
                    inline("Open browser", t)
                        .key(format!("browser-{key}"))
                        .on_press(|s: &mut State| s.navigate(Page::Browser)),
                );
            }
            block
        };
        if turn.role != "user" {
            block = block.children(turn.attachments.iter().map(|file| attachment(file, t)));
        }
        timeline = timeline.child(block);
        if turn.seq.is_some()
            && turn.seq == s.review_lane.after
            && let Some(slot) = review_slot.take()
        {
            timeline = timeline.child(slot);
        }
    }
    if let Some(activity) = cards::activity(s, activities, t) {
        timeline = timeline.child(activity);
    }
    if !s.stream.is_empty() {
        timeline = timeline.child(
            col().key("live-reply").w_full().gap(5.0).child(markdown(
                s,
                "live",
                &s.stream
                    .iter()
                    .map(|(_, text)| text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n"),
                t,
            )),
        );
    }
    if let Some(slot) = review_slot {
        timeline = timeline.child(slot);
    }
    for card in &s.snapshot.pending_approvals {
        let approval = string(card, "approval_id");
        let id = format!("approval:{approval}");
        if s.snoozed.contains(&id) {
            timeline = timeline
                .child(restore(id, "snoozed review request", t).key(format!("review-{approval}")));
        } else if !ReviewLane::accepts(card) {
            timeline = timeline.child(
                col()
                    .w_full()
                    .key(format!("review-{approval}"))
                    .max_w(520.0)
                    .child(cards::approval(s, card, t)),
            );
        }
    }
    for item in &s.snapshot.pending_setup {
        timeline = timeline.child(permission_card(s, item, t));
    }
    for surface in s
        .snapshot
        .surfaces
        .iter()
        .filter(|surface| matches!(string(surface, "surface"), "" | "chat" | "both"))
    {
        let id = crate::home::surface_key(&s.session, surface);
        let result = if s.snoozed.contains(&id) {
            restore(id, string(surface, "title"), t)
        } else {
            render_surface(s, surface, t)
        };
        timeline = timeline.child(
            col()
                .key(format!("result-{}", string(surface, "surface_id")))
                .w_full()
                .child(result),
        );
    }
    if let Some(frame) = inline_capture {
        timeline = timeline.child(frame);
    }
    if s.snapshot.run_active
        && s.stream_error.is_none()
        && s.review_execution.is_empty()
        && !crate::file_flow::has_active_surface(s)
        && s.stream.is_empty()
        && s.snapshot.pending_approvals.is_empty()
        && s.snapshot.pending_setup.is_empty()
    {
        timeline = timeline.child(
            row().key("working").items_center().child(label(
                activities
                    .iter()
                    .rev()
                    .find(|call| call.result.is_none())
                    .map_or("Working…", |call| cards::active_step(&call.title)),
                META,
                t.secondary,
            )),
        );
    } else if let Some(failure) = (!s.in_activity()).then(|| failed_run(s, t)).flatten() {
        timeline = timeline.child(failure);
    } else if !s.snapshot.run_active
        && matches!(
            s.snapshot.status.as_str(),
            "failed" | "cancelled" | "interrupted"
        )
    {
        timeline = timeline.child(
            label(
                Theme::lifecycle_label(&s.snapshot.status),
                META,
                t.secondary,
            )
            .key("session-status"),
        );
    }
    if s.stream_error.is_some() {
        timeline = timeline.child(
            label("Reconnecting…", META, t.secondary)
                .key("chat-reconnecting")
                .role("status"),
        );
    }
    let mut root = col().w_full().min_h(0.0).grow(1.0).items_center();
    if s.in_activity() {
        root = root.child(
            row()
                .w_full()
                .items_center()
                .px(24.0)
                .pt(12.0)
                .gap(8.0)
                .child(
                    ghost_icon(
                        "activity-back-to-chat",
                        "Back to Chat",
                        crate::theme::ICON_BACK,
                        t,
                    )
                    .press_on_return()
                    .disabled(s.busy)
                    .on_press(|s: &mut State| s.open_primary_chat()),
                )
                .child(label("Activity", LABEL, t.ink)),
        );
    }
    // The primary session id is committed only alongside its loaded snapshot.
    // Keep the invitation out of reconnect, session-switch and error states.
    let first_conversation = has_primary_composer(s)
        && !s.starting
        && !s.busy
        && !has_inline_capture
        && s.snapshot.transcript.is_empty()
        && s.activities.is_empty()
        && s.stream.is_empty()
        && !s.snapshot.run_active
        && !s.sending
        && s.snapshot.pending_approvals.is_empty()
        && s.snapshot.pending_setup.is_empty()
        && s.snapshot.surfaces.is_empty()
        && s.snapshot.tasks.is_empty()
        && s.snapshot.background_items.is_empty()
        && s.snapshot.queued_messages.is_empty()
        && s.snapshot.recent_runs.is_empty()
        && !s.snapshot.queue_paused
        && s.review_execution.is_empty()
        && s.error.is_none()
        && s.stream_error.is_none()
        && s.send_error.is_none()
        && !matches!(
            s.snapshot.status.as_str(),
            "failed" | "cancelled" | "interrupted"
        );
    let tail_flag = format!("chat-tail-away:{}", s.session);
    let scroll_flag = tail_flag.clone();
    // The native viewport reports only threshold crossings, not every scroll
    // frame. Pin the jump control over the transcript instead of stealing
    // height from it or moving the composer when it appears.
    let mut scroll_area = col()
        .key("transcript-area")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .child(
            col()
                .key("transcript")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .items_center()
                .scroll(ScrollSpec::stick_bottom())
                .scroll_edge_fade(20.0)
                .scroll_margin(20.0)
                .on_scroll_tail_gap_if(48.0, move |s: &mut State, away| {
                    if away {
                        s.flags.insert(scroll_flag.clone())
                    } else {
                        s.flags.remove(&scroll_flag)
                    }
                })
                .child(timeline),
        );
    if first_conversation {
        scroll_area = scroll_area.child(
            col()
                .key("chat-empty")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .child(
                    label("What’s on your mind?", crate::theme::TITLE, t.ink)
                        .key("chat-empty-prompt")
                        .role("heading")
                        .level(1),
                ),
        );
    }
    if s.flags.contains(&tail_flag) {
        scroll_area = scroll_area.child(
            row()
                .key("chat-tail-control")
                .pin(Some(0.0), None, Some(0.0), Some(6.0))
                .center()
                .child(
                    crate::theme::catalog_ghost_icon(
                        "chat-jump-latest",
                        "Jump to latest message",
                        "arrow-down",
                        t,
                    )
                    .radius(16.0)
                    .fill(t.card)
                    .border(1.0, t.card_border)
                    .shadow(
                        t.elevation.card_y,
                        t.elevation.card_blur,
                        t.elevation.card_shadow,
                    )
                    .wheel_passes_below()
                    .press_on_return()
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        tx.scroll_to_bottom("transcript");
                        if !s.in_activity() && tx.by_keys() {
                            tx.focus("draft", true);
                        }
                    }),
                ),
        );
    }
    root = root.child(scroll_area);
    if !s.in_activity()
        && let Some(tasks) = task_bar(s, t)
    {
        root = root.child(
            content(READING_WIDTH)
                .key("task-bar-scroll")
                .pb(6.0)
                .max_h(if compact { 54.0 } else { 100.0 })
                .scroll(ScrollSpec::default())
                .child(tasks),
        );
    }
    if s.in_activity() {
        if let Some(id) = crate::questions::custom_answer_id(s) {
            root = root.child(
                content(READING_WIDTH).pb(13.0).child(custom_composer(
                    s,
                    t,
                    id,
                    row()
                        .key("activity-answer")
                        .w_full()
                        .items_end()
                        .min_h(41.0)
                        .px(7.0)
                        .py(4.0)
                        .gap(7.0)
                        .radius(12.0)
                        .fill(t.card)
                        .border(1.0, t.card_border),
                    row(),
                )),
            );
        }
        root
    } else {
        root.child(composer_with_size(s, t, compact))
    }
}

fn attachment(file: &Value, t: Theme) -> El {
    let id = string(file, "id").to_owned();
    let name = string(file, "name").to_owned();
    action(&format!("Open {name}"), t)
        .key(format!("attachment-{id}"))
        .max_w(420.0)
        .min_w(0.0)
        .min_h(32.0)
        .gap(t.space.sm)
        .px(t.space.md)
        .radius(t.radius.md)
        .fill(t.well)
        .help(format!("Open {name}"))
        .press_on_return()
        .child(icon(ICON_FILE, t.secondary).shrink_by(0.0))
        .child(label(&name, META, t.prose).min_w(0.0).truncate_middle())
        .on_press(move |s: &mut State| s.open_attachment(&id, &name))
}

fn restore(id: String, title: &str, t: Theme) -> El {
    inline(
        &format!(
            "Restore {}",
            if title.trim().is_empty() {
                "item"
            } else {
                title
            }
        ),
        t,
    )
    .key(format!("chat-restore-{id}"))
    .on_press(move |s: &mut State, tx: &mut Tx| {
        dispatch(
            s,
            tx,
            ComponentAction::RestoreItem {
                item_id: id.clone(),
            },
        );
    })
}

const TASK_FETCH_ERROR: &str = "Couldn’t load this task.";

pub(crate) fn open_task(s: &mut State, tid: i64, keyboard: bool) {
    if s.page != Page::Chat
        || s.session.is_empty()
        || tid <= 0
        || !s.snapshot.tasks.iter().any(|task| task["task_id"] == tid)
    {
        return;
    }
    if s.task_fetch.is_some_and(|(_, pending)| pending == tid) {
        return;
    }
    let (Some(api), Some(handle)) = (s.api.clone(), s.handle.clone()) else {
        return;
    };
    let session = s.session.clone();
    let return_focus = if s.doc("task-detail")["task"]["task_id"] == tid {
        "task-refresh"
    } else {
        "task-back"
    };
    s.task_fetch_revision = s.task_fetch_revision.wrapping_add(1);
    let request = (s.task_fetch_revision, tid);
    s.task_fetch = Some(request);
    if s.error.as_deref() == Some(TASK_FETCH_ERROR) {
        s.error = None;
    }
    tokio::spawn(async move {
        let result = api
            .get::<Value>(&format!("sessions/{session}/tasks/{tid}"))
            .await;
        handle.update(move |s, tx| {
            if session != s.session || s.page != Page::Chat || s.task_fetch != Some(request) {
                return;
            }
            s.task_fetch = None;
            match result {
                Ok(mut doc) if doc["task"]["task_id"] == tid => {
                    doc["parent"] = json!(session);
                    s.docs.insert("task-detail", doc);
                    if keyboard {
                        tx.focus(return_focus, true);
                    }
                }
                _ => s.error = Some(TASK_FETCH_ERROR.into()),
            }
        });
    });
}

fn task_detail(s: &State, t: Theme) -> Option<El> {
    let detail = s.doc("task-detail");
    let task = &detail["task"];
    let tid = task["task_id"].as_i64()?;
    if string(detail, "parent") != s.session {
        return None;
    }
    let brief = &detail["brief"];
    let (status, tone) = task_status(task, t);
    let mut body = content(READING_WIDTH)
        .key("task-detail")
        .py(24.0)
        .gap(14.0)
        .child(
            row()
                .w_full()
                .items_center()
                .child(
                    ghost_icon("task-back", "Back to chat", crate::theme::ICON_BACK, t)
                        .key("task-back")
                        .press_on_return()
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            s.dismiss_task_detail();
                            if tx.by_keys() {
                                tx.focus(format!("queued-task-{tid}"), true);
                            }
                        }),
                )
                .child(space())
                .child(
                    ghost_icon(
                        "task-refresh",
                        "Refresh task",
                        crate::theme::ICON_REFRESH,
                        t,
                    )
                    .key("task-refresh")
                    .press_on_return()
                    .disabled(s.task_fetch.is_some_and(|(_, id)| id == tid))
                    .on_press(move |s: &mut State, tx: &mut Tx| open_task(s, tid, tx.by_keys())),
                ),
        )
        .child(label(string(task, "title"), LABEL, t.ink).wrap_anywhere())
        .child(label(status, META, tone).key("task-detail-status"));
    for (name, value) in [
        ("Waiting", string(task, "stalled")),
        ("Goal", string(brief, "goal")),
        ("Expected result", string(brief, "expected_result")),
        ("Result", string(task, "result")),
        ("Report", string(task, "report")),
    ] {
        if !value.is_empty() {
            body = body
                .child(label(name, META, t.secondary))
                .child(markdown(s, name, value, t));
        }
    }
    for file in items(&task["artifacts"]) {
        body = body.child(
            label(string(file, "path"), META.mono(), t.prose)
                .wrap_anywhere()
                .selectable(true),
        );
    }
    let target = string(task, "session_id").to_owned();
    if !target.is_empty() && target != s.session {
        body = body.child(
            inline("Task activity", t)
                .key("task-conversation")
                .disabled(s.busy || s.sending)
                .on_press(move |s: &mut State| {
                    s.dismiss_task_detail();
                    s.open_activity(target.clone());
                }),
        );
    }
    for turn in items(&detail["conversation"]["transcript"]) {
        body = body
            .child(hairline(t))
            .child(label(
                if string(turn, "role") == "user" {
                    "You"
                } else {
                    "Bud"
                },
                META,
                t.secondary,
            ))
            .child(
                label(string(turn, "text"), BODY, t.prose)
                    .wrap_anywhere()
                    .selectable(true),
            );
    }
    Some(
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .scroll(ScrollSpec::default())
            .child(body),
    )
}

fn update_queue(s: &mut State, session: &str, id: &str, field: &str, remove: bool) {
    if session != s.session
        || !crate::schema::valid_id(id, 128)
        || !s
            .snapshot
            .queued_messages
            .iter()
            .any(|item| string(item, "message_id") == id)
    {
        return;
    }
    let text = s.field(field).trim().to_owned();
    if !remove && (text.is_empty() || s.field_is_composing(field)) {
        return;
    }
    let (method, body, confirmed) = if remove {
        (Method::DELETE, None, "cancelled")
    } else {
        (Method::PATCH, Some(json!({"text": text})), "edited")
    };
    let key = field.to_owned();
    let session = session.to_owned();
    let id = id.to_owned();
    s.mutate(
        method,
        format!("sessions/{session}/queue/{id}"),
        body,
        None,
        move |s, result, tx| {
            if result[confirmed] != true {
                s.error = Some("This message is no longer queued.".into());
            } else if remove || (s.field(&key).trim() == text && !s.field_is_composing(&key)) {
                // An acknowledgement may close the exact editor, but cannot
                // steal focus from new input or a view opened in the meantime.
                let still_in_row = s.session == session
                    && s.page == Page::Chat
                    && tx.focus_within(&format!("queue-message-{id}"));
                s.fields.remove(&key);
                if still_in_row {
                    let row_exists = s
                        .snapshot
                        .queued_messages
                        .iter()
                        .any(|item| string(item, "message_id") == id);
                    let ring = tx.focus_visible();
                    if remove || !row_exists {
                        tx.focus("draft", ring);
                    } else {
                        tx.focus(format!("queue-edit-{id}"), ring);
                    }
                }
            }
        },
    );
}

fn queued_message(s: &State, item: &Value, t: Theme) -> El {
    let id = string(item, "message_id").to_owned();
    let key = format!("queued:{}:{id}", s.session);
    let session = s.session.clone();
    let original = string(item, "text").to_owned();
    let mut bar = row()
        .key(format!("queue-message-{id}"))
        .w_full()
        .items_center()
        .gap(6.0);
    if s.fields.contains_key(&key) {
        let save_key = key.clone();
        let escape_key = key.clone();
        let edit_button = format!("queue-edit-{id}");
        let escape_button = edit_button.clone();
        let field = crate::theme::input(s, &key, "Edit queued message", t)
            .wrap_anywhere()
            .max_len(100_000);
        let composing = s.field_is_composing(&key);
        let enabled =
            !s.busy && !composing && !s.field(&key).trim().is_empty() && s.field(&key) != original;
        let save = crate::theme::catalog_ghost_icon(
            format!("queue-save-{id}"),
            "Save queued message",
            "check",
            Theme {
                secondary: if enabled { t.secondary } else { t.disabled_ink },
                ..t
            },
        )
        .press_on_return()
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .disabled(!enabled);
        let save = if enabled {
            save.on_press(move |s: &mut State| update_queue(s, &session, &id, &save_key, false))
        } else {
            save.help("")
                .hover_fill(rune::Color::TRANSPARENT)
                .press_fill(rune::Color::TRANSPARENT)
        };
        bar = bar
            .on_key_preview(move |s: &mut State, event, tx| {
                if event.key == Key::Escape && !s.busy && !s.field_is_composing(&escape_key) {
                    s.fields.remove(&escape_key);
                    tx.focus(&escape_button, true);
                    return true;
                }
                false
            })
            .child(auto_grow(field, 1, 3).w(0.0).grow(1.0).min_w(0.0))
            .child(committed_input_intent(save, !enabled))
            .child(
                crate::theme::catalog_ghost_icon(
                    format!("queue-cancel-{key}"),
                    "Cancel editing",
                    "x",
                    t,
                )
                .press_on_return()
                .disabled(s.busy)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.fields.remove(&key);
                    tx.focus(&edit_button, true);
                }),
            );
    } else {
        let edit_key = key.clone();
        bar = bar
            .child(
                label(&original, META, t.secondary)
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap_anywhere()
                    .max_lines(2)
                    .help(original.clone()),
            )
            .child(
                crate::theme::catalog_ghost_icon(
                    format!("queue-edit-{id}"),
                    "Edit queued message",
                    "pencil",
                    t,
                )
                .press_on_return()
                .disabled(s.busy)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.fields.insert(edit_key.clone(), TextEdit::new(&original));
                    tx.focus(&edit_key, false);
                }),
            )
            .child(
                crate::theme::catalog_ghost_icon(
                    format!("queue-remove-{id}"),
                    "Remove queued message",
                    "x",
                    t,
                )
                .press_on_return()
                .disabled(s.busy)
                .on_press(move |s: &mut State| update_queue(s, &session, &id, &key, true)),
            );
    }
    col().w_full().gap(4.0).child(bar).children(
        items(&item["attachments"])
            .iter()
            .map(|file| attachment(file, t)),
    )
}

fn all_confirmed(s: &State, receipts: &[&Value]) -> bool {
    receipts.len() > 1
        && receipts.iter().all(|receipt| {
            receipt["decision"] == "approved"
                && receipt["status"] == "confirmed"
                && crate::actions::receipt_grant(s, receipt).is_none()
        })
}

fn review_lane(s: &State, t: Theme) -> Option<El> {
    let pending = s
        .snapshot
        .pending_approvals
        .iter()
        .filter(|card| {
            ReviewLane::accepts(card)
                && !s
                    .snoozed
                    .contains(&format!("approval:{}", string(card, "approval_id")))
        })
        .collect::<Vec<_>>();
    let receipts = s
        .snapshot
        .transcript
        .iter()
        .flat_map(|turn| &turn.approval_receipts)
        .filter(|r| s.review_lane.contains(string(r, "approval_id")))
        .collect::<Vec<_>>();
    let execution = review_execution(s, t);
    if pending.is_empty() && execution.is_none() && receipts.is_empty() {
        return None;
    }
    let mut lane =
        crate::review_motion::surface(col().key("review-lane").w_full().max_w(520.0).gap(6.0), t);
    if !pending.is_empty() {
        let approval = if pending.len() > 1 {
            cards::review_queue(s, &pending, t)
        } else {
            let item = pending[0];
            col()
                .key(format!("review-{}", string(item, "approval_id")))
                .child(cards::approval(s, item, t))
        };
        // Approval hit targets vanish immediately when the server resolves the request.
        lane = lane.child(crate::review_motion::reveal_without_exit(
            col().key("review-stage-approval").w_full().child(approval),
            t,
        ));
    }
    if let Some(execution) = execution {
        lane = lane.child(crate::review_motion::reveal_without_exit(
            col()
                .key("review-stage-executing")
                .w_full()
                .child(execution),
            t,
        ));
    }
    if !receipts.is_empty() {
        let mut receipt = col().key("review-stage-receipt").gap(4.0).w_full();
        if all_confirmed(s, &receipts) {
            let anchor = s
                .review_lane
                .after
                .map_or("review".into(), |seq| format!("turn-{seq}"));
            receipt = receipt.child(receipt_group(s, &anchor, &receipts, t));
        } else {
            for item in receipts {
                receipt = receipt.child(receipt_card(s, item, t));
            }
        }
        lane = lane.child(crate::review_motion::reveal_without_exit(receipt, t));
    }
    Some(lane)
}

fn receipt_group(s: &State, turn: &str, receipts: &[&Value], t: Theme) -> El {
    let flag = format!("receipt-group:{}:{turn}", s.session);
    let open = s.flags.contains(&flag);
    let when = receipts
        .iter()
        .filter_map(|receipt| {
            chrono::DateTime::parse_from_rfc3339(string(receipt, "decided_at")).ok()
        })
        .max()
        .map(|when| {
            when.with_timezone(&chrono::Local)
                .format("%b %-d, %-I:%M %p")
                .to_string()
        });
    let title = format!("{} actions confirmed", receipts.len());
    let mut summary = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(label(&title, LABEL, t.ink));
    if let Some(when) = when {
        summary = summary.child(label(when, META, t.secondary));
    }
    let mut group = crate::theme::card(t)
        .key("receipt-group")
        .max_w(520.0)
        .padding(6.0)
        .gap(2.0)
        .child(
            action(&title, t)
                .key(format!("{turn}-receipt-toggle"))
                .w_full()
                .min_h(30.0)
                .px(4.0)
                .gap(7.0)
                .expanded(open)
                .child(crate::theme::catalog_icon("circle-check", 14.0, t.good))
                .child(summary)
                .child(crate::theme::catalog_icon(
                    if open {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    12.0,
                    t.secondary,
                ))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    dispatch(s, tx, ComponentAction::ToggleFlag { key: flag.clone() })
                }),
        );
    if open {
        for receipt in receipts {
            group = group.child(hairline(t)).child(
                receipt_card(s, receipt, t)
                    .border(0.0, t.rule)
                    .fill(rune::Color::TRANSPARENT),
            );
        }
    }
    group
}

fn execution_title(tool: &str) -> &'static str {
    match tool {
        "send_email" | "gmail_send_email" | "GMAIL_SEND_EMAIL" => "Send email",
        "reply_to_thread" | "GMAIL_REPLY_TO_THREAD" => "Send reply",
        "GOOGLECALENDAR_CREATE_EVENT" | "create_event" | "calendar_create_event" => {
            "Add calendar event"
        }
        "workspace_create" => "Create workspace file",
        "workspace_update" => "Update workspace file",
        "SLACK_SEND_MESSAGE" => "Send Slack message",
        _ => "Approved action",
    }
}

fn review_execution(s: &State, t: Theme) -> Option<El> {
    if s.review_execution.is_empty() {
        return None;
    }
    let mut rows = col().w_full().gap(1.0);
    let mut returned = 0;
    for (index, step) in s.review_execution.iter().enumerate() {
        let (message, tone, glyph) = match step.step {
            ReviewStep::Pending => ("Waiting to run", t.secondary, crate::theme::ICON_CLOCK),
            ReviewStep::Executing => ("Running", t.ink, crate::theme::ICON_CLOCK),
            ReviewStep::Returned => {
                returned += 1;
                ("Step finished", t.good, crate::theme::ICON_CHECK_CIRCLE)
            }
            ReviewStep::Failed => ("Did not finish", t.error, crate::theme::ICON_ALERT),
        };
        rows = rows.child(
            row()
                .key(format!("execution-step-{index}"))
                .w_full()
                .min_h(28.0)
                .items_center()
                .gap(6.0)
                .child(if matches!(step.step, ReviewStep::Executing) {
                    crate::review_motion::running(icon(glyph, tone).size(14.0, 14.0), t)
                } else {
                    icon(glyph, tone).size(14.0, 14.0)
                })
                .child(
                    label(execution_title(&step.tool), LABEL, t.ink)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere(),
                )
                .child(label(message, META, tone).shrink_by(0.0)),
        );
    }
    let count = s.review_execution.len();
    let running = s.snapshot.run_active
        && s.review_execution
            .iter()
            .any(|step| matches!(step.step, ReviewStep::Pending | ReviewStep::Executing));
    let mut result = crate::theme::card(t)
        .key("review-execution")
        .max_w(520.0)
        .padding(10.0)
        .gap(4.0)
        .child(label(
            if count == 1 {
                "Approved action"
            } else {
                "Approved actions"
            },
            crate::theme::CARD_HEAD,
            t.ink,
        ))
        .child(rows);
    if count > 1 || running {
        result = result.child(hairline(t)).child(
            row()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(label(
                    format!("{returned} of {count} steps finished"),
                    META,
                    t.secondary,
                ))
                .child(space())
                .child(if running {
                    crate::theme::catalog_ghost_icon(
                        "review-stop",
                        "Stop remaining work",
                        "square",
                        t,
                    )
                    .help("Stop remaining work. Completed actions are not undone.")
                    .press_on_return()
                    .disabled(s.busy)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        dispatch(s, tx, ComponentAction::StopSession)
                    })
                } else {
                    rune::el()
                }),
        );
    }
    Some(result)
}

fn failed_run(s: &State, t: Theme) -> Option<El> {
    let run = s.snapshot.recent_runs.last()?;
    if s.snapshot.run_active || run.status != "failed" {
        return None;
    }
    // Provider responses can contain secrets or request data. Do not render reason,
    // model IDs, or server/provider-supplied recovery prose.
    let (title, advice, needs_account) = match run.kind.as_deref() {
        Some("model_unavailable") => (
            "The selected model isn’t available",
            "Check model access, then resend your message.",
            true,
        ),
        Some("auth" | "permission") => (
            "The provider denied access",
            "Check your connection or key, then resend your message.",
            true,
        ),
        Some("quota" | "budget") => (
            "The model budget was reached",
            "Check your provider balance or choose another model before resending.",
            true,
        ),
        Some("network" | "timeout" | "service" | "rate_limit") => (
            "The model couldn’t reply",
            "Try resending in a moment.",
            false,
        ),
        Some("context_full") => (
            "The request was too large for the model",
            "Shorten your request before sending it again.",
            false,
        ),
        Some("content_filter") => (
            "The model declined the request",
            "Rephrase your message before sending it again.",
            false,
        ),
        _ => (
            "Bud couldn’t finish",
            "Check the conversation before trying again.",
            false,
        ),
    };
    let needs_account = needs_account && !s.needs_onboarding;
    let action = needs_account.then(|| {
        inline("Model access", t)
            .key("run-failure-recovery")
            .press_on_return()
            .on_press(|s: &mut State, tx: &mut Tx| {
                crate::navigate_ui(s, tx, Page::Settings);
                s.select_tab(crate::state::Tab::General);
                tx.focus("manage-accounts", true);
            })
    });
    let card = col()
        .key("run-failure")
        .label(title)
        .w_full()
        .gap(4.0)
        .padding(8.0)
        .radius(8.0)
        .fill(t.rose_bg)
        .child(label(title, LABEL, t.error).wrap_anywhere())
        .child(label(advice, META, t.secondary).wrap_anywhere());
    Some(card.children(action.map(|action| row().child(action))))
}

pub fn composer(s: &State, t: Theme) -> El {
    // The artifact viewer always stacks its chrome over this same composer.
    composer_with_size(s, t, true)
}

fn composer_with_size(s: &State, t: Theme, compact: bool) -> El {
    let active = s.snapshot.run_active;
    let paused = s.snapshot.queue_paused;
    let enabled = s.can_send();
    let custom = crate::questions::custom_answer_id(s);
    let hint = if active {
        "Send a follow-up"
    } else {
        "Ask Bud…"
    };
    let field = text_input(&s.draft, COMPOSER_BODY)
        .key("draft")
        .label(hint)
        .w_full()
        .min_h(20.0)
        .wrap_anywhere()
        .color(t.prose)
        .placeholder(hint, t.secondary)
        .caret(t.ink, t.accent.alpha(0.22))
        .max_len(100_000)
        .on_edit(|s: &mut State| &mut s.draft)
        .on_submit(|s: &mut State, _| s.send_message());
    let button = composer_send(
        "send",
        "Send",
        enabled,
        s.sending,
        s.send_motion_until.map(|_| s.send_motion_token),
        t,
    );
    let send = committed_input_intent(
        if enabled {
            button.on_press(State::send_message)
        } else {
            button
        },
        s.draft.is_composing(),
    );
    let mut dock = crate::review_motion::surface(
        content(READING_WIDTH)
            .key("composer-dock")
            .pb(13.0)
            .gap(6.0),
        t,
    );
    let mut context = Vec::new();
    let queue = &s.snapshot.queued_messages;
    if !queue.is_empty() {
        context.push(
            col()
                .key("queued-messages")
                .w_full()
                .gap(4.0)
                .child(
                    label(
                        if paused { "Queue paused" } else { "Queued" },
                        META,
                        t.secondary,
                    )
                    .key("queued-heading")
                    .role("status"),
                )
                .children(queue.iter().map(|item| queued_message(s, item, t))),
        );
    }
    if !s.attachments.is_empty() {
        context.push(
            col()
                .key("staged-files")
                .w_full()
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .gap(6.0)
                        .children(s.attachments.iter().map(|file| {
                            let id = file.id.clone();
                            row()
                                .key(format!("staged-{id}"))
                                .items_center()
                                .max_w(220.0)
                                .gap(6.0)
                                .pl(8.0)
                                .radius(t.radius.sm)
                                .fill(t.well)
                                .child(crate::theme::catalog_icon(
                                    "file-text",
                                    t.icon.md,
                                    t.secondary,
                                ))
                                .child(
                                    label(&file.name, META, t.prose)
                                        .max_w(150.0)
                                        .min_w(0.0)
                                        .shrink_by(1.0)
                                        .truncate_middle()
                                        .help(file.name.clone()),
                                )
                                .child(
                                    crate::theme::catalog_ghost_icon(
                                        format!("remove-{id}"),
                                        format!("Remove {}", file.name),
                                        "x",
                                        t,
                                    )
                                    .press_on_return()
                                    .keyboard_focus_only()
                                    .preserve_focus_on_press(true)
                                    .disabled(s.sending)
                                    .on_press(
                                        move |s: &mut State, tx: &mut Tx| {
                                            s.remove_attachment(&id);
                                            tx.focus("draft", false);
                                        },
                                    ),
                                )
                        })),
                ),
        );
    }
    if has_primary_composer(s) {
        context.extend(crate::chat_shell_feedback(s, t));
    }
    if let Some(error) = &s.attachment_error {
        context.push(
            row()
                .key("chat-attachment-error")
                .w_full()
                .items_center()
                .gap(4.0)
                .child(
                    label(error, META, t.error)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere()
                        .max_lines(3)
                        .help(error.clone()),
                )
                .child(
                    crate::theme::catalog_ghost_icon(
                        "dismiss-attachment-error",
                        "Dismiss attachment error",
                        "x",
                        t,
                    )
                    .press_on_return()
                    .keyboard_focus_only()
                    .preserve_focus_on_press(true)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        s.attachment_error = None;
                        tx.focus("draft", false);
                    }),
                ),
        );
    }
    if let Some(error) = &s.send_error {
        context.push(
            row()
                .key("chat-send-error")
                .w_full()
                .items_center()
                .gap(4.0)
                .child(
                    label(error, META, t.error)
                        .key("chat-send-error-text")
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere()
                        .max_lines(3)
                        .help(error.clone()),
                )
                .child(
                    crate::theme::catalog_ghost_icon(
                        "dismiss-send-error",
                        "Dismiss send error",
                        "x",
                        t,
                    )
                    .press_on_return()
                    .keyboard_focus_only()
                    .preserve_focus_on_press(true)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        s.send_error = None;
                        tx.focus("draft", false);
                    }),
                ),
        );
    }
    if !context.is_empty() {
        // One bounded scroll for all auxiliary content. Independent caps on each
        // section can still sum above the window and push the conversation out.
        dock = dock.child(
            col()
                .key("composer-context")
                .role("region")
                .label("Queued messages, attachments and composer feedback")
                .w_full()
                .max_h(if compact { 156.0 } else { 248.0 })
                .scroll(ScrollSpec::stick_bottom())
                .scroll_fade(rune::ScrollFade::feather(10.0))
                .scroll_margin(10.0)
                .child(col().w_full().gap(6.0).children(context)),
        );
    }
    let mut controls = row().items_center().gap(4.0).shrink_by(0.0);
    if paused || !queue.is_empty() {
        controls = controls.child(
            crate::theme::catalog_ghost_icon(
                "queue-playback",
                if paused {
                    "Resume queued messages"
                } else {
                    "Pause queued messages"
                },
                if paused { "play" } else { "pause" },
                t,
            )
            .keyboard_focus_only()
            .preserve_focus_on_press(true)
            .press_on_return()
            .disabled(s.busy)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                dispatch(
                    s,
                    tx,
                    if paused {
                        ComponentAction::ResumeQueue
                    } else {
                        ComponentAction::PauseQueue
                    },
                )
            }),
        );
    }
    let has_review_stop = s
        .review_execution
        .iter()
        .any(|step| matches!(step.step, ReviewStep::Pending | ReviewStep::Executing));
    if active && !has_review_stop {
        controls = controls.child(
            crate::theme::catalog_ghost_icon("Stop", "Stop current response", "square", t)
                .keyboard_focus_only()
                .preserve_focus_on_press(true)
                .press_on_return()
                .size(32.0, 32.0)
                .radius(16.0)
                .disabled(s.busy)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    dispatch(s, tx, ComponentAction::StopSession)
                }),
        );
    }
    let shell = row()
        .radius(18.5)
        .fill(t.card)
        .border(0.5, t.card_border)
        .shadow(1.0, 8.0, t.ink.alpha(if t.dark { 0.0 } else { 0.055 }))
        .key("composer")
        .role("form")
        .label("Message composer")
        .w_full()
        .items_end()
        .min_h(37.0)
        .px(5.0)
        .py(2.0)
        .gap(6.0)
        .focus_within_ring(1.0, 0.0, t.interaction.focus_ring);
    if let Some(id) = custom {
        return dock.child(custom_composer(s, t, id, shell, controls));
    }
    dock.child(
        shell
            .on_drop_files(State::drop_attachments)
            .child(
                crate::theme::attachment_icon(s, t)
                    .size(32.0, 32.0)
                    .radius(16.0)
                    .disabled(s.sending || s.attachments.len() >= 5 || s.session.is_empty())
                    .help(if s.attachments.len() >= 5 {
                        "Up to five attachments per message"
                    } else {
                        "Add attachment"
                    })
                    .keyboard_focus_only()
                    .preserve_focus_on_press(true)
                    .press_on_return()
                    .on_press(State::pick_attachments),
            )
            .child(
                auto_grow(
                    crate::review_motion::surface(field, t),
                    1,
                    if compact { 5 } else { 7 },
                )
                .max_h(if compact { 100.0 } else { 140.0 })
                .scroll_fade(rune::ScrollFade::feather(8.0))
                .scroll_margin(8.0)
                .mb(6.0)
                .key("draft-viewport")
                .w(0.0)
                .grow(1.0)
                .min_w(0.0),
            )
            .child(controls.child(send)),
    )
}

fn custom_composer(s: &State, t: Theme, id: &str, shell: El, controls: El) -> El {
    let key = format!("custom-answer-{id}");
    let empty = TextEdit::default();
    let edit = s.fields.get(&key).unwrap_or(&empty);
    let enabled = !s.busy && !s.sending && !edit.is_composing() && !edit.text.trim().is_empty();
    let submit = {
        let key = key.clone();
        let id = id.to_owned();
        move |s: &mut State, tx: &mut Tx| {
            if !s.sending
                && !s.field_is_composing(&key)
                && crate::questions::custom_answer_id(s) == Some(id.as_str())
            {
                let answer = s.field(&key).to_owned();
                crate::questions::submit_custom_answer(s, tx, &id, &answer);
            }
        }
    };
    let cancel = |s: &mut State, tx: &mut Tx| {
        if !s.busy {
            crate::questions::cancel_custom_answer(s);
            tx.focus("draft", false);
        }
    };
    let escape_field = key.clone();
    let field = text_input(edit, COMPOSER_BODY)
        .key(key.clone())
        .label("Your answer")
        .placeholder("Your answer…", t.secondary)
        .color(t.prose)
        .caret(t.ink, t.accent.alpha(0.22))
        .wrap_anywhere()
        .max_len(2_000)
        .min_h(20.0)
        .w_full()
        .disabled(s.busy)
        .on_edit(move |s: &mut State| s.fields.entry(key.clone()).or_default())
        .on_submit(submit.clone());
    shell
        .fill(t.card)
        .radius(18.5)
        .min_h(37.0)
        .px(5.0)
        .py(2.0)
        .gap(6.0)
        .on_key_preview(move |s: &mut State, event, tx| {
            if event.key == Key::Escape && !s.busy && !s.field_is_composing(&escape_field) {
                cancel(s, tx);
                return true;
            }
            false
        })
        .child(
            ghost_icon(
                "cancel-custom-answer",
                "Cancel custom answer",
                ICON_CLOSE,
                t,
            )
            .size(32.0, 32.0)
            .keyboard_focus_only()
            .preserve_focus_on_press(true)
            .press_on_return()
            .disabled(s.busy)
            .on_press(cancel),
        )
        .child(
            auto_grow(field, 1, 5)
                .scroll_fade(rune::ScrollFade::feather(8.0))
                .scroll_margin(8.0)
                .mb(6.0)
                .w(0.0)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(controls.child(committed_input_intent(
            {
                let button =
                    composer_send("send-custom-answer", "Send answer", enabled, false, None, t);
                if enabled {
                    button.on_press(submit)
                } else {
                    button
                }
            },
            edit.is_composing(),
        )))
}

// The same inline model is used by prose paragraphs and table cells. A styled
// link must also be a real pointer/keyboard target, not a dead underline.
#[derive(Default)]
struct MarkdownInline {
    text: String,
    spans: Vec<Span>,
    strikes: Vec<(usize, usize, Option<rune::Color>)>,
    links: Vec<Link>,
}

impl MarkdownInline {
    fn render(self, style: rune::tok::TextStyle, color: rune::Color) -> El {
        let mut node = label(self.text, style, color)
            .min_w(0.0)
            .wrap_anywhere()
            .spans(self.spans)
            .strikes(self.strikes)
            .selectable(true);
        if !self.links.is_empty() {
            let mut targets = Vec::with_capacity(self.links.len());
            for link in self.links {
                if let Some(href) = &link.href {
                    targets.push((link.id.clone(), href.clone()));
                }
                node = node.link(link);
            }
            node = node.on_link(move |s: &mut State, id, tx: &mut Tx| {
                let Some((_, destination)) = targets.iter().find(|(key, _)| key == id) else {
                    return;
                };
                // Never interpret a generated URL as a tool invocation or load
                // it automatically. Rune only receives it after user activation.
                if tx
                    .open_url_redacted_then(destination, |s: &mut State, result, _| {
                        if result.is_err() {
                            s.error = Some("Couldn’t open this link.".into());
                        }
                    })
                    .is_err()
                {
                    s.error = Some("Couldn’t open this link.".into());
                }
            });
        }
        node
    }
}

fn markdown_web_url(value: &str) -> Option<String> {
    if value.len() > 8192
        || value.contains('\\')
        || value.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let url = reqwest::Url::parse(value).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.into())
}

struct MarkdownList {
    next: Option<u64>,
    marker: Option<String>,
    marker_width: f32,
}

fn flush_markdown(
    blocks: &mut Vec<El>,
    block: &mut MarkdownInline,
    heading: Option<HeadingLevel>,
    lists: &mut [MarkdownList],
    quote_depth: usize,
    t: Theme,
) {
    if block.text.is_empty() {
        return;
    }
    let heading_style = match heading {
        Some(HeadingLevel::H1 | HeadingLevel::H2) => crate::theme::TITLE,
        Some(_) => crate::theme::CARD_HEAD,
        None => BODY,
    };
    let ink = if heading.is_some() {
        t.row_ink
    } else {
        t.prose
    };
    let mut text = std::mem::take(block).render(heading_style, ink).w_full();
    if let Some(level) = heading {
        text = text.role("heading").level(level as u32);
    }
    let indent = lists.len().saturating_sub(1).min(6) as f32 * 16.0;
    if let Some(list) = lists.last_mut() {
        let marker = list.marker.take().unwrap_or_default();
        // Wrapped lines and additional paragraphs stay aligned with their
        // own content, never with the bullet or outer list.
        // Checklist markers are facts supplied by the message, not controls.
        let state = match marker.as_str() {
            "☑" => Some("Completed task"),
            "☐" => Some("Incomplete task"),
            _ => None,
        };
        let mut marker = label(marker, BODY, t.secondary)
            .w(list.marker_width)
            .shrink_by(0.0)
            .align(rune::Align::End)
            .selectable(true);
        if let Some(state) = state {
            marker = marker.label(state);
        }
        text = row()
            .w_full()
            .items_start()
            .pl(indent)
            .gap(4.0)
            .child(marker)
            .child(text.w(0.0).grow(1.0));
    }
    if quote_depth > 0 {
        text = row()
            .w_full()
            .pl(quote_depth.saturating_sub(1).min(3) as f32 * 12.0)
            .gap(10.0)
            .child(rune::el().w(2.0).shrink_by(0.0).self_stretch().fill(t.rule))
            .child(text.w(0.0).grow(1.0));
    }
    blocks.push(text.key(format!("markdown-block-{}", blocks.len())).mt(
        if heading.is_some() && !blocks.is_empty() {
            8.0
        } else {
            0.0
        },
    ));
}

pub(crate) fn markdown(s: &State, key: &str, source: &str, t: Theme) -> El {
    let mut block = MarkdownInline::default();
    let mut blocks = Vec::new();
    let mut code = None;
    let mut heading = None;
    let mut quote_depth: usize = 0;
    let mut styles = Vec::new();
    let mut link_starts = Vec::new();
    let mut link_index = 0;
    let mut lists: Vec<MarkdownList> = Vec::new();
    let mut table: Option<MarkdownTable> = None;
    for event in Parser::new_ext(
        source,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS,
    ) {
        match event {
            Event::Start(Tag::Table(alignments)) => {
                flush_markdown(&mut blocks, &mut block, heading, &mut lists, quote_depth, t);
                table = Some(MarkdownTable {
                    alignments,
                    rows: Vec::new(),
                    row: Vec::new(),
                });
            }
            Event::End(TagEnd::TableCell) => {
                if let Some(table) = &mut table {
                    table.row.push(std::mem::take(&mut block));
                }
            }
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                if let Some(table) = &mut table {
                    table.rows.push(std::mem::take(&mut table.row));
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some(table) = table.take() {
                    let id = format!("table-{key}-{}", blocks.len());
                    blocks.push(table.render(id, t));
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                flush_markdown(&mut blocks, &mut block, heading, &mut lists, quote_depth, t);
                code = Some(match kind {
                    CodeBlockKind::Fenced(language) => language.into_string(),
                    CodeBlockKind::Indented => String::new(),
                });
            }
            Event::End(TagEnd::CodeBlock) => {
                let language = code.take().unwrap_or_default();
                let id = format!("code-{key}-{}", blocks.len());
                blocks.push(code_block(
                    s,
                    id,
                    &language,
                    std::mem::take(&mut block).text,
                    t,
                ));
            }
            Event::Start(Tag::Heading { level, .. }) => heading = Some(level),
            Event::End(TagEnd::Heading(_)) => {
                flush_markdown(&mut blocks, &mut block, heading, &mut lists, quote_depth, t);
                heading = None;
            }
            Event::Start(Tag::BlockQuote(_)) => {
                flush_markdown(&mut blocks, &mut block, heading, &mut lists, quote_depth, t);
                quote_depth += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                flush_markdown(&mut blocks, &mut block, heading, &mut lists, quote_depth, t);
                quote_depth = quote_depth.saturating_sub(1);
            }
            Event::Start(Tag::List(first)) => {
                // Tight Markdown lists do not emit End(Paragraph) before a
                // nested list, so flush the parent item before changing depth.
                flush_markdown(&mut blocks, &mut block, heading, &mut lists, quote_depth, t);
                lists.push(MarkdownList {
                    next: first,
                    marker: None,
                    marker_width: 16.0,
                });
            }
            Event::Start(Tag::Item) => {
                if let Some(list) = lists.last_mut() {
                    let marker = if let Some(number) = &mut list.next {
                        let label = format!("{number}.");
                        *number = number.saturating_add(1);
                        label
                    } else {
                        "•".into()
                    };
                    list.marker_width = list.marker_width.max(marker.chars().count() as f32 * 7.5);
                    list.marker = Some(marker);
                }
            }
            Event::End(TagEnd::List(_)) => {
                flush_markdown(&mut blocks, &mut block, heading, &mut lists, quote_depth, t);
                lists.pop();
            }
            Event::End(TagEnd::Paragraph | TagEnd::Item) => {
                flush_markdown(&mut blocks, &mut block, heading, &mut lists, quote_depth, t);
            }
            Event::TaskListMarker(checked) => {
                if let Some(list) = lists.last_mut() {
                    list.marker = Some(if checked { "☑" } else { "☐" }.into());
                }
            }
            Event::Start(Tag::Strong | Tag::Emphasis | Tag::Strikethrough) => {
                styles.push(block.text.len())
            }
            Event::End(kind @ (TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough)) => {
                if let Some(start) = styles.pop() {
                    let end = block.text.len();
                    match kind {
                        TagEnd::Strong => block.spans.push(
                            Span::new(start, end)
                                .weight(MARKDOWN_WEIGHT)
                                .color(t.emphasis),
                        ),
                        TagEnd::Emphasis => block.spans.push(Span::new(start, end).italic()),
                        _ => block.strikes.push((start, end, None)),
                    }
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                link_starts.push((block.text.len(), markdown_web_url(&dest_url)));
            }
            Event::End(TagEnd::Link) => {
                if let Some((start, Some(destination))) = link_starts.pop()
                    && start < block.text.len()
                {
                    block.spans.push(Span {
                        underline: Some(t.accent),
                        ..Span::new(start, block.text.len()).color(t.accent)
                    });
                    block.links.push(
                        Link::new(
                            start..block.text.len(),
                            format!("markdown-{key}-link-{link_index}"),
                        )
                        .href(destination.clone())
                        .help(destination)
                        .hover(LinkPaint::new().underline(t.accent)),
                    );
                    link_index += 1;
                }
            }
            Event::Code(value) => {
                let start = block.text.len();
                block.text.push_str(&value);
                block.spans.push(Span {
                    bg: Some(t.fill),
                    bg_pad: 2.0,
                    ..Span::new(start, block.text.len()).mono()
                });
            }
            Event::Text(value) | Event::Html(value) | Event::InlineHtml(value) => {
                block.text.push_str(&value)
            }
            Event::SoftBreak => block.text.push(' '),
            Event::HardBreak => block.text.push('\n'),
            Event::Rule => {
                flush_markdown(&mut blocks, &mut block, heading, &mut lists, quote_depth, t);
                blocks.push(crate::theme::hairline(t));
            }
            _ => {}
        }
    }
    flush_markdown(&mut blocks, &mut block, heading, &mut lists, quote_depth, t);
    col().w_full().gap(t.space.sm).children(blocks)
}

struct MarkdownTable {
    alignments: Vec<pulldown_cmark::Alignment>,
    rows: Vec<Vec<MarkdownInline>>,
    row: Vec<MarkdownInline>,
}

impl MarkdownTable {
    fn render(self, id: String, t: Theme) -> El {
        let column_count = self.alignments.len();
        let row_count = self.rows.len();
        let min_width = column_count as f32 * 120.0;
        let rows = self.rows.into_iter().enumerate().map(|(index, cells)| {
            let header = index == 0;
            let mut line = row()
                .key(format!("table-row-{index}"))
                .role("row")
                .row_index(index + 1)
                .w_full()
                .items_start();
            let cell_count = cells.len();
            for (column, text) in cells.into_iter().enumerate() {
                let align = match self.alignments.get(column) {
                    Some(pulldown_cmark::Alignment::Center) => rune::Align::Center,
                    Some(pulldown_cmark::Alignment::Right) => rune::Align::End,
                    _ => rune::Align::Start,
                };
                line = line.child(
                    text.render(if header { LABEL } else { BODY }, t.prose)
                        .key(format!("table-cell-{column}"))
                        .role(if header { "columnheader" } else { "cell" })
                        .row_index(index + 1)
                        .column_index(column + 1)
                        .align(align)
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .pl(if column == 0 { 0.0 } else { 8.0 })
                        .pr(if column + 1 == cell_count { 0.0 } else { 8.0 })
                        .py(7.0),
                );
            }
            if index > 0 {
                col().w_full().child(hairline(t)).child(line)
            } else {
                line
            }
        });
        let table = col()
            .role("table")
            .row_count(row_count)
            .column_count(column_count)
            .w_full()
            .children(rows);
        let viewport = col().key(id).w_full().min_w(0.0);
        if column_count <= 4 {
            viewport.child(table)
        } else {
            viewport
                .scroll_x()
                .scroll_edge_fade(16.0)
                .child(table.min_w(min_width))
        }
    }
}

#[cfg(test)]
#[test]
fn transcript_jump_resumes_following_without_reflow_or_stealing_the_reader() {
    for reduce in [false, true] {
        for (w, h) in [(720.0, 510.0), (1120.0, 780.0)] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview_empty(&mut s);
                    s.snapshot.transcript = serde_json::from_value(json!([
                        {"role":"user","text":"Summarize the project."},
                        {"role":"assistant","text":"A project status paragraph, with a useful detail to read and understand.\n\n".repeat(30)}
                    ])).unwrap();
                    s
                })
                .headless_runtime((w, h), rune::Env::default());
            rt.set_system_reduced_motion(reduce);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            let dock = rt.presented("composer-dock").unwrap().0;
            let transcript = rt.presented("transcript").unwrap().0;
            assert!(rt.find("chat-jump-latest").is_none());
            assert_eq!(rt.scroll_at_bottom("transcript"), Some(true));
            rt.update(|_, tx| tx.scroll_to_instant("transcript", 0.0, 0.0));
            rt.frame(1.0 / 60.0);
            rt.frame(1.0 / 60.0);
            let ([x, y, width, height], _) = rt.presented("chat-jump-latest").unwrap();
            assert!((x + width / 2.0 - transcript[0] - transcript[2] / 2.0).abs() < 1.0);
            assert!(y + height <= dock[1] + 0.5);
            assert_eq!(rt.presented("composer-dock").unwrap().0, dock);
            assert_eq!(rt.presented("transcript").unwrap().0, transcript);

            let reading = rt.scroll_offset_f64("transcript").unwrap().1;
            rt.update(|s, _| {
                s.stream
                    .push(("current".into(), "Another update. ".repeat(40)));
            });
            rt.frame(1.0 / 60.0);
            assert!((rt.scroll_offset_f64("transcript").unwrap().1 - reading).abs() < 1.0);
            rt.click("chat-jump-latest");
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            rt.frame(1.0 / 60.0);
            assert!(rt.find("chat-jump-latest").is_none());
            assert_eq!(rt.scroll_at_bottom("transcript"), Some(true));
            rt.update(|s, _| {
                s.stream[0].1.push_str(&"More live text. ".repeat(300));
            });
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.scroll_at_bottom("transcript"), Some(true));
            assert!(rt.find("chat-jump-latest").is_none());
            assert_eq!(rt.presented("composer-dock").unwrap().0, dock);
        }
    }
}

#[cfg(test)]
#[test]
fn older_conversation_remains_readable_with_multiline_draft_in_all_palettes() {
    for preset in ["studio", "paper", "stone"] {
        for mode in ["light", "dark"] {
            for (w, h) in [(720.0, 510.0), (1120.0, 780.0)] {
                let mut rt = crate::app()
                    .init(move || {
                        let mut s = State::default();
                        preview_empty(&mut s);
                        s.docs.insert("settings", json!({"appearance":{"theme":preset,"mode":mode}}));
                        let mut turns = Vec::new();
                        for i in 0..48 {
                            turns.push(json!({"role":"user","seq":i * 2 + 1,"text":format!("Review item {i}: {}", "Quarterly-".repeat(15))}));
                            turns.push(json!({"role":"assistant","seq":i * 2 + 2,"text":format!("## Review {i}\n\n- First item\n  - Nested note\n\n> Reference quotation\n\nA source detail for the handoff. {}", "More text. ".repeat(8))}));
                        }
                        s.snapshot.transcript = serde_json::from_value(json!(turns)).unwrap();
                        s.draft = TextEdit::new("Current notes for the report.\n".repeat(8));
                        s.snapshot.tasks = vec![json!({"task_id":1,"title":"Prepare the handoff","status":"running"})];
                        s
                    })
                    .headless_runtime((w,h), rune::Env::default());
                rt.set_system_reduced_motion(mode == "dark");
                rt.frame(0.0);
                rt.frame(1.0 / 60.0);
                let dock = rt.presented("composer-dock").unwrap().0;
                let [_, _, _, th] = rt.presented("transcript").unwrap().0;
                let [_, sy, _, sh] = rt.presented("send").unwrap().0;
                assert!(
                    th >= 108.0 && sy + sh <= h - 8.0,
                    "{preset}/{mode} at {w} x {h}"
                );
                assert_eq!(rt.scroll_max_f64("transcript").unwrap().0, 0.0);
                assert_eq!(rt.scroll_at_bottom("transcript"), Some(true));
                let [x, y, tw, th] = rt.presented("transcript").unwrap().0;
                let max = rt.scroll_max_f64("transcript").unwrap().1;
                rt.wheel(x + tw / 2.0, y + th / 2.0, 400.0);
                rt.frame(1.0 / 60.0);
                rt.frame(1.0 / 60.0);
                let before_scroll = rt.scroll_offset_f64("transcript").unwrap().1;
                assert!(before_scroll < max - 48.0, "actual wheel did not detach");
                let [x, y, wi, he] = rt.presented("chat-jump-latest").unwrap().0;
                rt.wheel(x + wi / 2.0, y + he / 2.0, 48.0);
                rt.frame(1.0 / 60.0);
                rt.frame(1.0 / 60.0);
                let offset = rt.scroll_offset_f64("transcript").unwrap().1;
                assert!(
                    offset < before_scroll,
                    "overlay intercepts the reading scroll: {preset}/{mode}; prior {before_scroll}, now {offset}"
                );
                rt.update(|s, _| {
                    s.stream
                        .push(("current".into(), "Another update. ".repeat(120)))
                });
                rt.frame(1.0 / 60.0);
                assert!(
                    (rt.scroll_offset_f64("transcript").unwrap().1 - offset).abs() < 1.0,
                    "{preset}/{mode}: old {offset}, new {:?}",
                    rt.scroll_offset_f64("transcript")
                );
                rt.update(|_, tx| tx.focus("chat-jump-latest", true));
                rt.frame(0.0);
                rt.key(rune::KeyEvent {
                    key: Key::Enter,
                    mods: Default::default(),
                });
                rt.settle_all();
                rt.frame(1.0 / 60.0);
                rt.frame(1.0 / 60.0);
                assert_eq!(rt.scroll_at_bottom("transcript"), Some(true));
                assert!(rt.find("chat-jump-latest").is_none());
                assert_eq!(rt.presented("composer-dock").unwrap().0, dock);
                assert!(
                    rt.elements()
                        .iter()
                        .any(|node| node.key.as_deref() == Some("draft") && node.focused),
                    "keyboard jump should bring focus to composer"
                );
                if let Some(base) = std::env::var_os("BUD_TRANSCRIPT_QA_DIR") {
                    let base = std::path::PathBuf::from(base);
                    let size = (w as u32, h as u32);
                    let capture = |rt: &mut rune::Runtime<State>, state: &str| {
                        let path = base.join(format!("{preset}-{mode}-{}-{state}.png", w as u32));
                        let rgba = crate::cpu_frame(rt, size).unwrap();
                        rune::render::write_png(&path, size.0, size.1, &rgba).unwrap();
                    };
                    capture(&mut rt, "latest");
                    let [x, y, w, h] = rt.presented("transcript").unwrap().0;
                    rt.wheel(x + w / 2.0, y + h / 2.0, 400.0);
                    rt.frame(1.0 / 60.0);
                    rt.frame(1.0 / 60.0);
                    assert!(rt.find("chat-jump-latest").is_some());
                    capture(&mut rt, "detached");
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn code_copy_keyboard_and_selection_stay_local_and_confirmed() {
    for reduced in [false, true] {
        let mut rt = crate::app().init(|| {
            let mut s = State::default();
            preview_empty(&mut s);
            s.snapshot.transcript = serde_json::from_value(json!([
                {"role":"assistant","seq":8,"text":"First snippet:\n\n```python\nanswer = 42\nprint(answer)\n```\n\nSecond snippet:\n\n```python\nvalue = 13\nprint(value)\n```"}
            ])).unwrap();
            s
        }).headless_runtime((1120.0,780.0),rune::Env::default());
        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.0);
        let copies = rt
            .elements()
            .into_iter()
            .filter(|node| node.key.as_deref() == Some("copy"))
            .collect::<Vec<_>>();
        assert_eq!(copies.len(), 2);
        rt.update(|_, tx| tx.focus("code-turn-8-1", true));
        rt.frame(0.0);
        rt.key(rune::KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            clipboard.content().unwrap().text(),
            "answer = 42\nprint(answer)\n"
        );
        assert_eq!(rt.state.copied_blocks.len(), 1);
        assert_eq!(rt.find("copy-feedback-motion").is_some(), !reduced);
        let text = rt
            .elements()
            .into_iter()
            .find(|node| node.text.as_deref() == Some("value = 13\nprint(value)"))
            .unwrap();
        let [x, y, _, _] = text.rect;
        rt.pointer_down(x + 13.0, y + 12.0);
        rt.pointer_move(x + 80.0, y + 29.0);
        rt.pointer_up(x + 80.0, y + 29.0);
        assert!(
            rt.selected_text().is_some_and(|s| s.contains("value")),
            "code text should be selectable"
        );
        clipboard.fail_writes(Some("denied"));
        rt.update(|_, tx| tx.focus("code-turn-8-3", true));
        rt.frame(0.0);
        rt.key(rune::KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            clipboard.content().unwrap().text(),
            "answer = 42\nprint(answer)\n"
        );
        assert_eq!(
            rt.state.copied_blocks.len(),
            1,
            "failed clipboard write must not look successful"
        );
        assert!(rt.state.error.is_some());
        rt.frame(2.0);
        assert!(rt.state.copied_blocks.is_empty());
    }
}

#[cfg(test)]
#[test]
fn attachment_only_messages_have_no_empty_bubble_and_keep_long_names_accessible() {
    let filename = format!("Quarterly-研究-{}.pdf", "x".repeat(120));
    let expected_title = format!("Open {filename}");
    let id = "12345678901234567890123456789012";
    let mut rt = crate::app()
        .init(move || {
            let mut s = State::default();
            preview_empty(&mut s);
            s.snapshot.transcript = serde_json::from_value(json!([
                {"role":"user","seq":2,"text":"","attachments":[{"id":id,"name":filename}]},
                {"role":"user","seq":3,"text":"One more file","attachments":[{"id":"12345678901234567890123456789034","name":"second.pdf"}]},
                {"role":"assistant","seq":4,"text":"Ready."}
            ])).unwrap();
            s
        })
        .headless_runtime((720., 510.), rune::Env::default());
    rt.frame(0.0);
    assert!(rt.find("turn-2/user-bubble").is_none());
    let [x, _, w, _] = rt.presented(&format!("attachment-{id}")).unwrap().0;
    let [left, _, width, _] = rt.presented("composer-dock").unwrap().0;
    assert!(x >= left && x + w <= left + width);
    let [_, file_y, _, file_h] = rt
        .presented("attachment-12345678901234567890123456789034")
        .unwrap()
        .0;
    let [_, bubble_y, _, _] = rt.presented("turn-3/user-bubble").unwrap().0;
    assert!(file_y + file_h <= bubble_y);
    assert_eq!(rt.scroll_max_f64("transcript").unwrap().0, 0.0);
    let tree = rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.label() == Some(expected_title.as_str()))
    );
}

#[cfg(test)]
#[test]
fn markdown_preserves_nested_lists_and_actually_opens_safe_links() {
    const URL: &str = "https://example.com/report";
    const TABLE_URL: &str = "https://example.com/table";
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview_empty(&mut s);
            s.snapshot.transcript = serde_json::from_value(json!([
                {"role":"assistant","text":format!(
                    "# Project notes\n\nA [report]({URL}) and [second copy]({URL}) and [unsafe](javascript:alert(1)).\n\n- First item\n  - Nested detail\n- Second item\n\n> Source quotation\n\n| Document | Link |\n|---|---|\n| Handoff | [Table report]({TABLE_URL}) |"
                )}
            ])).unwrap();
            s
        })
        .headless_runtime((1120., 780.), rune::Env::default());
    rt.frame(0.0);
    let elements = rt.elements();
    for text in [
        "Project notes",
        "First item",
        "Nested detail",
        "Second item",
        "Source quotation",
    ] {
        assert!(
            elements
                .iter()
                .any(|node| node.text.as_deref() == Some(text)),
            "{text}"
        );
    }
    let heading = rt.presented("markdown-block-0").unwrap().0;
    let paragraph = rt.presented("markdown-block-1").unwrap().0;
    assert!(
        heading[3] > paragraph[3],
        "heading should be visually primary"
    );
    assert!(rt.find("javascript:alert(1)").is_none());
    assert!(
        rt.take_url_requests().is_empty(),
        "rendering must not open links"
    );
    let link = |index| format!("markdown-turn-local-0-link-{index}");
    let [x, y, w, h] = paragraph;
    let start = (0..w as usize)
        .map(|i| x + i as f32)
        .find(|px| rt.text_offset_at("markdown-block-1", *px, y + h / 2.0) == Some(3))
        .unwrap();
    rt.pointer_down(start, y + h / 2.0);
    rt.pointer_move(start + 80.0, y + h / 2.0);
    rt.pointer_up(start + 80.0, y + h / 2.0);
    assert!(
        rt.take_url_requests().is_empty(),
        "dragging to select text must not activate its link"
    );
    rt.click(&link(0));
    assert_eq!(rt.take_url_requests(), [URL]);
    rt.update(|_, tx| tx.focus(link(1), true));
    rt.frame(0.0);
    assert_eq!(rt.presented_focus_key(), Some(link(1).as_str()));
    rt.key(rune::KeyEvent {
        key: Key::Enter,
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert_eq!(rt.take_url_requests(), [URL]);
    rt.click(&link(2));
    assert_eq!(rt.take_url_requests(), [TABLE_URL]);
    for unsafe_url in [
        "file:///etc/passwd",
        "data:text/html,foo",
        "javascript:alert(1)",
        "https://a:b@example.com",
        "https://exa mple.test",
        "https://example.com/\\test",
    ] {
        assert!(markdown_web_url(unsafe_url).is_none(), "{unsafe_url}");
    }
}

#[cfg(test)]
#[test]
fn markdown_tables_render_cells_within_the_conversation() {
    for width in [720., 1120.] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_table(&mut s);
                s
            })
            .headless_runtime((width, 510.), rune::Env::default());
        rt.frame(0.0);
        let ([x, _, w, _], _) = rt.presented("table-turn-local-1-1").unwrap();
        let ([dock_x, _, dock_w, _], _) = rt.presented("composer-dock").unwrap();
        assert!(x >= dock_x && x + w <= dock_x + dock_w + 0.5);
        assert!(w >= dock_w - 56.5);
        assert!(rt.find("table-row-0").is_some());
        assert!(rt.find("table-row-2").is_some());
        let ([wide_x, _, wide_w, _], _) = rt.presented("table-turn-local-1-3").unwrap();
        assert!(wide_x >= dock_x && wide_x + wide_w <= dock_x + dock_w + 0.5);
        assert!(rt.scroll_max_f64("table-turn-local-1-3").unwrap().0 > 100.0);
        assert_eq!(rt.scroll_max_f64("transcript").unwrap().0, 0.0);
        let tree = rt.accessibility_tree();
        for text in ["Project", "Northwind", "Review", "2"] {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some(text)),
                "{text}"
            );
        }
    }
}

fn code_block(s: &State, id: String, language: &str, source: String, t: Theme) -> El {
    let t = t.log();
    let lang = language.split_whitespace().next().unwrap_or("Text");
    let code = source.trim_end_matches('\n');
    let body = label(code, META.mono().lh(18.0), t.prose)
        .w_full()
        .wrap_anywhere()
        .spans(highlight(code, lang, t))
        .selectable(true)
        .px(12.0)
        .py(8.0);
    col()
        .key(id.clone())
        .w_full()
        .radius(14.0)
        .fill(t.code)
        .border(1.0, t.code_border)
        .child(
            row()
                .items_center()
                .w_full()
                .pl(12.0)
                .pr(5.0)
                .h(29.0)
                .child(
                    label(lang, META.mono(), t.secondary)
                        .min_w(0.0)
                        .grow(1.0)
                        .truncate_fade()
                        .help(lang),
                )
                .child(
                    crate::theme::copy_icon(s, &id, "Copy code", t)
                        .key("copy")
                        .h(28.0)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            s.copy_text(id.clone(), source.clone(), tx);
                        }),
                ),
        )
        .child(hairline(t))
        .child(body)
}

pub(crate) fn highlight(source: &str, language: &str, t: Theme) -> Vec<Span> {
    let hash_comments = matches!(
        language,
        "py" | "python" | "sh" | "bash" | "ruby" | "rb" | "yaml" | "toml"
    );
    let slash_comments = matches!(
        language,
        "rs" | "rust"
            | "js"
            | "javascript"
            | "ts"
            | "typescript"
            | "c"
            | "cpp"
            | "java"
            | "go"
            | "swift"
    );
    let mut chars = source.char_indices().peekable();
    let mut spans = Vec::new();
    while let Some((start, ch)) = chars.next() {
        let color =
            if (slash_comments && ch == '/' && chars.peek().is_some_and(|(_, ch)| *ch == '/'))
                || (hash_comments && ch == '#')
            {
                while chars.next_if(|(_, ch)| *ch != '\n').is_some() {}
                // Comments can carry instructions and important context.
                // Use readable secondary ink on both the code plate and file viewer.
                t.secondary
            } else if matches!(ch, '"' | '\'' | '`') {
                while let Some((_, next)) = chars.next_if(|(_, next)| *next != '\n') {
                    if next == ch {
                        break;
                    }
                    if next == '\\' {
                        chars.next_if(|(_, next)| *next != '\n');
                    }
                }
                t.syntax_string
            } else if ch.is_alphanumeric() || ch == '_' {
                while chars
                    .next_if(|(_, ch)| ch.is_alphanumeric() || *ch == '_')
                    .is_some()
                {}
                let end = chars.peek().map_or(source.len(), |(offset, _)| *offset);
                let word = &source[start..end];
                if ch.is_ascii_digit()
                    || matches!(
                        word,
                        "true"
                            | "false"
                            | "null"
                            | "None"
                            | "True"
                            | "False"
                            | "int"
                            | "str"
                            | "bool"
                            | "String"
                            | "u32"
                            | "usize"
                            | "f64"
                    )
                {
                    t.syntax_literal
                } else if matches!(
                    word,
                    "as" | "async"
                        | "await"
                        | "class"
                        | "const"
                        | "def"
                        | "else"
                        | "enum"
                        | "export"
                        | "fn"
                        | "for"
                        | "from"
                        | "func"
                        | "function"
                        | "if"
                        | "impl"
                        | "import"
                        | "in"
                        | "let"
                        | "match"
                        | "mut"
                        | "pub"
                        | "return"
                        | "struct"
                        | "use"
                        | "var"
                        | "while"
                        | "with"
                ) {
                    t.syntax_keyword
                } else {
                    continue;
                }
            } else {
                continue;
            };
        let end = chars.peek().map_or(source.len(), |(offset, _)| *offset);
        spans.push(Span::new(start, end).color(color));
    }
    spans
}

#[test]
fn meaningful_code_metadata_and_comments_are_readable_in_all_palettes() {
    for preset in ["studio", "paper", "stone"] {
        for mode in ["light", "dark"] {
            let theme = Theme::new(&json!({"theme":preset,"mode":mode}), false);
            for (surface, background) in [(theme.log(), theme.code), (theme, theme.card)] {
                let foreground = surface.secondary;
                let (fg, bg) = (foreground.luminance(), background.luminance());
                let contrast = (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05);
                assert!(contrast >= 4.5, "{preset} {mode}: {contrast}");
                let spans = highlight("# important comment", "python", surface);
                assert_eq!(spans.len(), 1);
                assert_eq!(spans[0].color, Some(foreground));
            }
        }
    }
}

pub fn preview_empty(s: &mut State) {
    s.page = Page::Chat;
    s.session = "empty-conversation".into();
    s.primary_session = s.session.clone();
}

#[cfg(debug_assertions)]
pub fn preview_composer_state(s: &mut State, state: &str) {
    preview_empty(s);
    match state {
        "busy" => {
            s.snapshot.transcript = serde_json::from_value(json!([
                {"role":"user","text":"Find the Northwind handoff notes."}
            ]))
            .unwrap();
            s.snapshot.run_active = true;
            s.draft = TextEdit::new("Include the updated milestones.");
        }
        "failure" => {
            s.draft = TextEdit::new("Find the Northwind handoff notes.");
            s.send_error = Some("Couldn’t send the message. Try again.".into());
        }
        "attachment" => {
            s.draft = TextEdit::new("Summarize this handoff report.");
            s.attachments.push(crate::state::preview_attachment(
                "Northwind_Q4_2026_Review_計測実験_النتائج_International_Release_Milestones_Consolidated_Final_Report.pdf"
            ));
        }
        "queue" => {
            s.snapshot.run_active = true;
            s.snapshot.queued_messages = vec![json!({
                "message_id": "queued-1",
                "text": "Compare the operational readiness checklist with the Northwind handoff notes and highlight the milestones that have changed since our last review."
            })];
            s.fields.insert(
                "queued:empty-conversation:queued-1".into(),
                TextEdit::new("Compare the readiness checklist with the original handoff notes."),
            );
            s.draft = TextEdit::new("Include the updated milestones.");
        }
        "long-error" => {
            s.draft = TextEdit::new("Find the Northwind handoff notes.");
            s.send_error = Some("Couldn’t submit the message because the model connection timed out. Your draft and attachments are still here. Check that the connection is available and try again. If the problem persists, reconnect from Settings.".into());
        }
        _ => {}
    }
}

pub fn preview_table(s: &mut State) {
    preview_empty(s);
    s.snapshot.transcript = serde_json::from_value(json!([
        {"role":"user","text":"Summarize the project handoff."},
        {"role":"assistant","text":"Here’s the status of the handoff.\n\n| Project | Status | Count |\n|---|:---:|---:|\n| **Northwind** | Ready | 4 |\n| Cedar | `Review` | 2 |\n\nAnd the detailed checklist:\n\n| Project | Design | Build | Review | Documentation | QA | Release | Owner |\n|---|---|---|---|---|---|---|---|\n| Northwind | Done | Done | Done | Done | Ready | Ready | Alex |\n| Cedar | Done | Ready | Review | Pending | Pending | Pending | Priya |"}
    ])).unwrap();
}

pub fn preview(s: &mut State) {
    preview_code(s);
    s.snapshot.transcript=serde_json::from_value(json!([
        {"role":"user","seq":2,"text":"Confirm the Northwind handoff date and draft a reply to Jordan."},
        {"role":"assistant","seq":8,"text":"The Northwind handoff is confirmed for **Friday, December 11**, with all four milestones included."},
        {"role":"user","seq":10,"message_id":"revision","text":"Make the tone slightly warmer and mention I’ll send the checklist before 2 PM."},
        {"role":"assistant","seq":12,"text":"Updated the draft."}
    ])).unwrap();
    s.previous_mail.insert("revision".into(),vec![json!({"approval_id":"earlier","tool":"send_email","args":{"to":"jordan@example.com","subject":"Northwind milestone check-in","body":"Hi Jordan, the handoff is confirmed for Friday, December 11."}})]);
    s.snapshot.pending_approvals = vec![json!({"approval_id":"preview","tool":"send_email",
        "args":{"to":"jordan@example.com","subject":"Northwind milestone check-in","body":"Hi Jordan,\n\nLooking forward to our sync today. The Northwind handoff is confirmed for Friday, December 11, with all four milestones included.\n\nI’ll send the updated checklist before 2 PM.\n\nBest,\nAlex"},
        "preview":{"source":"gmail","messages":[{"sender":"Jordan Lee","body_text":"When is the handoff?"}]}})];
    s.activities = [
        (
            4,
            "read_file",
            json!({"path":"Northwind project brief.pdf"}),
            "Confirmed handoff date.",
        ),
        (
            5,
            "read_file",
            json!({"path":"Milestones — December.xlsx"}),
            "Read all four milestones.",
        ),
        (
            6,
            "read_thread",
            json!({"thread_id":"northwind"}),
            r#"{"subject":"Re: Northwind handoff"}"#,
        ),
    ]
    .into_iter()
    .map(|(seq, tool, args, result)| Activity {
        seq,
        id: format!("northwind-{seq}"),
        title: tool.into(),
        args,
        result: Some(("success".into(), result.into())),
    })
    .collect();
}

pub fn preview_activity_expanded(s: &mut State) {
    preview(s);
    s.disclosed.insert(4);
}

/// Screenshot fixtures only. Production renders the same components from scoped server events.
pub fn preview_review(s: &mut State, stage: &str) {
    preview(s);
    s.previous_mail.clear();
    s.snapshot.pending_approvals.clear();
    s.snapshot.transcript = serde_json::from_value(json!([
        {"role":"user","seq":2,"text":"Find the Northwind handoff notes, send Alex the update, and add the follow-up to my calendar."},
        {"role":"assistant","seq":8,"text":"I found the handoff notes and Alex’s email thread. Friday, December 18 at 2 PM is open for the follow-up."}
    ])).expect("valid review preview");
    s.activities[2].result = Some(("success".into(), r#"{"subject":"Re: Northwind Q4 handoff","snippet":"Please send the final milestones and next steps before Friday."}"#.into()));
    s.activities.push(Activity {
        seq: 7,
        id: "fixture-availability".into(),
        title: "list_events".into(),
        args: json!({}),
        result: Some((
            "success".into(),
            "Available December 18 from 2 to 2:30 PM".into(),
        )),
    });
    match stage {
        "working" => {
            s.snapshot.transcript.truncate(1);
            s.activities.truncate(1);
            s.activities[0].result = None;
            s.snapshot.run_active = true;
        }
        "evidence" => {
            s.disclosed.insert(4);
            s.flags.insert(format!("source-details-{}-4-2", s.session));
        }
        "awaiting-approval" => {
            s.snapshot.pending_approvals = vec![
                json!({"approval_id":"fixture-send","title":"Email Alex","tool":"send_email","args":{
                    "to":"alex@example.com","subject":"Northwind handoff update",
                    "body":"Hi Alex, the final milestones are ready. I’ll send a calendar invite for the follow-up."
                }}),
                json!({"approval_id":"fixture-calendar","title":"Northwind follow-up","tool":"create_event","args":{
                    "title":"Northwind follow-up",
                    "start":"2026-12-18T14:00:00-06:00","end":"2026-12-18T14:30:00-06:00",
                    "timezone":"America/Chicago","attendees":[]
                }}),
            ];
        }
        "executing" => {
            s.snapshot.run_active = true;
            s.preview_review_execution("fixture-send", "send_email", ReviewStep::Returned);
            s.preview_review_execution(
                "fixture-calendar",
                "GOOGLECALENDAR_CREATE_EVENT",
                ReviewStep::Executing,
            );
        }
        "receipt" => {
            s.snapshot.transcript[1].approval_receipts = vec![
                json!({"approval_id":"fixture-send","label":"Sent the update to Alex","decision":"approved","status":"confirmed","decided_at":"2026-12-18T20:00:00Z","detail":"Northwind handoff update"}),
                json!({"approval_id":"fixture-calendar","label":"Added Northwind follow-up","decision":"approved","status":"confirmed","decided_at":"2026-12-18T20:00:01Z","detail":"December 18, 2–2:30 PM"}),
            ]
        }
        _ => {}
    }
    if matches!(stage, "awaiting-approval" | "executing" | "receipt") {
        s.review_lane.seed_preview(8);
    }
}

/// Step the same screenshot-only review without remounting the Rune window.
#[cfg(any(debug_assertions, test))]
pub(crate) fn preview_transition(s: &mut State, stage: &str) {
    let mut fixture = State::default();
    preview_review(&mut fixture, stage);
    s.snapshot = fixture.snapshot;
    s.activities = fixture.activities;
    s.disclosed = fixture.disclosed;
    s.flags.retain(|flag| !flag.starts_with("source-details-"));
    s.flags.extend(fixture.flags);
    s.review_execution = fixture.review_execution;
    if matches!(stage, "awaiting-approval" | "executing" | "receipt") {
        s.review_lane.seed_preview(8);
    }
}

#[test]
fn composer_growth_keeps_new_text_and_focus_immediate() {
    let typed = "First line
Second line
Third line";
    for reduced in [false, true] {
        let mut rt = crate::app()
            .init(|| {
                let mut state = State::default();
                preview_code(&mut state);
                state.snapshot.pending_approvals.clear();
                state
            })
            .headless_runtime((720.0, 510.0), rune::Env::default());
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.0);
        rt.click("draft");
        let before = rt.presented("composer").unwrap().0[3];
        rt.paste(typed.to_owned());
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.draft.text, typed);
        assert!(
            rt.elements()
                .iter()
                .any(|part| part.key.as_deref() == Some("draft") && part.focused)
        );
        let first = rt.presented("composer").unwrap().0[3];
        for _ in 0..18 {
            rt.frame(1.0 / 60.0);
        }
        let final_height = rt.presented("composer").unwrap().0[3];
        assert!(final_height > before + 15.0, "composer did not expand");
        if reduced {
            assert!(
                (final_height - first).abs() < 0.5,
                "Reduce Motion replayed composer height"
            );
        } else {
            assert!(
                first < final_height - 0.5,
                "composer height jumped directly to the final pose"
            );
        }
        assert_eq!(rt.state.draft.text, typed);
    }
}

#[test]
fn opening_email_actions_keeps_send_anchored_at_minimum_size() {
    for reduce in [false, true] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_review(&mut s, "awaiting-approval");
                s
            })
            .headless_runtime((720.0, 510.0), rune::Env::default());
        rt.set_system_reduced_motion(reduce);
        rt.frame(0.0);
        let send = "email-send-fixture-send";
        let before = rt.presented(send).unwrap().0;
        rt.click("email-more-fixture-send");
        assert!(rt.find("email-deny-fixture-send").is_some());
        assert_eq!(before, rt.presented(send).unwrap().0);
        rt.click("email-more-fixture-send");
        assert!(rt.find("email-deny-fixture-send").is_none());
        assert_eq!(before, rt.presented(send).unwrap().0);
    }
}

#[test]
fn long_attachment_and_live_approval_keep_controls_inside_the_window_after_resize() {
    let long_name = "Séminaire_計測実験_النتائج_".repeat(8) + "final-draft.pdf";
    let mut rt = crate::app()
        .init(move || {
            let mut s = State::default();
            preview_review(&mut s, "awaiting-approval");
            s.snapshot.transcript[0].attachments = vec![json!({
                "id": "worst-file", "name": long_name
            })];
            s.snapshot.transcript[0].text = "É".repeat(170);
            s
        })
        .headless_runtime((1120.0, 900.0), rune::Env::default());
    for (width, height) in [(1120.0, 900.0), (720.0, 510.0), (1120.0, 900.0)] {
        rt.set_viewport((width, height), 1.0);
        rt.frame(0.0);
        for id in [
            "attachment-worst-file",
            "email-send-fixture-send",
            "attach-files",
        ] {
            let [x, _, w, _] = rt.presented(id).unwrap_or_else(|| panic!("missing {id}")).0;
            assert!(
                x >= 0.0 && w > 0.0 && x + w <= width + 0.5,
                "{id} overflows: {x}+{w}/{width}"
            );
        }
    }
    rt.click("email-more-fixture-send");
    assert!(rt.find("email-deny-fixture-send").is_some());
}

#[cfg(debug_assertions)]
#[test]
fn composer_icons_keep_bounds_in_busy_failure_and_long_attachment_states() {
    for (width, height) in [(720., 510.), (1120., 780.)] {
        for state in ["busy", "failure", "attachment"] {
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    preview_composer_state(&mut s, state);
                    s
                })
                .headless_runtime((width, height), rune::Env::default());
            rt.frame(0.);
            for key in ["attach-files", "send"] {
                let ([x, y, w, h], _) = rt.presented(key).expect(key);
                assert_eq!((w, h), (32., 32.));
                assert!(x >= 0. && y >= 0. && x + w <= width && y + h <= height);
            }
            let key = match state {
                "busy" => "Stop",
                "failure" => "chat-send-error",
                _ => "staged-files",
            };
            let ([x, y, w, h], _) = rt.presented(key).expect(key);
            assert!(
                x >= 0. && y >= 0. && x + w <= width && y + h <= height,
                "{state}: {key}"
            );
            assert!(rt.find("attach-still").is_some());
            assert!(rt.find("attach-accepted-motion").is_none());
        }
    }
}

#[cfg(test)]
#[test]
fn attachment_failure_keeps_composer_anchored_and_clears_on_staging() {
    let present = std::env::temp_dir().join(format!("bud-attachment-{}.txt", uuid::Uuid::new_v4()));
    let absent = present.with_file_name(format!(
        "bud-missing-{}-{}.txt",
        "handoff_".repeat(19),
        uuid::Uuid::new_v4()
    ));
    std::fs::write(&present, b"test").unwrap();
    for (width, height) in [(720., 510.), (1120., 780.)] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_empty(&mut s);
                s.draft = TextEdit::new("Keep this draft.");
                s.send_error = Some("An unrelated send error.".into());
                s
            })
            .headless_runtime((width, height), rune::Env::default());
        rt.frame(0.);
        let y = |rt: &rune::Runtime<State>| rt.presented("composer").unwrap().0[1];
        let baseline = y(&rt);
        let missing = absent.clone();
        rt.update(move |s, tx| s.drop_attachments(&[missing], tx));
        rt.frame(0.01);
        assert!(rt.state.attachment_error.is_some());
        assert!(rt.state.error.is_none());
        assert!(rt.find("chat-attachment-error").is_some());
        assert!((y(&rt) - baseline).abs() < 0.5);
        rt.settle_all();
        rt.frame(0.7);
        assert!((y(&rt) - baseline).abs() < 0.5);
        let valid = present.clone();
        rt.update(move |s, tx| s.drop_attachments(&[valid], tx));
        rt.settle_all();
        rt.frame(1.2);
        assert!(rt.state.attachment_error.is_none());
        assert!(rt.find("chat-attachment-error").is_none());
        assert_eq!(rt.state.attachments.len(), 1);
        assert_eq!(
            rt.state.send_error.as_deref(),
            Some("An unrelated send error.")
        );
        assert_eq!(rt.state.draft.text, "Keep this draft.");
        assert!((y(&rt) - baseline).abs() < 0.5);
    }
    std::fs::remove_file(present).unwrap();
}

#[test]
fn shell_approval_and_error_feedback_keep_chat_composer_anchored() {
    for (width, height) in [(720., 510.), (1120., 780.)] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_review(&mut s, "awaiting-approval");
                s.draft = TextEdit::new("Keep this follow-up.");
                s
            })
            .headless_runtime((width, height), rune::Env::default());
        rt.frame(0.);
        rt.click("draft");
        let y = |rt: &rune::Runtime<State>| rt.presented("composer").unwrap().0[1];
        let baseline = y(&rt);
        rt.update(|s, _| s.approval_in_flight = Some(("fixture-send".into(), false)));
        rt.settle_all();
        rt.frame(0.7);
        let approving = y(&rt);
        rt.update(|s, _| {
            s.approval_in_flight = None;
            s.error = Some("Couldn’t complete the approval. Please try again.".into());
        });
        rt.settle_all();
        rt.frame(1.4);
        let error = y(&rt);
        assert!(
            (approving - baseline).abs() < 0.5 && (error - baseline).abs() < 0.5,
            "{width}x{height}: baseline {baseline}, pending {approving}, error {error}"
        );
        assert_eq!(rt.presented_focus_key(), Some("draft"));
        assert_eq!(rt.state.draft.text, "Keep this follow-up.");
    }
}

#[test]
fn long_send_error_wraps_without_moving_the_draft() {
    for (width, height) in [(720., 510.), (1120., 780.)] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_empty(&mut s);
                s.draft = TextEdit::new("Retain this draft.");
                s
            })
            .headless_runtime((width, height), rune::Env::default());
        rt.frame(0.);
        rt.click("draft");
        let baseline = rt.presented("composer").unwrap().0[1];
        rt.update(|s, _| {
            s.send_error =
                Some("The service could not submit this message. ".repeat(20) + "Try again.");
        });
        rt.settle_all();
        rt.frame(0.7);
        let [_, _, _, text_height] = rt.presented("chat-send-error-text").unwrap().0;
        assert!((36.0..=70.0).contains(&text_height), "{text_height}");
        assert!((rt.presented("composer").unwrap().0[1] - baseline).abs() < 0.5);
        assert_eq!(rt.presented_focus_key(), Some("draft"));
        assert_eq!(rt.state.draft.text, "Retain this draft.");
        rt.click("dismiss-send-error");
        assert!(rt.state.send_error.is_none());
        assert_eq!(rt.presented_focus_key(), Some("draft"));
    }
}

#[test]
fn queued_editor_escape_restores_edit_focus_without_discarding_main_draft() {
    for (width, height) in [(720., 510.), (1120., 780.)] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_empty(&mut s);
                s.snapshot.run_active = true;
                s.snapshot.queued_messages = vec![json!({
                    "message_id":"queued-1",
                    "text":"Northwind handoff notes and operational readiness. ".repeat(10)
                })];
                s.draft = TextEdit::new("Keep the main follow-up.");
                s
            })
            .headless_runtime((width, height), rune::Env::default());
        rt.frame(0.);
        rt.click("queue-edit-queued-1");
        let field = "queued:empty-conversation:queued-1";
        assert_eq!(rt.presented_focus_key(), Some(field));
        rt.paste("Make it shorter.");
        rt.frame(0.1);
        assert!(rt.state.fields.contains_key(field));
        rt.key(rune::KeyEvent {
            key: Key::Escape,
            mods: Default::default(),
        });
        rt.frame(0.2);
        assert!(!rt.state.fields.contains_key(field));
        assert_eq!(rt.presented_focus_key(), Some("queue-edit-queued-1"));
        assert_eq!(rt.state.draft.text, "Keep the main follow-up.");
        rt.key(rune::KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.3);
        assert_eq!(rt.presented_focus_key(), Some(field));
        rt.click("queue-cancel-queued:empty-conversation:queued-1");
        assert!(!rt.state.fields.contains_key(field));
        assert_eq!(rt.presented_focus_key(), Some("queue-edit-queued-1"));
        assert_eq!(rt.state.draft.text, "Keep the main follow-up.");
    }
}

#[test]
fn markdown_checklist_strike_and_code_header_keep_meaning_and_bounds() {
    let mut missing_strike = false;
    let mut missing_tasks = false;
    let mut control_clipped = false;
    for mode in ["light", "dark"] {
        for (width, height) in [(720., 510.), (1120., 780.)] {
            let filename = "Northwind_Q4_2026_Operational_Readiness_International_Research_Milestones_Signed_Final_Report_"
                .repeat(2) + ".pdf";
            let language = "international-research-configuration-format-".repeat(12);
            let source = format!(
                "## Release checklist\n\n~~Tuesday, Dec 8~~ **Friday, Dec 11**\n\n- [x] Confirm scope\n- [ ] Send final notes\n\n| Area | Status |\n|---|---|\n| Launch | ~~Blocked~~ Ready |\n\n\x60\x60\x60{language}\nversion = 2\n\x60\x60\x60"
            );
            let comparable = source.replace("~~", "");
            let id = "12345678901234567890123456789012";
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    preview_empty(&mut s);
                    s.docs.insert(
                        "settings",
                        json!({"appearance":{"theme":"studio","mode":mode}}),
                    );
                    s.snapshot.transcript = serde_json::from_value(json!([
                        {"role":"user","seq":1,"text":"","attachments":[{"id":id,"name":filename}]},
                        {"role":"assistant","seq":2,"text":source}
                    ]))
                    .unwrap();
                    s
                })
                .headless_runtime((width, height), rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.);
            let size = (width as u32, height as u32);
            let initial = crate::cpu_frame(&mut rt, size).unwrap();
            if let Some(folder) = std::env::var_os("BUD_CHAT_QA_DIR") {
                let file = std::path::PathBuf::from(folder)
                    .join(format!("rich-{mode}-{}.png", width as u32));
                rune::render::write_png(&file, size.0, size.1, &initial).unwrap();
            }
            let region = rt
                .elements()
                .into_iter()
                .find(|e| e.text.as_deref() == Some("Tuesday, Dec 8 Friday, Dec 11"))
                .unwrap()
                .rect;
            let tree = rt.accessibility_tree();
            let done = tree
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some("Completed task"));
            let pending = tree
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some("Incomplete task"));
            missing_tasks |= !(done && pending);
            let [x, y, w, h] = rt.presented("copy").unwrap().0;
            let [left, _, dock_w, _] = rt.presented("composer-dock").unwrap().0;
            control_clipped |=
                w < 24.0 || h < 24.0 || x < left || x + w > left + dock_w + 0.5 || y + h > height;
            // Native pixels, not parser tokens, prove the retired due date is struck.
            rt.update(move |s, _| s.snapshot.transcript[1].text = comparable);
            rt.frame(0.);
            let without = crate::cpu_frame(&mut rt, size).unwrap();
            let [x, y, w, h] = region;
            let mut changed = 0;
            for row in (y.max(0.) as usize)..((y + h).min(height) as usize) {
                for col in (x.max(0.) as usize)..((x + w).min(width) as usize) {
                    let start = (row * size.0 as usize + col) * 4;
                    if initial[start..start + 4] != without[start..start + 4] {
                        changed += 1;
                    }
                }
            }
            missing_strike |= changed < 8;
        }
    }
    assert!(
        !missing_strike,
        "GFM strikethrough must paint on native prose"
    );
    assert!(
        !missing_tasks,
        "task checklist state must be available to accessibility"
    );
    assert!(
        !control_clipped,
        "long language metadata must not shrink the Copy control"
    );
}

#[test]
fn chat_connection_status_does_not_claim_activity_when_disconnected() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview_composer_state(&mut s, "queue");
            s.snapshot.queue_paused = true;
            s.stream_error = Some("Synthetic disconnected stream".into());
            s
        })
        .headless_runtime((720., 510.), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.);
    if let Some(folder) = std::env::var_os("BUD_CHAT_QA_DIR") {
        let file = std::path::PathBuf::from(folder).join("disconnected-paused-720.png");
        let rgba = crate::cpu_frame(&mut rt, (720, 510)).unwrap();
        rune::render::write_png(&file, 720, 510, &rgba).unwrap();
    }
    assert!(
        rt.find("working").is_none(),
        "stale working status during reconnection"
    );
    assert!(rt.find("chat-reconnecting").is_some());
    assert!(
        rt.elements()
            .iter()
            .any(|node| node.text.as_deref() == Some("Queue paused"))
    );
    assert_eq!(rt.presented("queue-playback").unwrap().0[2], 32.0);
}

#[test]
fn queued_edit_waits_for_committed_native_input_and_keeps_focus_local() {
    use std::io::Write;
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let _guard = tokio.enter();
    let app = crate::app();
    let handle = app.handle();
    let api = crate::api::Api::approval_fixture(listener.local_addr().unwrap());
    let mut rt = app
        .init(move || {
            let mut s = State::with_handle(handle);
            preview_empty(&mut s);
            s.api = Some(api);
            s.snapshot.run_active = true;
            s.snapshot.queued_messages = vec![json!({
                "message_id":"queued-1",
                "text":"Send the original report."
            })];
            s.draft = TextEdit::new("Do not change this follow-up.");
            s
        })
        .headless_runtime((720., 510.), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.);
    rt.click("queue-edit-queued-1");
    let key = "queued:empty-conversation:queued-1";
    rt.paste(" Revised.");
    rt.ime(rune::Ime::Preedit("候補".into(), None, Vec::new()));
    rt.frame(0.);
    if let Some(folder) = std::env::var_os("BUD_CHAT_QA_DIR") {
        let file = std::path::PathBuf::from(folder).join("queue-ime-720.png");
        let rgba = crate::cpu_frame(&mut rt, (720, 510)).unwrap();
        rune::render::write_png(&file, 720, 510, &rgba).unwrap();
    }
    assert!(rt.state.field_is_composing(key));
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| { node.label() == Some("Save queued message") && node.is_disabled() }),
        "an active native candidate must not be savable"
    );
    let [x, y, w, h] = rt.presented("queue-save-queued-1").unwrap().0;
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.ime(rune::Ime::Commit("確定".into()));
    rt.frame(0.);
    rt.pointer_up(x + w / 2., y + h / 2.);
    rt.frame(0.);
    assert!(!rt.state.busy, "a release after preedit must not save");
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    rt.ime(rune::Ime::Preedit("保留".into(), None, Vec::new()));
    rt.frame(0.);
    rt.key(rune::KeyEvent {
        key: Key::Escape,
        mods: Default::default(),
    });
    rt.frame(0.);
    assert!(
        rt.state.fields.contains_key(key),
        "first Escape belongs to native input"
    );
    // Commit a revised text and send only on a fresh, deliberate press.
    rt.ime(rune::Ime::Preedit(String::new(), None, Vec::new()));
    rt.frame(0.);
    let final_text = rt.state.field(key).to_owned();
    assert_ne!(final_text, "Send the original report.");
    rt.click("queue-save-queued-1");
    assert!(rt.state.busy);
    let path = "PATCH /sessions/empty-conversation/queue/queued-1 HTTP/1.1";
    let (mut conn, payload) = crate::actions::take_test_post(&listener, path);
    assert_eq!(payload["text"], final_text);
    // A later candidate is not part of committed text and cannot be cleared
    // by acknowledgement of the earlier edit.
    rt.update(|_, tx| tx.focus(key, true));
    rt.frame(0.);
    rt.ime(rune::Ime::Preedit("次".into(), None, Vec::new()));
    rt.frame(0.);
    assert!(rt.state.field_is_composing(key));
    conn.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"edited\":true}",
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while rt.state.busy {
        assert!(Instant::now() < deadline);
        rt.frame(0.01);
        std::thread::sleep(Duration::from_millis(5));
    }
    rt.frame(0.);
    assert!(
        rt.state.field_is_composing(key),
        "late save discarded a live candidate"
    );
    assert_eq!(rt.presented_focus_key(), Some(key));
    assert_eq!(rt.state.draft.text, "Do not change this follow-up.");

    // Complete the second edit explicitly and return keyboard focus to the row.
    rt.ime(rune::Ime::Commit("次".into()));
    rt.frame(0.);
    let edited_text = rt.state.field(key).to_owned();
    rt.click("queue-save-queued-1");
    let (mut conn, payload) = crate::actions::take_test_post(&listener, path);
    assert_eq!(payload["text"], edited_text);
    conn.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"edited\":true}",
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while rt.state.busy {
        assert!(Instant::now() < deadline);
        rt.frame(0.01);
        std::thread::sleep(Duration::from_millis(5));
    }
    rt.frame(0.);
    assert!(!rt.state.fields.contains_key(key));
    assert_eq!(rt.presented_focus_key(), Some("queue-edit-queued-1"));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn earlier_drafts_are_read_only_and_more_keeps_decline_available() {
    let mut s = State::default();
    preview(&mut s);
    let mut rt = crate::app()
        .init(move || s)
        .headless_runtime((1120.0, 900.0), rune::Env::default());
    rt.frame(0.0);
    assert!(rt.find("previous-mail-content-earlier").is_none());
    rt.click("previous-mail-earlier");
    assert!(rt.find("previous-mail-content-earlier").is_some());
    assert!(rt.find("email-send-earlier").is_none());
    assert!(rt.find("email-deny-preview").is_none());
    rt.click("email-more-preview");
    assert!(rt.find("email-deny-preview").is_some());
    assert!(rt.find("email-edit-preview").is_none());
    rt.click("draft-preview-body");
    assert_eq!(rt.presented_focus_key(), Some("draft-preview-body"));
    rt.key(rune::KeyEvent {
        key: rune::Key::Text("!".into()),
        mods: Default::default(),
    });
    rt.frame(0.1);
    assert!(rt.find("email-send-preview").is_some());
    assert!(rt.find("email-revise-preview").is_none());
    assert!(rt.find("email-reset-preview").is_some());
}
#[test]
fn composer_icon_controls_keep_accessible_names_and_fixed_targets() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s.snapshot.run_active = true;
            s.snapshot.queue_paused = true;
            s.draft = TextEdit::new("A follow-up");
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.frame(0.0);
    let tree = rt.accessibility_tree();
    for name in [
        "Send",
        "Resume queued messages",
        "Stop current response",
        "Add attachment",
    ] {
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some(name)),
            "{name}"
        );
    }
    for key in ["send", "queue-playback", "Stop", "attach-files"] {
        let ([_, _, width, height], _) = rt.presented(key).expect(key);
        assert_eq!((width, height), (32.0, 32.0), "{key}");
    }
    rt.update(|s, _| s.snapshot.queue_paused = false);
    rt.frame(0.0);
    assert!(rt.find("queue-playback").is_none());
}

#[test]
fn child_question_has_only_a_scoped_answer_and_does_not_touch_the_primary_draft() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            crate::questions::preview_custom_answer(&mut s);
            s.primary_session = "other-primary".into();
            s.draft = TextEdit::new("Use this primary draft later.");
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.frame(0.0);
    assert!(rt.find("activity-answer").is_some());
    assert!(rt.find("activity-back-to-chat").is_some());
    for key in ["composer", "draft", "attach-files", "send"] {
        assert!(rt.find(key).is_none(), "unexpected primary input: {key}");
    }
    assert!(!rt.state.can_send());
    assert_eq!(rt.state.draft.text, "Use this primary draft later.");
}

pub fn preview_code(s: &mut State) {
    crate::home::preview(s);
    s.snoozed.clear();
    s.dismissed.clear();
    s.page = Page::Chat;
    s.session = "handoff-1".into();
    s.primary_session = s.session.clone();
    s.snapshot = serde_json::from_value(json!({
        "last_seq": 8, "run_active": false, "queue_paused": false, "queued_messages": [],
        "transcript": [
            {"role": "user", "seq": 2, "text": "Confirm the Northwind handoff date and draft a reply to Priya."},
            {"role": "assistant", "seq": 8, "text": "The handoff is **Friday, December 11**, per `northwind.toml`.\n\n```toml\n[handoff]\ndate = \"2026-12-11\"\nmilestones = 4  # Includes final review\n```"}
        ],
        "pending_approvals": [{"approval_id": "preview", "tool": "send_email", "args": {"to":"priya@northwind.com","cc":["team@northwind.com"],"body":"Hi Priya, the Northwind handoff is set for Friday, Dec 11. I’ll send the milestone list ahead of our sync."},
            "preview": {"source": "gmail", "sender_name": "Priya Nair", "cc_label": "Cc, Bcc (1)", "subject": "Northwind milestone check-in", "messages":[{"sender":"Priya Nair","body_text":"When is the handoff?"}],
                "proposed_body_text":"Hi Priya, the Northwind handoff is set for Friday, Dec 11. I’ll send the milestone list ahead of our sync."}}]
    })).expect("valid chat scene");
    s.activities.push(Activity {
        seq: 4,
        id: "read-config".into(),
        title: "read_file".into(),
        args: json!({"path": "northwind.toml"}),
        result: Some(("success".into(), "Read northwind.toml".into())),
    });
    s.draft = TextEdit::default();
}

#[test]
fn stressed_chat_still_has_transcript_room_and_an_in_bounds_send() {
    let path = std::env::temp_dir().join(format!("bud-chat-fixture-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&path).unwrap();
    let files = (0..5)
        .map(|i| {
            let name = format!(
                "{i}-Séminaire_計測実験_النتائج_FinalReviewedTechnicalNotesForQuarterFour.txt"
            );
            let file = path.join(name);
            std::fs::write(&file, "test fixture").unwrap();
            file
        })
        .collect::<Vec<_>>();
    for (w, h) in [(720., 510.), (1560., 900.)] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_code(&mut s);
                s.snapshot.pending_approvals.clear();
                s.snapshot.queue_paused = true;
                s.snapshot.status = "failed".into();
                s.snapshot.queued_messages = (0..20).map(|i| json!({
                    "message_id": format!("queued-{i}"),
                    "text": "Wait until the last document finishes before starting this report. 📎"
                })).collect();
                s.snapshot.recent_runs.push(crate::state::RunOutcome {
                    status: "failed".into(),
                    kind: Some("context_full".into()),
                });
                s.snapshot.background_items = (0..8).map(|i| json!({
                    "id":i,"title":"Import the research review from the project folder","status":"running"
                })).collect();
                s.stream_error = Some("isolated fake reconnect".into());
                s.draft = TextEdit::new("Current draft explaining the next part of the report.\n".repeat(85));
                s
            })
            .headless_runtime((w, h), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        let [x, y, wi, he] = rt.presented("composer").unwrap().0;
        rt.drop_files(files.clone(), Some((x + wi / 2., y + he / 2.)));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.attachments.len(), 5);
        let [_, sy, _, sh] = rt.presented("send").unwrap().0;
        let [_, _, _, th] = rt.presented("transcript").unwrap().0;
        assert!(
            sy + sh <= h - 8.,
            "Send target down to {}, but window height is {h}",
            sy + sh
        );
        assert!(
            th >= 108.,
            "Only {th} pt available to read the current conversation"
        );
    }
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn delayed_send_acceptance_does_not_pull_user_out_of_settings() {
    delayed_send_scenario(false);
}

#[test]
fn acknowledgement_does_not_discard_a_live_ime_composition() {
    delayed_send_scenario(true);
}

#[cfg(test)]
fn accept_chat_fixture_request(
    listener: &std::net::TcpListener,
    deadline: std::time::Instant,
) -> (std::net::TcpStream, String, Vec<u8>) {
    use std::io::{BufRead, BufReader, Read};
    use std::time::{Duration, Instant};
    let conn = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => panic!("no fixture request: {e}"),
        }
    };
    conn.set_nonblocking(false).unwrap();
    conn.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let mut reader = BufReader::new(&conn);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let request = line.trim().to_owned();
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
    let mut body = vec![0; len];
    reader.read_exact(&mut body).unwrap();
    drop(reader);
    (conn, request, body)
}

#[cfg(test)]
fn reply_to_runtime_fixture(mut conn: std::net::TcpStream) {
    use std::io::Write;
    let body = r#"{"mode":"accounts","approval_mode":"strict"}"#;
    write!(conn, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
}

#[cfg(test)]
fn delayed_send_scenario(compose_after_send: bool) {
    use std::io::Write;
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let _guard = tokio.enter();
    let app = crate::app();
    let handle = app.handle();
    let api = crate::api::Api::approval_fixture(listener.local_addr().unwrap());
    let mut rt = app
        .init(move || {
            let mut s = State::with_handle(handle);
            preview_empty(&mut s);
            s.api = Some(api);
            s.draft = TextEdit::new("First send");
            s
        })
        .headless_runtime((720., 510.), rune::Env::default());
    rt.frame(0.);
    rt.click("draft");
    let enter = || rune::KeyEvent {
        key: Key::Enter,
        mods: Default::default(),
    };
    // This Return belongs to the IME candidate window, not Bud's send action.
    rt.ime(rune::Ime::Preedit("候補".into(), None, Vec::new()));
    rt.frame(0.01);
    assert!(rt.state.draft.is_composing());
    assert!(
        !rt.state.can_send(),
        "pointer Send must wait for the candidate too"
    );
    let [x, y, w, h] = rt.presented("send").unwrap().0;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.0);
    assert!(
        !rt.state.sending,
        "disabled Send must not inherit a release after IME blur"
    );
    rt.update(|s, _| s.draft = TextEdit::new("First send"));
    rt.click("draft");
    rt.ime(rune::Ime::Preedit("候補".into(), None, Vec::new()));
    rt.frame(0.0);
    rt.key(enter());
    rt.frame(0.02);
    assert!(!rt.state.sending, "Return sent before composition finished");
    rt.ime(rune::Ime::Preedit(String::new(), None, Vec::new()));
    rt.frame(0.03);
    rt.key(enter());
    rt.key(enter());
    rt.frame(0.04);
    assert!(rt.state.sending);
    assert_eq!(rt.presented_focus_key(), Some("draft"));
    if compose_after_send {
        rt.ime(rune::Ime::Preedit("にほんご".into(), None, Vec::new()));
        rt.frame(0.05);
        assert!(rt.state.draft.is_composing());
    } else {
        rt.click("Settings");
        assert!(rt.state.page == Page::Settings);
        rt.click("owner-name");
        assert_eq!(rt.presented_focus_key(), Some("owner-name"));
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut runtime_seen = false;
    let (mut connection, body) = loop {
        let (conn, request, body) = accept_chat_fixture_request(&listener, deadline);
        if request == "GET /runtime HTTP/1.1" && !compose_after_send && !runtime_seen {
            reply_to_runtime_fixture(conn);
            runtime_seen = true;
            continue;
        }
        assert_eq!(
            request,
            "POST /sessions/empty-conversation/messages HTTP/1.1"
        );
        break (conn, body);
    };
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["text"],
        "First send"
    );
    if !compose_after_send && !runtime_seen {
        let (conn, request, _) = accept_chat_fixture_request(&listener, deadline);
        assert_eq!(request, "GET /runtime HTTP/1.1");
        reply_to_runtime_fixture(conn);
    }
    connection
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while rt.state.sending {
        assert!(Instant::now() < deadline, "acknowledgement did not arrive");
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    // Two rapid Returns during the same in-flight request never issue a second POST.
    assert!(matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));
    if compose_after_send {
        assert!(
            rt.state.draft.is_composing(),
            "acknowledgement erased the live candidate"
        );
        assert_eq!(rt.presented_focus_key(), Some("draft"));
        rt.ime(rune::Ime::Commit("日本語".into()));
        rt.frame(0.08);
        assert!(rt.state.draft.text.contains("日本語"));
    } else {
        assert!(
            rt.state.page == Page::Settings,
            "late send replaced the current view"
        );
        assert_eq!(
            rt.presented_focus_key(),
            Some("owner-name"),
            "late send stole focus"
        );
        assert!(rt.state.draft.text.is_empty());
        assert!(rt.state.send_motion_until.is_none());
        rt.click("Chat");
        assert!(rt.find("composer-send-flight").is_none());
    }
}

#[test]
fn composer_wraps_unbroken_tokens_without_clipping_the_controls() {
    let token = format!(
        "https://docs.example.com/share?token={}",
        "C7k3Nd9pQ1".repeat(80)
    );
    for width in [720., 1120.] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_empty(&mut s);
                s
            })
            .headless_runtime((width, 510.), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        let before = rt.presented("draft-viewport").unwrap().0[3];
        rt.click("draft");
        rt.paste(token.clone());
        rt.frame(0.01);
        let [x, _, w, h] = rt.presented("draft-viewport").unwrap().0;
        let [sx, sy, sw, sh] = rt.presented("send").unwrap().0;
        assert!(
            h > before + 18.0,
            "long token left the field at one line: {h}"
        );
        assert!(x + w < sx && sx + sw <= width && sy + sh <= 510.);
        assert_eq!(rt.state.draft.text, token);
        assert_eq!(rt.presented_focus_key(), Some("draft"));
    }
}

#[test]
fn simultaneous_composer_feedback_is_bounded_in_short_windows() {
    for (width, height) in [(720., 510.), (1120., 780.)] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_empty(&mut s);
                s.snapshot.transcript = serde_json::from_value(json!([
                    {"role":"assistant","text":"The handoff is Friday. Here are the next steps."}
                ])).unwrap();
                s.draft = TextEdit::new("A long follow-up about our operational handoff.\n".repeat(46));
                s.snapshot.queued_messages = (0..8).map(|i| json!({
                    "message_id":format!("queued-{i}"),
                    "text":"Compare the readiness notes with the earlier draft."
                })).collect();
                s.snapshot.queue_paused = true;
                s.attachments = (0..5).map(|i| {
                    let mut file = crate::state::preview_attachment(&format!(
                        "Northwind_Q4_{i}_International_Project_Handoff_計測実験_Final_Report.pdf"
                    ));
                    file.id = format!("{i:032x}");
                    file
                }).collect();
                s.attachment_error = Some(format!("Couldn’t read {}.pdf.", "Northwind_project_revision_".repeat(7)));
                s.send_error = Some("Couldn’t submit. Check whether the model connection has timed out before trying again. ".repeat(12));
                s.error = Some("Couldn’t complete the action. Check the service and try again. ".repeat(12));
                s
            })
            .headless_runtime((width, height), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        let [_, _, _, transcript_height] = rt.presented("transcript").unwrap().0;
        let [_, y, _, h] = rt.presented("send").unwrap().0;
        assert!(
            transcript_height >= 108.0,
            "{width}x{height}: transcript shrunk to {transcript_height}pt"
        );
        assert!(y + h < height && y >= 0.0, "send escaped window: {y}+{h}");
        let [cx, cy, cw, ch] = rt.presented("composer-context").unwrap().0;
        assert!(ch <= if height < 620.0 { 156.0 } else { 248.0 });
        assert_eq!(rt.scroll_at_bottom("composer-context"), Some(true));
        // The capped stack retains access to both its older queue and its latest failures.
        let draft = rt.state.draft.text.clone();
        rt.wheel(cx + cw / 2.0, cy + ch / 2.0, 10_000.0);
        rt.frame(0.01);
        rt.settle_all();
        assert_eq!(rt.scroll_offset_f64("composer-context").unwrap().1, 0.0);
        let [qx, qy, qw, qh] = rt.presented("queue-edit-queued-0").unwrap().0;
        assert!(qy >= cy && qy + qh <= cy + ch);
        rt.pointer_down(qx + qw / 2.0, qy + qh / 2.0);
        rt.pointer_up(qx + qw / 2.0, qy + qh / 2.0);
        rt.frame(0.02);
        assert!(rt.find("queued:empty-conversation:queued-0").is_some());
        rt.key(rune::KeyEvent {
            key: Key::Escape,
            mods: Default::default(),
        });
        rt.frame(0.03);
        assert_eq!(rt.presented_focus_key(), Some("queue-edit-queued-0"));
        assert_eq!(rt.state.draft.text, draft);
    }
}

#[test]
fn clicking_composer_live_controls_preserves_draft_editing_focus() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview_empty(&mut s);
            s.draft = TextEdit::new("Review the project notes.");
            s.snapshot.run_active = true;
            s.snapshot.queue_paused = true;
            s
        })
        .headless_runtime((720., 510.), rune::Env::default());
    rt.frame(0.);
    rt.click("draft");
    assert_eq!(rt.presented_focus_key(), Some("draft"));
    for key in ["send", "Stop", "queue-playback"] {
        rt.click(key);
        rt.frame(0.01);
        assert_eq!(rt.presented_focus_key(), Some("draft"), "{key} stole focus");
    }
}

#[test]
fn composer_placeholder_contrast_and_compact_geometry_in_every_palette() {
    for preset in ["studio", "paper", "stone"] {
        for mode in ["light", "dark"] {
            let appearance = json!({"theme":preset,"mode":mode});
            let theme = Theme::new(&appearance, false);
            let (fg, bg) = (theme.secondary.luminance(), theme.card.luminance());
            let contrast = (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05);
            assert!(
                contrast >= 4.5,
                "composer placeholder: {preset} {mode} {contrast}"
            );
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    preview_empty(&mut s);
                    s.docs.insert("settings", json!({"appearance":appearance}));
                    s
                })
                .headless_runtime((720., 510.), rune::Env::default());
            rt.frame(0.);
            let [_, y, _, h] = rt.presented("composer").unwrap().0;
            assert!(
                (36.0..=38.0).contains(&h),
                "{preset} {mode} input height {h}"
            );
            let [_, ay, aw, ah] = rt.presented("attach-files").unwrap().0;
            let [_, sy, sw, sh] = rt.presented("send").unwrap().0;
            assert_eq!([aw, ah, sw, sh], [32.0; 4]);
            assert!((ay - sy).abs() < 0.5);
            assert!((sy + sh / 2.0 - (y + h / 2.0)).abs() < 1.0);
        }
    }
}

#[test]
fn removing_last_attachment_returns_to_the_input_and_keeps_the_draft() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview_empty(&mut s);
            s.draft = TextEdit::new("Keep the current request.");
            s.attachments.push(crate::state::preview_attachment(
                "Northwind_handoff_final_revised.pdf",
            ));
            s
        })
        .headless_runtime((720., 510.), rune::Env::default());
    rt.frame(0.);
    rt.click("draft");
    let id = rt.state.attachments[0].id.clone();
    rt.click(&format!("remove-{id}"));
    rt.frame(0.01);
    assert!(rt.state.attachments.is_empty());
    assert!(rt.find("staged-files").is_none());
    assert_eq!(rt.presented_focus_key(), Some("draft"));
    assert_eq!(rt.state.draft.text, "Keep the current request.");
}

#[test]
fn delayed_task_fetch_does_not_reopen_a_dismissed_detail_or_old_navigation() {
    use std::io::Write;
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let _guard = tokio.enter();
    let app = crate::app();
    let handle = app.handle();
    let api = crate::api::Api::approval_fixture(listener.local_addr().unwrap());
    let mut rt = app
        .init(move || {
            let mut s = State::with_handle(handle);
            preview_empty(&mut s);
            s.api = Some(api);
            s.snapshot.tasks = (1..3).map(|id| json!({
                "task_id":id,"title":format!("Task {id}"),"status":"running"
            })).collect();
            s.docs.insert("task-detail",json!({
                "parent":"empty-conversation","task":{"task_id":1,"title":"Task 1","status":"running"}
            }));
            s
        })
        .headless_runtime((720.0,510.0),rune::Env::default());
    let accept_request = |id: i64| {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let (conn, request, _) = accept_chat_fixture_request(&listener, deadline);
            if request == "GET /runtime HTTP/1.1" {
                reply_to_runtime_fixture(conn);
                continue;
            }
            assert_eq!(
                request,
                format!("GET /sessions/empty-conversation/tasks/{id} HTTP/1.1")
            );
            break conn;
        }
    };
    let respond = |mut conn: std::net::TcpStream, id: i64| {
        let body = json!({"task":{"task_id":id,"title":format!("Task {id}"),"status":"completed","outcome":"delivered"}}).to_string();
        write!(conn,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
    };
    let wait = |rt: &mut rune::Runtime<State>| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while rt.state.task_fetch.is_some() {
            assert!(Instant::now() < deadline, "task GET did not complete");
            rt.frame(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(5));
        }
        rt.frame(1.0 / 60.0);
    };
    rt.frame(0.0);
    rt.click("task-refresh");
    let refresh = accept_request(1);
    assert!(rt.state.task_fetch.is_some());
    rt.click("task-back");
    assert!(rt.find("task-detail").is_none());
    respond(refresh, 1);
    for _ in 0..12 {
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        rt.find("task-detail").is_none(),
        "refresh response reopened dismissed detail"
    );

    rt.click("queued-task-1");
    let old_nav = accept_request(1);
    assert!(rt.state.task_fetch.is_some());
    rt.click("Settings");
    rt.click("Chat");
    respond(old_nav, 1);
    for _ in 0..12 {
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        rt.find("task-detail").is_none(),
        "fetch reopened old navigation"
    );

    rt.click("queued-task-1");
    let old = accept_request(1);
    rt.click("queued-task-2");
    let current = accept_request(2);
    respond(current, 2);
    wait(&mut rt);
    respond(old, 1);
    for _ in 0..12 {
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(rt.state.doc("task-detail")["task"]["task_id"], 2);
    assert_eq!(rt.state.doc("task-detail")["task"]["outcome"], "delivered");

    rt.click("task-back");
    rt.click("queued-task-1");
    let first = accept_request(1);
    rt.click("queued-task-2");
    let middle = accept_request(2);
    rt.click("queued-task-1");
    let latest = accept_request(1);
    respond(latest, 1);
    wait(&mut rt);
    respond(middle, 2);
    let mut stale_failure = first;
    stale_failure
        .write_all(
            b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .unwrap();
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(rt.state.doc("task-detail")["task"]["task_id"], 1);
    assert_eq!(rt.state.doc("task-detail")["task"]["outcome"], "delivered");
    assert!(
        rt.state.error.is_none(),
        "stale fetch failure showed a global error"
    );
    rt.update(|_, tx| tx.focus("task-back", true));
    rt.frame(0.0);
    rt.key(rune::KeyEvent {
        key: Key::Enter,
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert!(rt.find("task-detail").is_none());
    assert_eq!(rt.presented_focus_key(), Some("queued-task-1"));
}

#[cfg(test)]
#[test]
fn custom_answer_waits_for_native_ime_commit_and_cancel_keeps_other_choices_reachable() {
    use std::io::Write;
    use std::net::TcpListener;
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let _guard = tokio.enter();
    let app = crate::app();
    let handle = app.handle();
    let api = crate::api::Api::approval_fixture(listener.local_addr().unwrap());
    let mut rt = app
        .init(move || {
            let mut s = State::with_handle(handle);
            crate::questions::preview_custom_answer(&mut s);
            s.api = Some(api);
            s
        })
        .headless_runtime((1120., 780.), rune::Env::default());
    rt.frame(0.0);
    let key = "custom-answer-interview";
    let focus_end = |rt: &mut rune::Runtime<State>| {
        rt.update(|_, tx| tx.focus(key, true));
        rt.frame(0.0);
        rt.key(rune::KeyEvent {
            key: Key::End,
            mods: Default::default(),
        });
        rt.frame(0.0);
    };
    focus_end(&mut rt);
    rt.ime(rune::Ime::Preedit("candidate".into(), None, Vec::new()));
    rt.frame(0.0);
    assert!(rt.state.field_is_composing(key));
    assert_eq!(rt.state.field(key), "Product design lead");
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Send answer") && node.is_disabled())
    );
    rt.update(|s, tx| {
        dispatch(
            s,
            tx,
            ComponentAction::SubmitQuestion {
                session: s.session.clone(),
                approval_id: "interview".into(),
                payload: json!({"answers":[{"header":"Role","selected":[],"custom":"old draft"}]}),
            },
        );
    });
    assert!(!rt.state.busy);
    let [x, y, w, h] = rt.presented("send-custom-answer").unwrap().0;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.0);
    assert!(
        !rt.state.busy,
        "pointer must not submit an active candidate"
    );
    rt.update(|s, _| {
        s.fields
            .insert(key.into(), TextEdit::new("Product design lead"));
    });
    focus_end(&mut rt);
    rt.ime(rune::Ime::Preedit("candidate".into(), None, Vec::new()));
    rt.frame(0.0);
    assert!(rt.state.field_is_composing(key));
    rt.key(rune::KeyEvent {
        key: Key::Enter,
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert!(
        !rt.state.busy,
        "IME Enter may commit a candidate, but must not submit"
    );
    rt.update(|s, _| {
        s.fields
            .insert(key.into(), TextEdit::new("Product design lead"));
    });
    focus_end(&mut rt);
    rt.ime(rune::Ime::Preedit("candidate".into(), None, Vec::new()));
    rt.frame(0.0);
    rt.key(rune::KeyEvent {
        key: Key::Escape,
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert_eq!(
        crate::questions::custom_answer_id(&rt.state),
        Some("interview"),
        "first Escape belongs to IME candidate"
    );
    // Independent explicit Cancel attempt; native navigation may commit a preedit.
    rt.update(|s, _| {
        s.fields
            .insert(key.into(), TextEdit::new("Product design lead"));
    });
    focus_end(&mut rt);
    rt.ime(rune::Ime::Preedit("candidate".into(), None, Vec::new()));
    rt.ime(rune::Ime::Preedit(String::new(), None, Vec::new()));
    rt.frame(0.0);
    assert!(!rt.state.field_is_composing(key));
    assert_eq!(rt.state.field(key), "Product design lead");
    rt.ime(rune::Ime::Preedit("candidate".into(), None, Vec::new()));
    rt.frame(0.0);
    rt.click("cancel-custom-answer");
    assert!(crate::questions::custom_answer_id(&rt.state).is_none());
    assert!(!rt.state.field_is_composing(key));
    assert!(!rt.state.busy, "Cancel never answers the question");
    // Rune commits a candidate on a non-text pointer press. Preserve whatever
    // the platform has committed, as the previous Cancel behavior retained
    // the draft for reopening. The visible reopened text must match the POST.
    let retained = rt.state.field(key).to_owned();
    assert!(retained == "Product design lead" || retained == "Product design leadcandidate");
    rt.click("answer-interview-0-custom");
    focus_end(&mut rt);
    rt.ime(rune::Ime::Preedit(" II".into(), None, Vec::new()));
    rt.ime(rune::Ime::Commit(" II".into()));
    rt.frame(0.0);
    let final_text = format!("{retained} II");
    assert_eq!(rt.state.field(key), final_text);
    let path = format!(
        "POST /sessions/{}/approvals/interview/answer HTTP/1.1",
        rt.state.session
    );
    rt.click("send-custom-answer");
    assert!(rt.state.busy);
    let (mut conn, payload) = crate::actions::take_test_post(&listener, &path);
    assert_eq!(payload["answers"][0]["custom"], final_text);
    conn.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Length: 17\r\nConnection: close\r\n\r\n{\"answered\":true}",
    )
    .unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
