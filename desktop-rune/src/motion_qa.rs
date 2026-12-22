use crate::{
    app, chat,
    state::{ReviewStep, State},
};
use rune::{Env, Runtime, TextEdit};
use serde_json::json;

const FRAME: f64 = 1.0 / 60.0;

fn chat_runtime(stage: &str, reduced: bool) -> Runtime<State> {
    let mut state = State::default();
    chat::preview_review(&mut state, stage);
    state.draft = TextEdit::new("Keep this draft unchanged");
    let mut rt = app()
        .init(move || state)
        .headless_runtime((1120.0, 900.0), Env::default());
    rt.set_system_reduced_motion(reduced);
    rt.frame(0.0);
    rt
}

// Runtime::click settles all current motion first. Drive the real pointer to test
// re-targeting on the very next animation frame instead.
fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
}

fn frame_many(rt: &mut Runtime<State>, count: u8) {
    for _ in 0..count {
        rt.frame(FRAME);
    }
}

fn labels(rt: &Runtime<State>, text: &str) -> usize {
    rt.accessibility_tree()
        .nodes
        .iter()
        .filter(|(_, node)| node.label().is_some_and(|label| label.starts_with(text)))
        .count()
}

#[test]
fn rapid_evidence_toggle_retargets_without_losing_the_draft() {
    for reduced in [false, true] {
        let mut rt = chat_runtime("evidence", reduced);
        let (composer, _) = rt.presented("composer").unwrap();
        assert!(rt.state.disclosed.contains(&4));
        press(&mut rt, "activity-trigger");
        assert!(!rt.state.disclosed.contains(&4));
        press(&mut rt, "activity-trigger");
        assert!(rt.state.disclosed.contains(&4));
        press(&mut rt, "activity-trigger");
        assert!(!rt.state.disclosed.contains(&4));
        press(&mut rt, "activity-trigger");
        assert!(rt.state.disclosed.contains(&4));
        let (first, _) = rt.presented("activity-details").unwrap();
        frame_many(&mut rt, 30);
        let (settled, _) = rt.presented("activity-details").unwrap();
        if reduced {
            for (initial, final_position) in first.into_iter().zip(settled) {
                assert!((initial - final_position).abs() < 0.5);
            }
        }
        assert_eq!(labels(&rt, "Sources"), 1);
        assert_eq!(rt.presented("composer").unwrap().0, composer);
        assert_eq!(rt.state.draft.text, "Keep this draft unchanged");
        assert!(!rt.state.sending);
        assert!(rt.duplicate_keys().is_empty());
    }
}

#[test]
fn rapid_review_updates_never_show_confirmation_before_the_server_receipt() {
    for reduced in [false, true] {
        let mut rt = chat_runtime("awaiting-approval", reduced);
        let (composer, _) = rt.presented("composer").unwrap();
        assert!(rt.find("review-row-fixture-send").is_some());
        assert!(rt.find("review-stage-approval").is_some());
        assert!(rt.find("turn-8-receipt-toggle").is_none());

        rt.update(|state, tx| {
            state.snapshot.pending_approvals.clear();
            state.snapshot.run_active = true;
            state.preview_review_execution("fixture-send", "send_email", ReviewStep::Executing);
            tx.animated();
        });
        rt.frame(FRAME);
        assert!(rt.find("review-row-fixture-send").is_none());
        assert!(rt.find("review-execution").is_some());
        assert!(rt.find("review-stage-approval").is_none());
        let (_, execution_opacity) = rt.presented("review-stage-executing").unwrap();
        if reduced {
            assert_eq!(execution_opacity, 1.0);
        } else {
            assert!(
                execution_opacity < 0.98,
                "the execution stage should enter, not jump"
            );
        }
        assert!(rt.find("turn-8-receipt-toggle").is_none());

        rt.update(|state, tx| {
            state.review_execution[0].step = ReviewStep::Returned;
            tx.animated();
        });
        rt.frame(FRAME);
        assert!(rt.find("review-execution").is_some());
        assert!(rt.find("turn-8-receipt-toggle").is_none());
        assert_eq!(labels(&rt, "2 actions confirmed"), 0);

        rt.update(|state, tx| {
            chat::preview_transition(state, "receipt");
            tx.animated();
        });
        rt.frame(FRAME);
        assert!(rt.find("review-execution").is_none());
        assert!(rt.find("review-stage-receipt").is_some());
        assert!(rt.find("turn-8-receipt-toggle").is_some());
        frame_many(&mut rt, 30);
        assert_eq!(labels(&rt, "2 actions confirmed"), 1);
        assert_eq!(rt.presented("composer").unwrap().0, composer);
        assert_eq!(rt.state.draft.text, "Keep this draft unchanged");
        assert!(!rt.state.sending);
    }
}

#[test]
fn compact_home_moves_deliberately_and_restores_queue_focus() {
    for reduced in [false, true] {
        let mut rt = app()
            .init(|| {
                let mut state = State::default();
                crate::home::preview(&mut state);
                state
            })
            .headless_runtime((720.0, 510.0), Env::default());
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.0);
        let selected = "queue-approval:email-jordan";
        press(&mut rt, selected);
        let (first, first_opacity) = rt.presented("home-right").unwrap();
        assert!(rt.find("review-back").is_some());
        assert!(rt.find(selected).is_none());
        frame_many(&mut rt, 20);
        let (settled, settled_opacity) = rt.presented("home-right").unwrap();
        if reduced {
            assert_eq!(first, settled);
            assert_eq!(first_opacity, settled_opacity);
        } else {
            assert!(
                (first[1] - settled[1]).abs() > 0.25 || first_opacity < settled_opacity - 0.05,
                "normal motion should have an intermediate pose"
            );
        }
        // Back is a working control, not a motion-completion callback.
        press(&mut rt, "review-back");
        assert!(rt.find(selected).is_some());
        assert!(rt.find("email-send-email-jordan").is_none());
        assert_eq!(rt.presented_focus_key(), Some(selected));
    }
}

#[test]
fn settings_and_routine_navigation_restore_focus_without_animating_backend_operations() {
    for reduced in [false, true] {
        let mut rt = app()
            .init(|| {
                let mut state = State::default();
                crate::settings::preview(&mut state);
                state.docs.insert("grants", json!({"tools":[]}));
                state.docs.insert("macs", json!({"macs":[]}));
                state
            })
            .headless_runtime((720.0, 510.0), Env::default());
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.0);
        press(&mut rt, "Permissions");
        press(&mut rt, "permissions-computers");
        assert!(rt.find("computers-tab").is_some());
        assert_eq!(rt.presented_focus_key(), Some("settings-subsection-back"));
        press(&mut rt, "settings-subsection-back");
        assert_eq!(rt.presented_focus_key(), Some("permissions-computers"));
        assert!(rt.find("computers-tab").is_none());
        assert!(!rt.state.busy);

        let mut rt = app()
            .init(|| {
                let mut state = State::default();
                crate::routines::preview(&mut state);
                state
            })
            .headless_runtime((720.0, 510.0), Env::default());
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.0);
        press(&mut rt, "New routine");
        assert!(rt.find("routine-form").is_some());
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: Default::default(),
        });
        rt.frame(FRAME);
        assert!(rt.find("routine-form").is_none());
        assert_eq!(rt.presented_focus_key(), Some("New routine"));
        assert!(!rt.state.busy);
    }
}

fn motion_gallery_runtime() -> Runtime<State> {
    let mut state = State::default();
    crate::icon_gallery::preview(&mut state);
    let mut rt = app()
        .init(move || state)
        .headless_runtime((960., 600.), Env::default());
    rt.set_renderer_kind(rune::RendererKind::Cpu);
    rune::render::cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
    rt.frame(0.0);
    rt
}

fn icon_pixels(rt: &mut Runtime<State>) -> Vec<u8> {
    let ([x, y, w, h], _) = rt.presented("gallery-icon-preview").unwrap();
    let pixels = crate::paint_cpu_frame(rt, (960, 600)).unwrap();
    (y as usize..(y + h) as usize)
        .flat_map(|row| {
            let start = (row * 960 + x as usize) * 4;
            let end = start + w as usize * 4;
            pixels[start..end].iter().copied()
        })
        .collect()
}

fn changed_pixels(before: &[u8], after: &[u8]) -> usize {
    before
        .as_chunks::<4>()
        .0
        .iter()
        .zip(after.as_chunks::<4>().0.iter())
        .filter(|(a, b)| a != b)
        .count()
}

#[test]
fn audit_icon_speed_changes_do_not_restart_midflight() {
    for frames in [55, 103] {
        // approximately 38% and 72% at 1×
        let mut rt = motion_gallery_runtime();
        let initial = icon_pixels(&mut rt);
        press(&mut rt, "gallery-icon-replay");
        frame_many(&mut rt, frames);
        let airborne = icon_pixels(&mut rt);
        assert!(
            changed_pixels(&initial, &airborne) > 120,
            "exercise a visibly different pose"
        );
        press(&mut rt, "gallery-icon-speed");
        let slowed = icon_pixels(&mut rt);
        assert!(
            changed_pixels(&initial, &slowed) > 120,
            "speed control jumped from {} changed pixels back to {}",
            changed_pixels(&initial, &airborne),
            changed_pixels(&initial, &slowed),
        );
    }
}

#[test]
fn audit_gallery_reopen_does_not_replay_a_completed_animation() {
    let mut rt = motion_gallery_runtime();
    let initial = icon_pixels(&mut rt);
    press(&mut rt, "gallery-icon-replay");
    for _ in 0..180 {
        rt.frame(FRAME);
    }
    press(&mut rt, "gallery-toggle-icons");
    assert!(rt.find("gallery-icon-preview").is_none());
    press(&mut rt, "gallery-toggle-icons");
    frame_many(&mut rt, 58);
    let reopened = icon_pixels(&mut rt);
    assert!(
        changed_pixels(&initial, &reopened) < 20,
        "reopening gallery replayed the old preview: {} changed pixels",
        changed_pixels(&initial, &reopened)
    );
}

#[test]
fn audit_reduced_motion_does_not_replay_interrupted_gallery_clip() {
    let mut rt = motion_gallery_runtime();
    let initial = icon_pixels(&mut rt);
    press(&mut rt, "gallery-icon-replay");
    frame_many(&mut rt, 48);
    rt.set_system_reduced_motion(true);
    rt.frame(FRAME);
    assert!(changed_pixels(&initial, &icon_pixels(&mut rt)) < 20);
    rt.set_system_reduced_motion(false);
    frame_many(&mut rt, 58);
    let reopened = icon_pixels(&mut rt);
    assert!(
        changed_pixels(&initial, &reopened) < 20,
        "turning off Reduce Motion replayed the old preview: {} changed pixels",
        changed_pixels(&initial, &reopened)
    );
}

#[test]
fn audit_send_motion_does_not_remount_after_editing_followup() {
    let mut rt = chat_runtime("working", false);
    rt.update(|s, tx| {
        s.sending = false;
        s.draft = TextEdit::default();
        s.show_accepted_send(tx);
    });
    rt.frame(FRAME);
    assert!(rt.find("composer-send-flight").is_some());
    rt.update(|s, _| s.draft = TextEdit::new("x"));
    rt.frame(FRAME);
    assert!(rt.find("composer-send-flight").is_none());
    rt.update(|s, _| s.draft = TextEdit::default());
    rt.frame(FRAME);
    assert!(
        rt.find("composer-send-flight").is_none(),
        "clearing a new draft unexpectedly restarts last send"
    );
}

#[test]
fn rail_navigation_never_paints_the_outgoing_workspace() {
    for reduced in [false, true] {
        let mut rt = chat_runtime("awaiting-approval", reduced);
        // This real fixture contains an approval payload and an editable draft.
        // Only the selected rail icon should animate across routes, not chat pixels.
        press(&mut rt, "Home");
        assert!(rt.state.page == crate::state::Page::Home);
        for _ in 0..18 {
            let old: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|el| {
                    el.path.contains("chat-page") && el.exiting && el.opacity > 1.0 / 255.0
                })
                .collect();
            assert!(old.is_empty(), "outgoing Chat still painted");
            rt.frame(FRAME);
        }
        assert_eq!(rt.state.draft.text, "Keep this draft unchanged");
        press(&mut rt, "Chat");
        assert!(rt.state.page == crate::state::Page::Chat);
        for _ in 0..18 {
            assert!(
                !rt.elements()
                    .into_iter()
                    .any(|el| el.path.contains("home-page")
                        && el.exiting
                        && el.opacity > 1.0 / 255.0)
            );
            rt.frame(FRAME);
        }
        assert_eq!(rt.state.draft.text, "Keep this draft unchanged");
    }
}
