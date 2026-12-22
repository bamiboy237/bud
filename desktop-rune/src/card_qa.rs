//! Adversarial native fixtures for approval and artifact-adjacent interactions.
//! Proof is optional, in a caller-owned disposable directory.
use super::*;
use crate::api::Event;
use crate::state::Snapshot;
use rune::Env;
use serde_json::json;

fn settle(rt: &mut rune::Runtime<State>) {
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
}

fn show(rt: &mut rune::Runtime<State>, key: &str) {
    rt.update(|_, tx| tx.scroll_into_view(key.to_owned()));
    settle(rt);
}

// Target the outer viewport explicitly; a nested read-only draft can keep
// keyboard or wheel scrolling local to its own viewport.
fn show_in_transcript(rt: &mut rune::Runtime<State>, key: &str) {
    for _ in 0..4 {
        let [_, y, _, h] = rt.presented(key).unwrap().0;
        let [_, top, _, height] = rt.presented("transcript").unwrap().0;
        if y >= top + 8.0 && y + h <= top + height - 8.0 {
            return;
        }
        let (_, offset) = rt.scroll_offset_f64("transcript").unwrap();
        let (_, max) = rt.scroll_max_f64("transcript").unwrap();
        let desired = (offset + f64::from(y + h / 2.0 - (top + height / 2.0))).clamp(0.0, max);
        rt.update(|_, tx| tx.scroll_to_instant_f64("transcript", 0.0, desired));
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
    }
    let [_, y, _, h] = rt.presented(key).unwrap().0;
    let [_, top, _, height] = rt.presented("transcript").unwrap().0;
    assert!(
        y >= top && y + h <= top + height,
        "could not reveal {key}: y={y}, h={h}, transcript={top}+{height}, offset={:?}, max={:?}",
        rt.scroll_offset_f64("transcript"),
        rt.scroll_max_f64("transcript")
    );
}

// Rune's test-only `click(key)` settles all animations, including the
// stick-bottom viewport, before dispatching. A real user taps the visible
// presented frame, so dispatch those exact pointer events in scrolled tests.
fn tap_visible(rt: &mut rune::Runtime<State>, key: &str) {
    let [x, y, w, h] = rt.presented(key).unwrap().0;
    let [_, top, _, height] = rt.presented("transcript").unwrap().0;
    assert!(
        y >= top && y + h <= top + height,
        "pointer target clipped: {key}"
    );
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn proof_scrolled(rt: &mut rune::Runtime<State>, size: (f32, f32), key: &str, name: &str) {
    if let Ok(dir) = std::env::var("BUD_CARDS_QA_PROOF") {
        let dimensions = (size.0 as u32, size.1 as u32);
        rt.set_renderer_kind(rune::RendererKind::Cpu);
        rune::render::cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
        settle(rt);
        show_in_transcript(rt, key);
        let pixels = crate::paint_cpu_frame(rt, dimensions).unwrap();
        let path = std::path::Path::new(&dir).join(format!("{name}-{}.png", size.0));
        rune::render::write_png(&path, dimensions.0, dimensions.1, &pixels).unwrap();
    }
}

fn proof(rt: &mut rune::Runtime<State>, size: (f32, f32), name: &str) {
    if let Ok(dir) = std::env::var("BUD_CARDS_QA_PROOF") {
        let dimensions = (size.0 as u32, size.1 as u32);
        let pixels = crate::cpu_frame(rt, dimensions).unwrap();
        let path = std::path::Path::new(&dir).join(format!("{name}-{}.png", size.0));
        rune::render::write_png(&path, dimensions.0, dimensions.1, &pixels).unwrap();
    }
}

fn long_handoff() -> String {
    [
        "Please confirm the December handoff checklist before the Friday review.",
        "Alex is checking the deployment readiness and the rollback notes.",
        "Jordan owns the migration summary and the operational documentation.",
        "Casey is verifying the access matrix and the four acceptance checks.",
        "The customer-facing schedule should match the revised release milestones.",
        "Please retain the original reporting dates and verify the new owners.",
    ]
    .repeat(12)
    .join("\n\n")
}

#[test]
fn expanded_original_mail_is_bounded_without_replacing_the_editable_draft() {
    for size in [(720., 510.), (1120., 780.)] {
        for mode in ["light", "dark"] {
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    crate::chat::preview(&mut s);
                    s.docs.get_mut("settings").unwrap()["appearance"] =
                        json!({"theme":"studio", "mode":mode});
                    s.snapshot.pending_approvals[0]["preview"]["messages"] = json!([
                        {"sender":"Aleksandra Wiśniewska-Kowalczyk <aleksandra@example.test>","body_text":long_handoff()},
                        {"sender":"Jordan Lee","body_text":"Please confirm the checklist."}
                    ]);
                    s
                })
                .headless_runtime(size, Env::default());
            rt.set_system_reduced_motion(true);
            settle(&mut rt);
            show(&mut rt, "email-original-preview");
            rt.click("email-original-preview");
            settle(&mut rt);
            show(&mut rt, "thread-preview");
            proof(&mut rt, size, &format!("original-expanded-{mode}"));
            let [x, y, w, h] = rt.presented("thread-preview").unwrap().0;
            assert!(
                h <= if size.1 < 600. { 100. } else { 240. },
                "opening a genuine long original thread occupies {h}pt"
            );
            assert_eq!(rt.scroll_at_bottom("thread-preview"), Some(false));
            rt.wheel(x + w / 2., y + h / 2., -30_000.);
            settle(&mut rt);
            assert_eq!(rt.scroll_at_bottom("thread-preview"), Some(true));
            show(&mut rt, "email-send-preview");
            let [_, send_y, _, send_h] = rt.presented("email-send-preview").unwrap().0;
            assert!(send_y >= 0. && send_y + send_h <= size.1);
            assert!(rt.find("draft-preview-body").is_some());
            assert!(
                rt.state.snapshot.pending_approvals[0]["args"]["body"]
                    .as_str()
                    .unwrap()
                    .starts_with("Hi Jordan,")
            );
            assert!(!rt.state.busy);
            proof(&mut rt, size, &format!("original-and-send-{mode}"));
        }
    }
}

#[test]
fn earlier_draft_remains_read_only_and_locally_scrollable() {
    let size = (720., 510.);
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            crate::chat::preview(&mut s);
            s.previous_mail.get_mut("revision").unwrap()[0]["args"]["body"] = json!(long_handoff());
            s
        })
        .headless_runtime(size, Env::default());
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    show_in_transcript(&mut rt, "previous-mail-earlier");
    tap_visible(&mut rt, "previous-mail-earlier");
    settle(&mut rt);
    show_in_transcript(&mut rt, "previous-mail-content-earlier");
    proof_scrolled(
        &mut rt,
        size,
        "previous-mail-content-earlier",
        "earlier-draft-expanded",
    );
    let [x, y, w, h] = rt.presented("previous-mail-content-earlier").unwrap().0;
    assert!(h <= 132.);
    assert!(
        y >= 0. && y + h < size.1,
        "disclosure viewport: {x},{y},{w},{h}"
    );
    assert_eq!(
        rt.scroll_at_bottom("previous-mail-content-earlier"),
        Some(false)
    );
    rt.wheel(x + w / 2., y + h / 2., -30_000.);
    settle(&mut rt);
    assert_eq!(
        rt.scroll_at_bottom("previous-mail-content-earlier"),
        Some(true)
    );
    assert!(rt.find("email-send-earlier").is_none());
    assert!(rt.find("email-send-preview").is_some());
}

#[test]
fn disclosures_for_multiple_earlier_drafts_are_independent() {
    let size = (720.0, 510.0);
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            crate::chat::preview(&mut s);
            let drafts = s.previous_mail.get_mut("revision").unwrap();
            let mut second = drafts[0].clone();
            second["approval_id"] = json!("another-earlier");
            second["args"]["body"] = json!("Previous revision");
            drafts.push(second);
            s.flags.insert("previous-mail-earlier".into());
            s.flags.insert("previous-mail-another-earlier".into());
            s
        })
        .headless_runtime(size, Env::default());
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    assert!(rt.find("previous-mail-content-earlier").is_some());
    assert!(rt.find("previous-mail-content-another-earlier").is_some());
    show_in_transcript(&mut rt, "previous-mail-another-earlier");
    tap_visible(&mut rt, "previous-mail-another-earlier");
    rt.frame(1.0 / 60.0);
    assert!(rt.find("previous-mail-content-earlier").is_some());
    assert!(rt.find("previous-mail-content-another-earlier").is_none());
}

#[test]
fn long_exact_external_message_keeps_approval_local_and_reachable() {
    for size in [(720., 510.), (1120., 780.)] {
        for mode in ["light", "dark"] {
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    crate::questions::preview_chat(&mut s, "Review handoff", "Send the handoff summary to the project team.");
                    s.docs.get_mut("settings").unwrap()["appearance"] =
                        json!({"theme":"studio", "mode":mode});
                    s.snapshot.pending_approvals = vec![json!({
                        "approval_id":"long-slack",
                        "tool":"SLACK_SEND_MESSAGE",
                        "reference":"4-A",
                        "args":{"channel":"#northwind-project","thread_ts":"1797950000.123","text":long_handoff()},
                        "review":{"require_full_preview":true}
                    })];
                    s
                })
                .headless_runtime(size, Env::default());
            rt.set_system_reduced_motion(true);
            settle(&mut rt);
            show(&mut rt, "full-preview-long-slack");
            proof(&mut rt, size, &format!("slack-exact-{mode}"));
            let viewport = "exact-content-long-slack-Exact message";
            let [x, y, w, h] = rt.presented(viewport).expect("bounded exact message").0;
            assert!(h <= if size.1 < 600. { 128. } else { 240. });
            assert_eq!(rt.scroll_at_bottom(viewport), Some(false));
            rt.wheel(x + w / 2., y + h / 2., -30_000.);
            settle(&mut rt);
            assert_eq!(rt.scroll_at_bottom(viewport), Some(true));
            show(&mut rt, "approval-ok-long-slack");
            let [_, approval_y, _, approval_h] = rt.presented("approval-ok-long-slack").unwrap().0;
            assert!(approval_y >= 0. && approval_y + approval_h <= size.1);
            assert!(rt.find("field-long-slack-Channel").is_some());
            assert!(rt.find("field-long-slack-Thread").is_some());
            assert_eq!(
                rt.state.snapshot.pending_approvals[0]["args"]["text"],
                long_handoff()
            );
            assert!(can_approve(
                &rt.state,
                &rt.state.snapshot.pending_approvals[0]
            ));
            assert!(!rt.state.busy);
            proof(&mut rt, size, &format!("slack-decision-{mode}"));
        }
    }
}

#[test]
fn explicit_review_disclosure_survives_approval_queue_reorder() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            crate::chat::preview_review(&mut s, "awaiting-approval");
            s.snapshot.pending_approvals.push(json!({
                "approval_id":"third","tool":"workspace_create","args":{"path":"review/third.md","content":"Third card."}
            }));
            s
        })
        .headless_runtime((1120., 780.), Env::default());
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    assert!(rt.find("review-disclosure-fixture-send").is_some());
    assert!(rt.find("review-disclosure-fixture-calendar").is_none());
    rt.click("review-row-fixture-calendar");
    settle(&mut rt);
    assert!(rt.find("review-disclosure-fixture-calendar").is_some());
    rt.update(|s, _| {
        s.snapshot.pending_approvals.remove(0);
    });
    settle(&mut rt);
    assert!(
        rt.find("review-disclosure-fixture-calendar").is_some(),
        "the explicitly expanded row cannot collapse merely because it becomes first"
    );
    rt.click("review-row-fixture-calendar");
    settle(&mut rt);
    assert!(rt.find("review-disclosure-fixture-calendar").is_none());
    rt.update(|s, _| s.snapshot.pending_approvals.swap(0, 1));
    settle(&mut rt);
    assert!(rt.find("review-disclosure-fixture-calendar").is_none());
    assert!(!rt.state.busy);
}

fn snapshot_change(s: &mut State, tx: &mut Tx, next: Vec<Value>) {
    s.apply_live_event(
        Event {
            kind: "run.waiting".into(),
            data: Value::Null,
            seq: 1,
            live: true,
        },
        Some(Snapshot {
            pending_approvals: next,
            ..Snapshot::default()
        }),
        tx,
    );
}

#[test]
fn same_id_revision_cannot_reuse_a_stale_mail_edit_or_ime_candidate() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            crate::chat::preview_empty(&mut s);
            s.snapshot.pending_approvals = vec![json!({
                "approval_id":"same-id","tool":"send_email","grantable":true,
                "args":{"to":"old@example.test","subject":"Old context","body":"Old draft"},
            })];
            s
        })
        .headless_runtime((1120., 780.), Env::default());
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    rt.click("draft-same-id-body");
    rt.key(rune::KeyEvent {
        key: rune::Key::End,
        mods: Default::default(),
    });
    rt.key(rune::KeyEvent {
        key: rune::Key::Text(" local edit".into()),
        mods: Default::default(),
    });
    rt.ime(rune::Ime::Preedit(
        "pending candidate".into(),
        None,
        Vec::new(),
    ));
    settle(&mut rt);
    assert!(rt.state.field_is_composing("draft-same-id-body"));
    assert_eq!(rt.state.field("draft-same-id-body"), "Old draft local edit");

    // A grant becoming unavailable is policy metadata, not a replacement
    // message; don't wipe the owner's edit or blur their input.
    rt.update(|s, tx| {
        let mut next = s.snapshot.pending_approvals.clone();
        next[0]["grantable"] = json!(false);
        snapshot_change(s, tx, next);
    });
    settle(&mut rt);
    assert!(rt.state.field_is_composing("draft-same-id-body"));
    assert_eq!(rt.state.field("draft-same-id-body"), "Old draft local edit");

    rt.update(|s, tx| {
        let mut next = s.snapshot.pending_approvals.clone();
        next[0]["args"] =
            json!({"to":"new@example.test","subject":"New context","body":"New draft"});
        snapshot_change(s, tx, next);
    });
    settle(&mut rt);
    assert!(!rt.state.field_is_composing("draft-same-id-body"));
    // The old edit cannot be treated as a deliberate revision of the newly
    // arrived content, even if the same request id is reused.
    assert!(mail_edit(&rt.state, &rt.state.snapshot.pending_approvals[0]).is_none());
    assert_eq!(rt.presented_focus_key(), None);
    rt.ime(rune::Ime::Commit("late stale candidate".into()));
    settle(&mut rt);
    assert!(mail_edit(&rt.state, &rt.state.snapshot.pending_approvals[0]).is_none());
    let (to, subject, message, _, _) = email_origin(&rt.state.snapshot.pending_approvals[0]);
    assert_eq!(
        (to.as_str(), subject.as_str(), message.as_str()),
        ("new@example.test", "New context", "New draft")
    );
    assert!(!rt.state.busy);
}

#[test]
fn distinct_mail_approvals_cannot_reuse_local_edits_armed_confirmation_or_grants() {
    let mail = |id: &str, address: &str, body: &str| {
        json!({"approval_id":id,"tool":"send_email","grantable":true,
            "review":{"risk":"high","concern":"exfiltration"},
            "args":{"to":address,"subject":"Fixture only","body":body}})
    };
    let a = mail("mail-a", "a@example.test", "Draft A");
    let b = mail("mail-b", "b@example.test", "Draft B");
    let initial = a.clone();
    let mut rt = crate::app()
        .init(move || {
            let mut s = State::default();
            crate::chat::preview_empty(&mut s);
            s.snapshot.pending_approvals = vec![initial];
            s
        })
        .headless_runtime((1120., 780.), Env::default());
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    let grants_before = rt.state.docs.get("grants").cloned();
    rt.click("draft-mail-a-body");
    rt.key(rune::KeyEvent {
        key: rune::Key::End,
        mods: Default::default(),
    });
    rt.key(rune::KeyEvent {
        key: rune::Key::Text(" locally edited".into()),
        mods: Default::default(),
    });
    settle(&mut rt);
    let edit = mail_edit(&rt.state, &a).unwrap();
    assert!(can_approve_with_edit(&rt.state, &a, Some(&edit)));
    rt.click("email-send-mail-a");
    settle(&mut rt);
    assert!(rt.find("email-send-mail-a-confirm").is_some());
    let a_for_guard = a.clone();
    rt.update(move |s, tx| {
        let session = s.session.clone();
        // Edited email never grants a persistent permission, even when the
        // underlying tool advertises grantability.
        approve_with_edit(s, tx, &session, &a_for_guard, true, Some(&edit));
    });
    assert!(rt.state.approval_in_flight.is_none());
    assert!(!rt.state.busy);
    let next = b.clone();
    rt.update(move |s, tx| snapshot_change(s, tx, vec![next]));
    settle(&mut rt);
    assert!(rt.find("email-send-mail-a-confirm").is_none());
    assert!(rt.find("email-send-mail-b-confirm").is_none());
    assert!(mail_edit(&rt.state, &b).is_none());
    assert!(!rt.state.fields.contains_key("draft-mail-a-body"));
    assert!(
        !rt.state
            .flags
            .iter()
            .any(|flag| flag.starts_with("confirm:"))
    );
    rt.update(move |s, tx| snapshot_change(s, tx, vec![a]));
    settle(&mut rt);
    assert!(rt.find("email-send-mail-a-confirm").is_none());
    assert!(mail_edit(&rt.state, &rt.state.snapshot.pending_approvals[0]).is_none());
    assert_eq!(rt.state.docs.get("grants").cloned(), grants_before);
    assert!(rt.state.receipt_grants.is_empty());
    assert!(rt.state.approval_in_flight.is_none());
    assert!(!rt.state.busy);
}

#[test]
fn search_activity_cannot_claim_failed_results_and_does_not_hide_sources() {
    let mut call = Activity {
        seq: 1,
        id: "search-proof".into(),
        title: "search_files".into(),
        args: json!({"path":"Reports"}),
        result: Some((
            "ok".into(),
            json!({"ok":false,"count":5,"error":"Folder unavailable"}).to_string(),
        )),
    };
    assert!(file_search_summary(&call).is_none());
    call.result = Some(("success".into(), json!({"count":5}).to_string()));
    assert_eq!(
        file_search_summary(&call).as_deref(),
        Some("Searched Reports (5 found)")
    );
    let sources = [
        Evidence {
            kind: "file",
            title: "Quarterly report".into(),
            excerpt: None,
            path: None,
            url: None,
        },
        Evidence {
            kind: "email",
            title: "Handoff thread".into(),
            excerpt: None,
            path: None,
            url: None,
        },
    ];
    assert_eq!(
        source_title(&sources, file_search_summary(&call)),
        "Searched Reports (5 found), checked 1 file, and read 1 email"
    );
    for status in ["Not ready", "Unapproved", "Incomplete", "In progress"] {
        assert!(!is_positive_status(status));
    }
    assert!(is_positive_status("Ready for review"));
}

#[test]
fn file_selection_shows_exact_path_once_and_no_default_completion_badge() {
    for mode in ["light", "dark"] {
        for size in [(720., 510.), (1120., 780.)] {
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    crate::file_flow::preview_destructive_action(&mut s);
                    s.docs.get_mut("settings").unwrap()["appearance"] =
                        json!({"theme":"studio", "mode":mode});
                    s
                })
                .headless_runtime(size, Env::default());
            rt.set_system_reduced_motion(true);
            settle(&mut rt);
            proof(&mut rt, size, &format!("file-selection-{mode}"));
            let path = "Downloads/IMG_4812.jpg";
            let nodes = rt.elements();
            assert_eq!(
                nodes
                    .iter()
                    .filter(|node| node.text.as_deref() == Some(path))
                    .count(),
                1
            );
            assert!(
                !nodes
                    .iter()
                    .any(|node| node.text.as_deref() == Some("IMG_4812.jpg"))
            );
            let group = "files:preview:copies-files-1:1";
            let pick = format!("{group}:0:pick");
            let before = rt.presented(&pick).unwrap().0;
            rt.click(&pick);
            settle(&mut rt);
            assert!(rt.state.choices[group].contains(&path.to_owned()));
            let after = rt.presented(&pick).unwrap().0;
            assert_eq!(before, after, "changing the choice must not shift a row");
            assert!(rt.state.snapshot.pending_approvals.is_empty());
        }
    }

    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            crate::file_flow::preview_destructive_action_completed(&mut s);
            s
        })
        .headless_runtime((720., 510.), Env::default());
    settle(&mut rt);
    proof(&mut rt, (720., 510.), "file-completion");
    assert!(
        rt.find("surface-duplicates").is_some()
            || rt
                .elements()
                .iter()
                .any(|node| node.text.as_deref() == Some("Originals kept"))
    );
    assert!(
        !rt.elements()
            .iter()
            .any(|node| node.text.as_deref() == Some("Completed"))
    );
    assert_eq!(rt.state.snapshot.surfaces[0]["status"], "completed");
}

#[test]
fn private_browser_keyboard_row_respects_the_workspace_inset() {
    for size in [(720., 510.), (1120., 780.)] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                crate::computer_flow::preview_user_takeover(&mut s);
                s
            })
            .headless_runtime(size, Env::default());
        rt.set_system_reduced_motion(true);
        settle(&mut rt);
        proof(&mut rt, size, "private-handoff");
        for key in [
            "Tab",
            "Enter",
            "Escape",
            "Backspace",
            "Scroll up",
            "Scroll down",
        ] {
            let [_, y, _, h] = rt.presented(key).expect(key).0;
            assert!(
                y >= 0. && y + h <= size.1 - 10.,
                "{key} hits the workspace clip: {y}+{h}"
            );
        }
    }
}

#[test]
fn browser_tab_caption_does_not_pack_domain_into_the_visible_title() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            crate::computer_flow::preview_active_desktop_control(&mut s);
            s.docs.get_mut("browser/view").unwrap()["tabs"].as_array_mut().unwrap()
                .push(json!({"id":"project-news","title":"Project announcements","host":"research.northwind.example.com"}));
            s
        })
        .headless_runtime((720., 510.), Env::default());
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    proof(&mut rt, (720., 510.), "browser-tab-caption");
    let nodes = rt.elements();
    assert!(
        nodes
            .iter()
            .any(|node| node.text.as_deref() == Some("Project announcements"))
    );
    assert!(!nodes.iter().any(|node| {
        node.text
            .as_deref()
            .is_some_and(|t| t.contains("research.northwind.example.com"))
    }));
    assert!(nodes.iter().any(|node| node.help.as_deref()
        == Some("Project announcements (research.northwind.example.com)")));
}

#[test]
fn replacement_clears_answer_input_not_the_unrelated_request_or_composer() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            crate::chat::preview_empty(&mut s);
            s.snapshot.pending_approvals = vec![
                json!({"approval_id":"changed","tool":"ask_user","args":{"question":"Old question"}}),
                json!({"approval_id":"unchanged","tool":"ask_user","args":{"question":"Unrelated"}}),
            ];
            s.fields.insert("custom-answer-mode".into(),TextEdit::new(format!("{}:changed",s.session)));
            s.fields.insert("custom-answer-changed".into(),TextEdit::new("Old custom answer"));
            s.fields.insert("answer-changed-0".into(),TextEdit::new("Old selection"));
            s.choices.insert("answer-changed-0".into(),vec!["Old selection".into()]);
            s.fields.insert("answer-unchanged-0".into(),TextEdit::new("Keep this"));
            s.flags.insert(format!("review-row-open:{}:changed",s.session));
            s
        })
        .headless_runtime((1120., 780.), Env::default());
    settle(&mut rt);
    rt.update(|s, tx| {
        let mut next = s.snapshot.pending_approvals.clone();
        next.swap(0, 1);
        snapshot_change(s, tx, next);
    });
    assert_eq!(rt.state.field("answer-changed-0"), "Old selection");
    rt.update(|s, tx| {
        let mut next = s.snapshot.pending_approvals.clone();
        next[1]["args"] = json!({"question":"New question"});
        snapshot_change(s, tx, next);
    });
    assert!(rt.state.fields.get("custom-answer-mode").is_none());
    assert!(rt.state.fields.get("custom-answer-changed").is_none());
    assert!(rt.state.fields.get("answer-changed-0").is_none());
    assert!(rt.state.choices.get("answer-changed-0").is_none());
    assert_eq!(rt.state.field("answer-unchanged-0"), "Keep this");
    rt.update(|s, tx| {
        let next = vec![s.snapshot.pending_approvals[0].clone()];
        snapshot_change(s, tx, next);
    });
    assert!(
        !rt.state
            .flags
            .contains(&format!("review-row-open:{}:changed", rt.state.session))
    );
}

#[test]
fn meaningful_component_metadata_has_readable_ink_in_every_palette() {
    for preset in ["studio", "paper", "stone"] {
        for mode in ["light", "dark"] {
            let appearance = json!({"theme":preset,"mode":mode});
            let t = Theme::new(&appearance, false);
            for bg in [t.canvas, t.card, t.well, t.fill, t.selected] {
                let (foreground, background) = (t.secondary.luminance(), bg.luminance());
                let contrast =
                    (foreground.max(background) + 0.05) / (foreground.min(background) + 0.05);
                assert!(contrast >= 4.5, "{preset}/{mode}: {contrast}");
            }
            let mut rt = crate::app().init(move || {
                let mut s = State::default();
                crate::chat::preview_empty(&mut s);
                s.docs.insert("settings", json!({"appearance":appearance}));
                s.snapshot.surfaces = vec![json!({
                    "surface_id":"metadata-contrast", "title":"Review", "status":"completed", "task_id":7, "revision":2,
                    "root":{"kind":"stack","children":[
                        {"kind":"metric","label":"Metric label","value":"25"},
                        {"kind":"table","columns":["Product","Amount"],"rows":[],"caption":"Review table caption"},
                        {"kind":"artifact","title":"Readiness brief","path":"reports/readiness.md","kind_label":"Markdown"},
                        {"kind":"choice_list","options":[{"id":"opt","label":"Select option","detail":"12 dollars"}]},
                        {"kind":"event_list","items":[]},
                        {"kind":"event_list","items":[{"title":"Handoff","date_month":"Dec","date_day":"22","time_range":"12 PM","status":"confirmed","summary":"Review the release checklist"}]}
                    ]}
                })];
                s.snapshot.background_items = vec![json!({"id":25,"status":"interrupted","title":"Background fixture"})];
                s
            }).headless_runtime((1120., 780.), Env::default());
            rt.set_system_reduced_motion(true);
            settle(&mut rt);
            let nodes = rt.elements();
            for text in [
                "Task #7",
                "v2",
                "Metric label",
                "PRODUCT",
                "AMOUNT",
                "No entries.",
                "Review table caption",
                "reports/readiness.md",
                "12 dollars",
                "Nothing scheduled for this window.",
                "Review the release checklist",
                "Interrupted",
            ] {
                assert!(
                    nodes.iter().any(|node| node.text.as_deref() == Some(text)
                        && node.text_color == Some(t.secondary)),
                    "{preset}/{mode}: {text} is missing or lacks readable secondary ink"
                );
            }
        }
    }
}
