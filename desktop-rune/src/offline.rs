use super::*;
use crate::state::items;
use std::time::{Duration, Instant};

#[test]
#[ignore = "requires tests.test_server.running in a fresh temporary directory"]
fn offline_flow() {
    let url = std::env::var("BUD_URL").unwrap();
    let port: u16 = url
        .strip_prefix("http://127.0.0.1:")
        .unwrap()
        .parse()
        .unwrap();
    assert!(port != 0 && port != 8420);
    assert!(
        std::env::var("BUD_TOKEN")
            .unwrap()
            .starts_with("offline-process-test-owner-")
    );
    let root = std::env::var("BUD_OFFLINE_ROOT").unwrap();
    let root = Path::new(&root);
    assert!(root.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert_eq!(
        Path::new(&std::env::var("BUD_UI_STATE_PATH").unwrap()),
        root.join("state.json")
    );
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _guard = runtime.enter();
    let client = app().on_key_capture(handle_global_key);
    let handle = client.handle();
    let ready = handle.clone();
    let mut rt = client
        .init(move || State::with_handle(handle))
        .on_ready(move |_| ready.update(|s, _| s.connect()))
        .headless_runtime_with_on_ready((1120.0, 780.0), Env::default());
    wait(&mut rt, "home", |s| !s.session.is_empty());
    assert!(rt.find("home-page").is_some());
    assert!(rt.find("composer").is_none());
    let primary = rt.state.session.clone();
    rt.click("Chat");
    wait(&mut rt, "primary chat", |s| s.page == Page::Chat);
    assert_eq!(rt.state.session, primary);
    assert!(rt.find("composer").is_some());
    rt.update(|s, _| s.session_action("queue/pause", None));
    wait(&mut rt, "queue paused", |s| {
        s.snapshot.queue_paused && !s.busy
    });
    let attachment = root.join("note.txt");
    std::fs::write(&attachment, "A local note").unwrap();
    let ([x, y, w, h], _) = rt.presented("composer").unwrap();
    rt.drop_files(vec![attachment], Some((x + w / 2.0, y + h / 2.0)));
    rt.frame(0.0);
    assert_eq!(rt.state.attachments.len(), 1);
    let staged = rt.state.attachments[0].id.clone();
    send(&mut rt, "Queued");
    wait(&mut rt, "message queued", |s| {
        !s.sending && s.snapshot.queued_messages.len() == 1
    });
    let queued = &rt.state.snapshot.queued_messages[0];
    assert_eq!(queued["attachments"][0]["id"], staged);
    let id = string(queued, "message_id").to_owned();
    rt.click(&format!("queue-edit-{id}"));
    type_text(&mut rt, " edit");
    rt.click(&format!("queue-save-{id}"));
    wait(&mut rt, "queue edit", |s| {
        !s.busy && string(&s.snapshot.queued_messages[0], "text").contains("edit")
    });
    rt.click(&format!("queue-remove-{id}"));
    wait(&mut rt, "queue removed", |s| {
        !s.busy && s.snapshot.queued_messages.is_empty()
    });
    rt.click("queue-playback");
    wait(&mut rt, "queue resumed", |s| {
        !s.busy && !s.snapshot.queue_paused
    });
    let prior_flight = rt.state.send_motion_token;
    send(&mut rt, "Hello");
    wait(&mut rt, "server accepted the chat send", |s| {
        s.send_motion_token != prior_flight
    });
    wait(&mut rt, "streamed reply", |s| {
        s.snapshot
            .transcript
            .iter()
            .any(|turn| turn.text == "Offline reply.")
    });
    rt.click("draft");
    type_text(&mut rt, "Unsaved note");
    let legacy = "feedc0de12345678abcd001122334455".to_owned();
    rt.update(move |s, _| s.open_activity(legacy));
    wait(&mut rt, "legacy activity", |s| s.in_activity());
    assert!(rt.find("activity-back-to-chat").is_some());
    assert!(rt.find("composer").is_none());
    assert!(
        rt.state
            .snapshot
            .transcript
            .iter()
            .any(|turn| turn.text == "Legacy message preserved.")
    );
    rt.click("activity-back-to-chat");
    wait(&mut rt, "return to primary", |s| {
        s.session == primary && s.page == Page::Chat
    });
    assert_eq!(rt.state.draft.text, "Unsaved note");
    rt.update(|s, _| s.open_activity("feedc0de12345678abcd001122334455".to_owned()));
    wait(&mut rt, "reopen legacy activity", State::in_activity);
    rt.click("Home");
    wait(&mut rt, "home returns to primary", |s| {
        s.session == primary && s.page == Page::Home
    });
    assert_eq!(rt.state.draft.text, "Unsaved note");
    rt.update(|s, _| s.draft = TextEdit::default());
    for _ in 0..3 {
        rt.click("Home");
        rt.click("Chat");
        assert_eq!(rt.state.session, primary);
    }
    send(&mut rt, "Save report.md with the draft text.");
    wait(&mut rt, "approval", |s| {
        !s.snapshot.pending_approvals.is_empty()
    });
    let id = string(&rt.state.snapshot.pending_approvals[0], "approval_id").to_owned();
    let file = root.join("data/workspace/report.md");
    assert!(!file.exists());
    let tid = rt.state.snapshot.tasks[0]["task_id"].as_i64().unwrap();
    rt.click(&format!("queued-task-{tid}"));
    wait(&mut rt, "pending task detail", |s| {
        s.doc("task-detail")["task"].is_object()
    });
    rt.click("task-conversation");
    wait(&mut rt, "scoped task activity", |s| {
        s.in_activity()
            && s.snapshot
                .pending_approvals
                .iter()
                .any(|item| item["approval_id"] == id)
    });
    assert!(rt.find("composer").is_none());
    rt.click(&format!("approval-ok-{id}"));
    wait(&mut rt, "approved in task activity", |s| {
        s.snapshot.pending_approvals.is_empty()
    });
    rt.click("Chat");
    wait(&mut rt, "completed task in primary", |s| {
        s.session == primary && s.snapshot.tasks.iter().any(|t| t["status"] == "completed")
    });
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "Draft for approval.\n"
    );
    let tid = rt.state.snapshot.tasks[0]["task_id"].as_i64().unwrap();
    rt.update(|s, _| s.navigate(Page::Chat));
    rt.frame(0.0);
    rt.click(&format!("queued-task-{tid}"));
    wait(&mut rt, "task detail", |s| {
        s.doc("task-detail")["task"]["status"] == "completed"
    });
    assert!(rt.find("task-detail").is_some());
    rt.click("task-back");
    assert!(rt.find("draft").is_some());
    send(&mut rt, "Save report.md with the revised draft text.");
    wait(&mut rt, "new task asks, prior file is untouched", |s| {
        !s.snapshot.pending_approvals.is_empty()
    });
    let declined_id = string(&rt.state.snapshot.pending_approvals[0], "approval_id").to_owned();
    let declined_tid = rt.state.snapshot.pending_approvals[0]["task_id"]
        .as_i64()
        .unwrap();
    rt.set_system_reduced_motion(true);
    rt.click("Home");
    rt.click(&format!("approval-snooze-{declined_id}"));
    assert!(rt.find("Until restored").is_some());
    rt.click("Until restored");
    assert!(
        rt.state
            .snapshot
            .pending_approvals
            .iter()
            .any(|p| p["approval_id"] == declined_id)
    );
    assert!(
        rt.state
            .snoozed
            .contains(&format!("approval:{declined_id}"))
    );
    assert!(rt.find("home-resolution-receipt").is_some());
    rt.click("home-later-toggle");
    rt.click(&format!("restore-approval:{declined_id}"));
    rt.click(&format!("queue-approval:{declined_id}"));
    rt.click(&format!("approval-deny-{declined_id}"));
    wait(&mut rt, "real decline recorded", |s| {
        !s.snapshot
            .pending_approvals
            .iter()
            .any(|p| p["approval_id"] == declined_id)
    });
    assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
        node.label()
            .is_some_and(|text| text.starts_with("Declined:"))
    }));
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "Draft for approval.\n"
    );
    rt.click("Chat");
    wait(&mut rt, "denied write reports an undelivered task", |s| {
        s.snapshot.tasks.iter().any(|task| {
            task["task_id"] == declined_tid
                && task["status"] == "completed"
                && task["outcome"] == "not_delivered"
        })
    });
    rt.frame(0.0);
    let row_key = format!("queued-task-{declined_tid}");
    assert!(rt.elements().iter().any(|node| {
        node.path.contains(&row_key)
            && node.key.as_deref() == Some("task-status-label")
            && node.text.as_deref() == Some("Not delivered")
    }));
    rt.update(|_, tx| tx.scroll_to_bottom_instant("task-bar-scroll"));
    rt.frame(0.0);
    rt.click(&row_key);
    wait(&mut rt, "undelivered task detail", |s| {
        s.doc("task-detail")["task"]["task_id"] == declined_tid
            && s.doc("task-detail")["task"]["outcome"] == "not_delivered"
    });
    assert!(rt.elements().iter().any(|node| {
        node.key.as_deref() == Some("task-detail-status")
            && node.text.as_deref() == Some("Not delivered")
    }));
    rt.click("task-back");
    rt.set_system_reduced_motion(false);
    rt.click("Settings");
    rt.click("Appearance");
    rt.click("Dark");
    let mut restored = State::default();
    restored.load_ui_state(root.join("state.json"));
    assert_eq!(restored.doc("settings")["appearance"]["mode"], "dark");
    rt.click("Routines");
    rt.click("New routine");
    rt.click("Custom");
    rt.click("routine-advanced");
    for (field, value) in [
        ("routine-title", "Brief"),
        ("routine-prompt", "Prepare briefing"),
        ("routine-cron", "99 9 * * 1"),
    ] {
        rt.click(field);
        type_text(&mut rt, value);
    }
    rt.click("Create routine");
    wait(&mut rt, "invalid schedule", |s| {
        !s.busy && s.settings_errors.contains_key("routine-create")
    });
    assert_eq!(rt.state.field("routine-title"), "Brief");
    assert!(rt.find("routine-create").is_some());
    rt.click("routine-cron");
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: rune::Mods {
            cmd: true,
            ..Default::default()
        },
    });
    type_text(&mut rt, "0 9 * * 1");
    rt.click("Create routine");
    wait(&mut rt, "corrected schedule", |s| {
        !s.form_open && !items(&s.doc("routines")["routines"]).is_empty()
    });
    let id = string(&rt.state.doc("routines")["routines"][0], "routine_id").to_owned();
    for status in ["paused", "active"] {
        rt.click(&format!("{id}/routine-toggle"));
        wait(&mut rt, status, |s| {
            s.doc("routines")["routines"][0]["status"] == status
        });
    }

    rt.click("Chat");
    wait(&mut rt, "back to primary chat", |s| s.page == Page::Chat);
    assert_eq!(rt.state.session, primary);
    let prior_user_count = rt
        .state
        .snapshot
        .transcript
        .iter()
        .filter(|turn| turn.role == "user")
        .count();
    rt.click("draft");
    type_text(&mut rt, "Test provider model not found.");
    rt.click("send");
    wait(&mut rt, "provider terminal failure", |s| {
        s.snapshot.queue_paused
            && s.snapshot.recent_runs.last().is_some_and(|run| {
                run.status == "failed" && run.kind.as_deref() == Some("model_unavailable")
            })
    });
    assert!(rt.find("run-failure").is_some());
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| { node.label() == Some("The selected model isn’t available") })
    );
    assert!(
        !rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| { node.label().unwrap_or("").contains("OFFLINE_PROVIDER_BODY") })
    );
    let seq = rt.state.snapshot.last_seq;
    assert_eq!(
        rt.state
            .snapshot
            .transcript
            .iter()
            .filter(|turn| turn.role == "user")
            .count(),
        prior_user_count + 1
    );
    rt.click("run-failure-recovery");
    assert!(rt.find("manage-accounts").is_some());
    assert_eq!(
        rt.state.snapshot.last_seq, seq,
        "Model access must not retry automatically"
    );
    rt.click("Chat");
    wait(&mut rt, "same failure survives reload", |s| {
        s.snapshot
            .recent_runs
            .last()
            .is_some_and(|run| run.status == "failed")
    });
    assert!(rt.find("run-failure").is_some());
    rt.click("draft");
    type_text(&mut rt, "Test recovery, no side effects.");
    rt.click("send");
    wait(&mut rt, "explicit retry unpauses and recovers", |s| {
        !s.snapshot.queue_paused
            && s.snapshot
                .transcript
                .iter()
                .any(|turn| turn.role == "assistant" && turn.text.contains("Offline reply."))
    });
    assert!(rt.find("run-failure").is_none());
    rt.click("draft");
    type_text(&mut rt, "Test provider unauthorized.");
    rt.click("send");
    wait(&mut rt, "provider unauthorized", |s| {
        s.snapshot.queue_paused
            && s.snapshot
                .recent_runs
                .last()
                .is_some_and(|run| run.status == "failed" && run.kind.as_deref() == Some("auth"))
    });
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| { node.label() == Some("The provider denied access") })
    );
}

#[test]
#[ignore = "requires a fresh isolated backend held at the actual workspace commit boundary"]
fn offline_approval_feedback() {
    let url = std::env::var("BUD_URL").unwrap();
    let port: u16 = url
        .strip_prefix("http://127.0.0.1:")
        .unwrap()
        .parse()
        .unwrap();
    assert!(port != 0 && port != 8420);
    assert!(
        std::env::var("BUD_TOKEN")
            .unwrap()
            .starts_with("offline-process-test-owner-")
    );
    let root = std::env::var("BUD_OFFLINE_ROOT").unwrap();
    let root = Path::new(&root);
    assert!(root.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert_eq!(
        Path::new(&std::env::var("BUD_UI_STATE_PATH").unwrap()),
        root.join("state.json")
    );
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _guard = runtime.enter();
    let client = app().on_key_capture(handle_global_key);
    let handle = client.handle();
    let ready = handle.clone();
    let mut rt = client
        .init(move || State::with_handle(handle))
        .on_ready(move |_| ready.update(|s, _| s.connect()))
        .headless_runtime_with_on_ready((1120.0, 780.0), Env::default());
    wait(&mut rt, "hold fixture home", |s| !s.session.is_empty());
    let primary = rt.state.session.clone();
    rt.click("Chat");
    wait(&mut rt, "hold fixture chat", |s| s.page == Page::Chat);
    assert_eq!(rt.state.session, primary);
    send(&mut rt, "Save report.md with the draft text.");
    wait(&mut rt, "held approval", |s| {
        !s.snapshot.pending_approvals.is_empty()
    });
    let id = string(&rt.state.snapshot.pending_approvals[0], "approval_id").to_owned();
    let original_seed =
        std::env::var("BUD_REPLAY_SEED").map_or(17, |value| value.parse::<u64>().unwrap());
    let mut seed = original_seed;
    for step in 0..12 {
        // Stable, dependency-free LCG. Print each action so a CI failure gives a replay seed.
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let event = (seed >> 32) % 4;
        eprintln!("Bud replay {original_seed} step {step}: {event}");
        match event {
            0 => {
                rt.set_viewport((720.0, 510.0), 1.0);
                rt.frame(0.0);
                rt.set_viewport((1120.0, 780.0), 1.0);
            }
            1 => {
                rt.click("Settings");
                rt.click("Permissions");
                rt.click("permissions-computers");
                assert!(rt.find("settings-subsection-back").is_some());
                rt.click("settings-subsection-back");
            }
            2 => {
                rt.update(|_, tx| tx.focus("Routines", true));
                rt.frame(0.0);
                let enter = KeyEvent {
                    key: Key::Enter,
                    mods: Default::default(),
                };
                rt.key(enter.clone());
                rt.repeat_key(enter);
                rt.frame(0.0);
                assert!(rt.state.page == crate::state::Page::Routines);
            }
            _ => {
                // Switch to an existing read-only activity, then reattach the primary approval stream.
                rt.update(|s, _| s.open_activity("feedc0de12345678abcd001122334455".to_owned()));
                wait(&mut rt, "replay alternate activity", State::in_activity);
                assert!(rt.find("composer").is_none());
                rt.click("Chat");
                wait(&mut rt, "replay reattach approval", |s| {
                    s.session == primary
                });
            }
        }
        rt.frame(0.0);
        assert!(
            rt.state
                .snapshot
                .pending_approvals
                .iter()
                .any(|item| item["approval_id"] == id)
        );
        assert!(!root.join("data/workspace/report.md").exists());
    }
    let key = format!("approval-ok-{id}");
    rt.click("Home");
    wait(&mut rt, "approve from Home", |s| s.page == Page::Home);
    // Second item is a disposable agenda fixture; the approval itself below
    // is delivered by the actual Python backend and held before workspace dispatch.
    rt.update(|s, _| {
        let mut home = s.doc("home").clone();
        if !home.is_object() {
            home = serde_json::json!({});
        }
        home["next_event"] = serde_json::json!({
            "title":"Pipeline review", "queue_label":"Pipeline review today at 2 PM",
            "start_iso":"2026-12-17T14:00:00-06:00",
            "when_label":"Thu, Dec 17 · 2:00 PM",
            "summary":"Review the data pipeline and yesterday’s batch."
        });
        s.docs.insert("home", home);
    });
    let compact = std::env::var_os("BUD_REPLAY_COMPACT").is_some();
    let size = if compact { (720, 510) } else { (1120, 780) };
    if compact {
        rt.set_viewport((size.0 as f32, size.1 as f32), 1.0);
        rt.frame(0.0);
        rt.click(&format!("queue-approval:{id}"));
    }
    // Measure the already-resting slot, not the preceding Home navigation.
    for _ in 0..24 {
        rt.frame(0.016);
    }
    let slot = format!("focus-approval:{id}");
    let ([x, y, w, h], _) = rt.presented(&key).unwrap();
    let click_twice = |runtime: &mut Runtime<State>| {
        for _ in 0..2 {
            runtime.pointer_down(x + w / 2.0, y + h / 2.0);
            runtime.pointer_up(x + w / 2.0, y + h / 2.0);
        }
        runtime.frame(0.0);
        assert!(
            runtime.find("approval-status").is_some()
                || runtime.state.snapshot.pending_approvals.is_empty()
        );
    };
    if let Ok(path) = std::env::var("BUD_REPLAY_CAPTURE") {
        use std::io::Write;
        let mut file = std::io::BufWriter::new(
            std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&path)
                .unwrap(),
        );
        rt.set_renderer_kind(rune::RendererKind::Cpu);
        cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
        let mut timeline = Vec::new();
        for frame in 0..108 {
            if frame == 16 {
                click_twice(&mut rt);
            }
            rt.frame(1.0 / 24.0);
            file.write_all(&paint_cpu_frame(&mut rt, size).unwrap())
                .unwrap();
            timeline.push(serde_json::json!({
                "frame":frame, "ms":frame * 1000 / 24,
                "approval_pending":rt.find(&key).is_some(),
                "decision_receipt":rt.find("home-resolution-receipt").is_some(),
                "next_card":rt.find("home-event").is_some(),
                "prior_rect":rt.presented(&slot).map(|(rect, _)| rect),
                "receipt_rect":rt.presented("home-resolution-receipt").map(|(rect, _)| rect),
                "next_rect":rt.presented("home-event").map(|(rect, _)| rect),
            }));
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            timeline
                .iter()
                .any(|f| f["decision_receipt"] == true && f["next_card"] == false)
        );
        assert!(
            timeline
                .iter()
                .any(|f| f["decision_receipt"] == false && f["next_card"] == true)
        );
        assert!(
            !timeline
                .iter()
                .any(|f| f["decision_receipt"] == true && f["next_card"] == true)
        );
        let point = |key: &str| -> [f64; 2] {
            let rect = timeline.iter().find_map(|f| f[key].as_array()).unwrap();
            [rect[0].as_f64().unwrap(), rect[1].as_f64().unwrap()]
        };
        let prior = point("prior_rect");
        let receipt = point("receipt_rect");
        let settled = timeline.last().unwrap()["next_rect"].as_array().unwrap();
        assert!(
            (prior[0] - receipt[0]).abs() < 1.0 && (prior[1] - receipt[1]).abs() < 1.0,
            "{prior:?} vs {receipt:?}"
        );
        assert!(
            (prior[0] - settled[0].as_f64().unwrap()).abs() < 1.0
                && (prior[1] - settled[1].as_f64().unwrap()).abs() < 1.0
        );
        std::fs::write(
            format!("{path}.json"),
            serde_json::to_vec_pretty(&timeline).unwrap(),
        )
        .unwrap();
    } else {
        click_twice(&mut rt);
    }
    wait(
        &mut rt,
        "accepted approval leaves UI while action has not completed",
        |s| s.snapshot.pending_approvals.is_empty() && s.approval_in_flight.is_none(),
    );
    let marker = root.join("data/checkpoint");
    let started = Instant::now();
    while !marker.is_file() && started.elapsed() < Duration::from_secs(5) {
        rt.frame(0.02);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(marker.is_file(), "the approved action did not start");
    assert!(
        !root.join("data/workspace/report.md").exists(),
        "slow action is still running"
    );
    assert!(rt.find(&key).is_none());
    assert!(rt.state.error.is_none());
    assert!(
        rt.state
            .snapshot
            .transcript
            .iter()
            .flat_map(|turn| &turn.approval_receipts)
            .all(|receipt| receipt["approval_id"] != id),
        "approval acceptance is not a completion receipt"
    );
}

fn wait(rt: &mut Runtime<State>, step: &str, ready: impl Fn(&State) -> bool) {
    let start = Instant::now();
    loop {
        rt.frame(start.elapsed().as_secs_f64());
        if ready(&rt.state) {
            rt.settle_all();
            rt.frame(start.elapsed().as_secs_f64());
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(12),
            "{step}: {:?}, {:?}",
            rt.state.error,
            rt.state.stream_error
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn type_text(rt: &mut Runtime<State>, text: &str) {
    rt.key(KeyEvent {
        key: Key::Text(text.into()),
        mods: Default::default(),
    });
    rt.frame(0.0);
}

fn send(rt: &mut Runtime<State>, text: &str) {
    rt.click("draft");
    type_text(rt, text);
    rt.click("send");
}
