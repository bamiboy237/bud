use std::{sync::Arc, time::Duration};

use reqwest::{Method, Url};
use rune::{Cursor, Cx, El, Image, ImageCache, ImageLimits, Phase, TextEdit, Tx, col, el, row};
use serde_json::{Value, json};

use crate::{
    actions::{ComponentAction, approval_path, dispatch},
    api::Api,
    state::{Page, State, items, string},
    theme::{
        CARD_HEAD, ICON_IMAGE, ICON_LOCK, ICON_REFRESH, LABEL, META, TITLE, Theme, action, button,
        card, content, dot, ghost_icon, icon, inline, input, label, paragraph, space,
    },
};

const VIEW: &str = "browser/view";
const URL: &str = "browser-address";
const TEXT: &str = "browser-input";
const BROWSER: &str = "M3.25 4.25h13.5v11.5H3.25z M3.25 7.75h13.5 M5.6 6h.6";
const NOTES: &str = "M5 3.25h10a1.5 1.5 0 0 1 1.5 1.5v10.5a1.5 1.5 0 0 1-1.5 1.5H5a1.5 1.5 0 0 1-1.5-1.5V4.75A1.5 1.5 0 0 1 5 3.25Z M3.5 7.5h13 M6.5 10.5h7 M6.5 13h5";

pub fn mac_access(s: &State, item: &Value, t: Theme) -> Option<El> {
    if item["tool"] != "open_app"
        || item["args"]["app"] != "Notes"
        || item["grantable"] == true
        || item["require_full_preview"] == true
        || item["review"]["require_full_preview"] == true
        || item["args"]
            .as_object()?
            .keys()
            .any(|k| !matches!(k.as_str(), "app" | "mac"))
        || !s.snapshot.pending_approvals.contains(item)
    {
        return None;
    }
    let id = string(item, "approval_id");
    approval_path(s, &s.session, id, "")?;
    let session = s.session.clone();
    let request = item.clone();
    let decline = id.to_owned();
    let approve_session = session.clone();
    let context = string(item, "reference");
    let mut detail = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(label("Open Notes?", TITLE, t.ink).wrap_anywhere());
    if !context.is_empty() {
        detail = detail.child(label(context, META, t.secondary).wrap_anywhere());
    }
    if let Some(mac) = item["args"]["mac"].as_str() {
        detail = detail.child(label(mac, META, t.secondary).wrap_anywhere());
    }
    let body = card(t)
        .key("mac-app-access")
        .max_w(380.0)
        .radius(14.0)
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(12.0)
                .child(
                    el().size(40.0, 40.0)
                        .shrink_by(0.0)
                        .radius(9.0)
                        .fill(if t.dark {
                            t.well
                        } else {
                            rune::color::hex("#F3E9BF").unwrap()
                        })
                        .center()
                        .child(icon(NOTES, t.ink).size(22.0, 22.0)),
                )
                .child(detail),
        );
    Some(
        crate::cards::review_details(body, item, t).child(
            col()
                .w_full()
                .gap(8.0)
                .child(
                    button("Allow once", t, true)
                        .key("mac-access-allow")
                        .w_full()
                        .h(36.0)
                        .disabled(!crate::cards::can_approve(s, item))
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            crate::cards::approve_reviewed(s, tx, &approve_session, &request, false)
                        }),
                )
                .child(
                    inline("Don’t allow", t)
                        .key("mac-access-decline")
                        .center()
                        .w_full()
                        .h(36.0)
                        .disabled(s.busy)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            dispatch(
                                s,
                                tx,
                                ComponentAction::DeclineAction {
                                    session: session.clone(),
                                    approval_id: decline.clone(),
                                },
                            )
                        }),
                ),
        ),
    )
}

#[derive(Default)]
pub struct ComputerFlow {
    generation: u64,
    selected: Option<String>,
    frame: Option<Image>,
    archived: Option<String>,
    loading: bool,
    posting: bool,
    error: Option<&'static str>,
}

pub fn navigate(s: &mut State) {
    s.clear_fields(&[URL, TEXT]);
    s.computer = ComputerFlow {
        generation: s.computer.generation + 1,
        ..Default::default()
    };
    if s.page == Page::Browser {
        refresh(s);
    }
}

fn valid_tab(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn target<'a>(doc: &'a Value, preferred: Option<&str>) -> Option<&'a str> {
    if doc["connected"] != true || doc["enabled"] == false || doc["handoff_open"] == true {
        return None;
    }
    let private = doc["private"] == true;
    if private && doc["interactive"] != true {
        return None;
    }
    let mut ids = items(&doc["tabs"])
        .iter()
        .map(|tab| string(tab, "id"))
        .filter(|id| valid_tab(id));
    if private {
        return ids.find(|id| *id == string(doc, "takeover_tab"));
    }
    ids.clone()
        .find(|id| Some(*id) == preferred)
        .or_else(|| ids.clone().find(|id| *id == string(doc, "active_tab")))
        .or_else(|| ids.next())
}

async fn image(api: &Api, path: &str) -> Option<Image> {
    let mut response = api
        .request(Method::GET, path)
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    if !bytes.starts_with(b"\xff\xd8\xff") || !bytes.ends_with(b"\xff\xd9") {
        return None;
    }
    tokio::task::spawn_blocking(move || {
        let cache = ImageCache::new(Arc::new(|| {}));
        let frame = cache.load_with_limits(bytes, ImageLimits::new().with_max_pixels(16_777_216));
        frame.wait().ok()?;
        Some(frame)
    })
    .await
    .ok()?
}

fn current(s: &State, generation: u64) -> bool {
    s.page == Page::Browser && s.computer.generation == generation
}

pub fn refresh_if_changed(s: &mut State, doc: Value) {
    if !s.computer.posting && s.doc(VIEW) != &doc {
        s.docs.insert(VIEW, doc);
        navigate(s);
    }
}

fn refresh(s: &mut State) {
    request(s, None);
}

fn request(s: &mut State, post: Option<(&'static str, Value)>) {
    let (Some(api), Some(handle)) = (s.api.clone(), s.handle.clone()) else {
        return;
    };
    if s.computer.posting || s.page != Page::Browser {
        return;
    }
    let flow = &mut s.computer;
    flow.generation += 1;
    let generation = flow.generation;
    let preferred = flow.selected.clone();
    flow.archived = None;
    flow.loading = true;
    flow.posting = post.is_some();
    flow.error = None;
    if flow.posting {
        flow.frame = None;
        s.clear_fields(&[URL, TEXT]);
    }
    tokio::spawn(async move {
        let failed = if let Some((path, body)) = post {
            !matches!(api.request(Method::POST, &format!("{VIEW}/{path}"))
                .timeout(Duration::from_secs(45)).json(&body).send().await,
                Ok(response) if response.status().is_success())
        } else {
            false
        };
        // Re-read even after a timeout: a takeover may have succeeded on the server.
        let doc = api.optional_doc(VIEW).await;
        let selected = doc
            .as_ref()
            .ok()
            .and_then(|d| target(d, preferred.as_deref()))
            .map(str::to_owned);
        let tab = selected.clone();
        handle.update(move |s, _| {
            if !current(s, generation) {
                return;
            }
            let flow = &mut s.computer;
            flow.posting = false;
            flow.loading = tab.is_some();
            if flow.selected != tab
                || doc.as_ref().ok().map(|d| &d["private"]) != Some(&s.doc(VIEW)["private"])
            {
                s.clear_fields(&[URL, TEXT]);
                s.computer.frame = None;
            }
            s.computer.selected = tab;
            if failed {
                s.computer.error = Some("Action not confirmed. Check the tab before trying again.");
            }
            match doc {
                Ok(doc) => {
                    s.docs.insert(VIEW, doc);
                }
                Err(_) => {
                    s.docs.remove(VIEW);
                    s.computer.error = Some("Couldn’t check browser access. Refresh to try again.");
                }
            }
        });
        let Some(tab) = selected else { return };
        let frame = image(&api, &format!("{VIEW}/{tab}/image")).await;
        handle.update(move |s, _| {
            if !current(s, generation) {
                return;
            }
            s.computer.loading = false;
            if frame.is_none() && s.computer.error.is_none() {
                s.computer.error = Some("Preview unavailable. Refresh to check the connection.");
            }
            s.computer.frame = frame;
        });
    });
}

fn open_capture(s: &mut State, id: &str) {
    let (Some(api), Some(handle)) = (s.api.clone(), s.handle.clone()) else {
        return;
    };
    if s.computer.posting || id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return;
    }
    s.computer.generation += 1;
    let generation = s.computer.generation;
    s.computer.archived = Some(id.to_owned());
    s.computer.frame = None;
    s.computer.loading = true;
    s.computer.error = None;
    let path = format!("browser/frames/{id}");
    tokio::spawn(async move {
        let frame = image(&api, &path).await;
        handle.update(move |s, _| {
            if current(s, generation) {
                s.computer.loading = false;
                if frame.is_none() {
                    s.computer.error = Some("This capture is no longer available.");
                }
                s.computer.frame = frame;
            }
        });
    });
}

fn control(s: &mut State, path: &'static str, mut body: Value) {
    let doc = s.doc(VIEW);
    let Some(id) = target(doc, None) else { return };
    if doc["private"] != true
        || s.computer.selected.as_deref() != Some(id)
        || s.computer.archived.is_some()
        || s.computer.frame.is_none()
        || s.computer.loading
    {
        return;
    }
    body["tab"] = json!(id);
    request(s, Some((path, body)));
}

fn go(s: &mut State) {
    let url = s.field(URL);
    if Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host()) {
        control(s, "control/navigate", json!({"url":url}));
    } else {
        s.computer.error = Some("Enter an HTTP or HTTPS address.");
    }
}

fn type_text(s: &mut State) {
    if let Some(edit) = s.fields.get(TEXT)
        && !edit.text.is_empty()
    {
        control(s, "control/type", json!({"text":edit.text}));
    }
}

fn controls(s: &State, t: Theme) -> El {
    let mut keys = row().w_full().flex_wrap().gap(6.0);
    for key in ["Tab", "Enter", "Escape", "Backspace"] {
        keys = keys.child(inline(key, t).on_press(move |s: &mut State| {
            control(s, "control/key", json!({"key": key}));
        }));
    }
    for (title, glyph, dy) in [
        ("Scroll up", crate::theme::ICON_UP, -480),
        ("Scroll down", crate::theme::ICON_DOWN, 480),
    ] {
        keys = keys.child(
            ghost_icon(title, title, glyph, t).on_press(move |s: &mut State| {
                control(s, "control/scroll", json!({"dx":0,"dy":dy}));
            }),
        );
    }
    col()
        .w_full()
        .gap(8.0)
        .disabled(s.computer.loading)
        .child(
            row()
                .items_center()
                .w_full()
                .gap(8.0)
                .child(
                    input(s, URL, "https://", t)
                        .min_w(0.0)
                        .grow(1.0)
                        .on_submit(|s: &mut State, _| go(s)),
                )
                .child(button("Go", t, false).on_press(go)),
        )
        .child(
            row()
                .items_center()
                .w_full()
                .gap(8.0)
                .child(
                    input(s, TEXT, "Type into the selected field", t)
                        .secure()
                        .min_w(0.0)
                        .grow(1.0)
                        .on_submit(|s: &mut State, _| type_text(s)),
                )
                .child(button("Type", t, false).on_press(type_text)),
        )
        .child(keys)
}

fn preview(frame: &Image, interactive: bool, t: Theme) -> El {
    let image = el()
        .key("browser-preview")
        .w_full()
        .pixels(frame.pixels())
        .radius(t.radius.sm)
        .role("image")
        .label("Browser screenshot");
    if !interactive {
        return image;
    }
    image
        .cursor(Cursor::Pointer)
        .on_drag(|s: &mut State, drag, _| {
            if matches!(drag.phase, Phase::Up)
                && !drag.cancelled()
                && drag.dx.hypot(drag.dy) <= 4.0
                && drag.w > 0.0
                && drag.h > 0.0
                && (0.0..=drag.w).contains(&drag.x)
                && (0.0..=drag.h).contains(&drag.y)
            {
                control(
                    s,
                    "control/click",
                    json!({"nx":drag.x / drag.w, "ny":drag.y / drag.h}),
                );
            }
        })
}

fn toolbar(s: &State, t: Theme, selected: Option<&str>) -> El {
    let doc = s.doc(VIEW);
    let private = doc["private"] == true;
    let mut bar = row().w_full().flex_wrap().items_center().gap(8.0);
    if private {
        let status = if selected.is_some() {
            "You’re in control"
        } else {
            "Paused"
        };
        bar = bar
            .child(label(status, LABEL, t.ink).key("browser-control-status"))
            .child(space())
            .child(
                button("Resume", t, true)
                    .h(28.0)
                    .radius(14.0)
                    .disabled(s.computer.posting)
                    .on_press(|s: &mut State| request(s, Some(("resume", json!({}))))),
            );
    } else if let Some(id) = selected {
        for (title, interactive) in [("Take over", true), ("Pause in Chrome", false)] {
            let tab = id.to_owned();
            bar = bar.child(
                button(title, t, interactive)
                    .h(32.0)
                    .disabled(s.computer.posting)
                    .on_press(move |s: &mut State| {
                        request(
                            s,
                            Some(("takeover", json!({"tab":tab,"interactive":interactive}))),
                        );
                    }),
            );
        }
    }
    if s.snapshot.run_active {
        if !private {
            bar = bar.child(space());
        }
        bar = bar.child(
            inline("Stop", t)
                .key("stop-browser-run")
                .label("Stop chat run")
                .h(if private { 28.0 } else { 32.0 })
                .disabled(s.busy)
                .on_press(|s: &mut State| s.session_action("stop", None)),
        );
    }
    bar
}

fn captures(s: &State, t: Theme) -> El {
    let mut list = col().w_full().gap(8.0);
    for frame in s
        .snapshot
        .transcript
        .iter()
        .rev()
        .flat_map(|turn| turn.browser_frames.iter().rev())
    {
        let id = string(frame, "frame_id").to_owned();
        let title = string(frame, "title");
        let title = if title.is_empty() {
            "Browser capture"
        } else {
            title
        };
        let mut entry = col().key(format!("capture-{id}")).w_full().gap(8.0);
        if s.computer.archived.as_deref() == Some(&id) {
            entry = entry.child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(
                        label(title, LABEL, t.ink)
                            .min_w(0.0)
                            .grow(1.0)
                            .truncate_fade(),
                    )
                    .child(
                        ghost_icon(
                            "Close capture",
                            "Close capture",
                            crate::theme::ICON_CLOSE,
                            t,
                        )
                        .on_press(refresh),
                    ),
            );
            if let Some(frame) = &s.computer.frame {
                entry = entry.child(preview(frame, false, t));
            } else {
                entry = entry.child(paragraph(
                    s.computer.error.unwrap_or("Loading capture…"),
                    t.secondary,
                ));
            }
        } else {
            entry = entry.child(
                action(title, t)
                    .w_full()
                    .gap(8.0)
                    .py(6.0)
                    .disabled(s.computer.posting)
                    .child(icon(ICON_IMAGE, t.secondary))
                    .child(
                        label(title, LABEL, t.ink)
                            .min_w(0.0)
                            .grow(1.0)
                            .truncate_fade(),
                    )
                    .child(label(
                        string(frame, "captured_at")
                            .chars()
                            .take(10)
                            .collect::<String>(),
                        META,
                        t.secondary,
                    ))
                    .on_press(move |s: &mut State| open_capture(s, &id)),
            );
        }
        list = list.child(entry);
    }
    list
}

pub fn view(s: &State, t: Theme, cx: &mut Cx<State>) -> El {
    let doc = s.doc(VIEW);
    let flow = &s.computer;
    let private = doc["private"] == true;
    let selected = target(doc, flow.selected.as_deref());
    let width = if cx.window_size().0 < 1020.0 {
        720.0
    } else {
        920.0
    };
    let mut body = content(width).pt(36.0).gap(12.0).child(
        row()
            .w_full()
            .items_center()
            .gap(8.0)
            .child(label("Browser", TITLE, t.ink))
            .child(space())
            .child(inline("Chat", t).on_press(|s: &mut State| s.navigate(Page::Chat)))
            .child(
                ghost_icon("refresh-browser", "Refresh browser", ICON_REFRESH, t)
                    .disabled(flow.posting)
                    .on_press(refresh),
            ),
    );
    for item in &s.snapshot.pending_setup {
        if item["capability"] == "browser" {
            body = body
                .children(
                    items(&item["steps"])
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|step| paragraph(step, t.secondary)),
                )
                .child(crate::components::permission_card(s, item, t));
        }
    }
    for item in &s.snapshot.pending_approvals {
        if matches!(string(item, "tool"), "enable_browser" | "open_app") {
            body = body.child(crate::cards::approval(s, item, t));
        }
    }
    let mut panel = card(t).radius(14.0).padding(14.0).gap(10.0);
    if !private {
        panel = panel.max_w(520.0);
    }
    if private {
        body = body.child(
            crate::theme::glass(toolbar(s, t, selected), t, 22.0)
                .key("browser-control-pill")
                .max_w(520.0)
                .min_h(42.0)
                .padding(7.0)
                .px(12.0),
        );
    } else if s.snapshot.run_active && selected.is_some() && flow.archived.is_none() {
        body = body.child(
            row()
                .items_center()
                .gap(7.0)
                .child(dot(t.primary, 5.0))
                .child(label("Working in browser", LABEL, t.ink)),
        );
    }
    if flow.archived.is_none()
        && let Some(error) = flow.error
    {
        panel = panel.child(paragraph(error, t.error));
    }
    if let Some(id) = selected {
        let mut tabs = row().w_full().flex_wrap().gap(6.0);
        let single = private
            || items(&doc["tabs"])
                .iter()
                .filter(|tab| valid_tab(string(tab, "id")))
                .count()
                == 1;
        for tab in items(&doc["tabs"]) {
            let key = string(tab, "id").to_owned();
            if !valid_tab(&key) || private && key != id {
                continue;
            }
            let title = string(tab, "title");
            let host = string(tab, "host");
            let name = if title.is_empty() {
                if host.is_empty() {
                    "Browser tab".to_owned()
                } else {
                    host.to_owned()
                }
            } else if host.is_empty() || single {
                title.to_owned()
            } else {
                format!("{title} · {host}")
            };
            if single {
                tabs = tabs.child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(8.0)
                        .child(icon(BROWSER, t.secondary))
                        .child(label(name, LABEL, t.ink).min_w(0.0).truncate_fade()),
                );
                break;
            }
            tabs = tabs.child(
                inline(&name, t)
                    .key(format!("tab-{key}"))
                    .max_w(260.0)
                    .fill(if id == key { t.selected } else { t.card })
                    .a11y_selected(id == key)
                    .disabled(private || flow.posting)
                    .on_press(move |s: &mut State| {
                        s.computer.selected = Some(key.clone());
                        s.computer.frame = None;
                        refresh(s);
                    }),
            );
        }
        panel = panel.child(tabs);
        if flow.archived.is_some() {
            panel = panel.child(inline("Return to preview", t).on_press(refresh));
        } else if let Some(frame) = &flow.frame {
            panel = panel.child(preview(frame, private && !flow.loading, t));
            if private {
                panel = panel.child(controls(s, t));
            }
        } else if flow.error.is_none() {
            panel = panel.child(paragraph(
                if flow.loading {
                    "Updating preview…"
                } else {
                    "Refresh to load a screenshot."
                },
                t.secondary,
            ));
        }
    } else if private {
        panel = panel.child(paragraph(
            if doc["handoff_open"] == true {
                "Continue in Chrome."
            } else {
                "Browser paused."
            },
            t.secondary,
        ));
    } else if flow.loading && flow.archived.is_none() {
        panel = panel.child(paragraph("Checking browser access…", t.secondary));
    } else if flow.error.is_none() || flow.archived.is_some() {
        let message = if doc.is_null() {
            "Browser preview isn’t available on this server."
        } else if doc["enabled"] != true {
            "Ask Bud to connect your browser in chat."
        } else if doc["connected"] != true {
            "Browse is offline. Reconnect the Chrome extension, then refresh."
        } else {
            "Open a tab in Chrome, then refresh."
        };
        panel = panel.child(
            row()
                .items_center()
                .gap(8.0)
                .child(icon(ICON_LOCK, t.secondary))
                .child(paragraph(message, t.secondary).min_w(0.0).shrink()),
        );
        if doc["enabled"] == false {
            panel = panel.child(button("Set up in chat", t, true).on_press(|s: &mut State| {
                if s.draft.text.is_empty() {
                    s.draft = TextEdit::new("Connect my browser.");
                }
                s.navigate(Page::Chat);
            }));
        }
    }
    if !private && flow.archived.is_none() && (selected.is_some() || s.snapshot.run_active) {
        panel = panel.child(toolbar(s, t, selected));
    }
    body = body.child(panel);
    if !private
        && s.snapshot
            .transcript
            .iter()
            .any(|turn| !turn.browser_frames.is_empty())
    {
        body = body
            .child(label("Captures from this chat", CARD_HEAD, t.ink))
            .child(captures(s, t));
    }
    crate::scroll(body)
}

const INTERVIEW_PROMPT: &str =
    "Can you turn the notes from my interview preparation into a clean presentation?";

fn chat_sample(s: &mut State, user: &str) {
    crate::home::preview(s);
    s.page = Page::Chat;
    s.snapshot.pending_approvals.clear();
    s.snapshot.transcript = serde_json::from_value(json!([
        {"role":"user", "message_id":"sample-request", "text":user, "seq":1}
    ]))
    .expect("computer flow sample transcript");
}

pub fn preview_mac_access(s: &mut State) {
    chat_sample(s, "Open Notes so I can review my interview preparation.");
    s.snapshot.pending_approvals.push(json!({
        "approval_id":"open-notes", "tool":"open_app", "args":{"app":"Notes"},
        "grantable":false
    }));
}

fn browser_sample(s: &mut State, private: bool, run_active: bool) {
    chat_sample(s, "Review the interview preparation in my browser.");
    s.page = Page::Browser;
    s.snapshot.run_active = run_active;
    s.docs.insert(VIEW, json!({
        "enabled":true, "connected":true, "private":private, "interactive":private,
        "handoff_open":false, "active_tab":"interview", "takeover_tab":if private { "interview" } else { "" },
        "tabs":[{"id":"interview","title":"Design Engineering Interview","host":"example.com"}]
    }));
    s.computer = ComputerFlow {
        selected: Some("interview".into()),
        loading: true,
        ..Default::default()
    };
}

pub fn preview_computer_use(s: &mut State) {
    browser_sample(s, false, false);
}

pub fn preview_active_desktop_control(s: &mut State) {
    browser_sample(s, false, true);
}

pub fn preview_user_takeover(s: &mut State) {
    browser_sample(s, true, true);
}

pub fn preview_presentation_ready(s: &mut State) {
    chat_sample(s, INTERVIEW_PROMPT);
    s.snapshot.transcript.push(
        serde_json::from_value(json!({
            "role":"assistant", "message_id":"presentation-reply", "seq":4,
            "text":"Your presentation is ready."
        }))
        .expect("presentation sample response"),
    );
    s.snapshot.surfaces.push(json!({
        "surface_id":"interview-presentation", "title":"Design Engineering Interview",
        "surface":"chat", "status":"completed",
        "root":{
            "kind":"artifact", "title":"Design Engineering Interview",
            "path":"Interview/Design Engineering Interview.pdf", "kind_label":"PDF presentation",
            "excerpt":"6 slides · Systems, craft & architecture"
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_preview_never_falls_back_to_another_tab() {
        let mut doc = json!({"private":true,"connected":true,"interactive":true,"tabs":[{"id":"a"},{"id":"b"}],"takeover_tab":"b"});
        assert_eq!(target(&doc, Some("a")), Some("b"));
        doc["takeover_tab"] = json!("closed");
        assert_eq!(target(&doc, None), None);
        doc["takeover_tab"] = json!("b");
        doc["handoff_open"] = json!(true);
        assert_eq!(target(&doc, None), None);
        doc["handoff_open"] = json!(false);
        doc["interactive"] = json!(false);
        assert_eq!(target(&doc, None), None);
    }

    #[test]
    fn valid_selected_tab_precedes_active_and_offline_hides_all() {
        let mut doc = json!({"connected":true,"tabs":[{"id":"../bad"},{"id":"a"},{"id":"b"}],"active_tab":"b"});
        assert_eq!(target(&doc, Some("a")), Some("a"));
        assert_eq!(target(&doc, Some("gone")), Some("b"));
        doc["active_tab"] = Value::Null;
        assert_eq!(target(&doc, None), Some("a"));
        doc["connected"] = json!(false);
        assert_eq!(target(&doc, Some("a")), None);
    }

    #[test]
    fn leaving_invalidates_capture_and_discards_browser_input_only() {
        let mut s = State::default();
        s.fields.insert(TEXT.into(), TextEdit::new("private"));
        s.fields
            .insert(URL.into(), TextEdit::new("https://example.com"));
        s.fields.insert("draft".into(), TextEdit::new("keep"));
        s.computer.archived = Some("frame".into());
        navigate(&mut s);
        s.page = Page::Browser;
        assert!(!current(&s, 0));
        assert!(s.computer.archived.is_none());
        assert!(s.field(TEXT).is_empty() && s.field(URL).is_empty());
        assert_eq!(s.field("draft"), "keep");
    }
}
