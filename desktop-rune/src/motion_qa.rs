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
