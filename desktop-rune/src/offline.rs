use super::*;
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
    let client = app().on_key_capture(shortcut);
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
    rt.click("New chat");
    wait(&mut rt, "new chat", |s| s.session != primary);
    let session = rt.state.session.clone();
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
    rt.click("Resume");
    wait(&mut rt, "queue resumed", |s| {
        !s.busy && !s.snapshot.queue_paused
    });
    send(&mut rt, "Hello");
    wait(&mut rt, "streamed reply", |s| {
        s.snapshot
            .transcript
            .iter()
            .any(|turn| turn.text == "Offline reply.")
    });
    rt.click("draft");
    type_text(&mut rt, "Unsaved note");
    rt.click("New chat");
    wait(&mut rt, "switch", |s| s.session != session);
    assert!(rt.state.draft.text.is_empty());
    rt.click(&format!("recent-{session}"));
    wait(&mut rt, "restore", |s| s.session == session);
    assert_eq!(rt.state.draft.text, "Unsaved note");
    rt.click("New chat");
    wait(&mut rt, "new workspace request", |s| s.session != session);
    send(&mut rt, "Save report.md with the draft text.");
    wait(&mut rt, "approval", |s| {
        !s.snapshot.pending_approvals.is_empty()
    });
    let id = string(&rt.state.snapshot.pending_approvals[0], "approval_id").to_owned();
    let file = root.join("data/workspace/report.md");
    assert!(!file.exists());
    rt.click("Home");
    wait(&mut rt, "home review", |s| s.page == Page::Home);
    rt.click(&format!("approval-ok-{id}"));
    wait(&mut rt, "completed task", |s| {
        s.snapshot.pending_approvals.is_empty()
            && s.snapshot.tasks.iter().any(|t| t["status"] == "completed")
    });
    assert_eq!(
        std::fs::read_to_string(file).unwrap(),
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
        !s.busy && s.error.is_some()
    });
    assert_eq!(rt.state.field("routine-title"), "Brief");
    rt.click("Dismiss");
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
    for (status, action) in [("paused", "Pause"), ("active", "Resume")] {
        rt.click(&format!("{id}/{action}"));
        wait(&mut rt, status, |s| {
            s.doc("routines")["routines"][0]["status"] == status
        });
    }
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
