use std::{sync::Arc, time::Duration};

use reqwest::{Method, Url};
use rune::{
    Anim, Cursor, Cx, El, Image, ImageCache, ImageLimits, Phase, TextEdit, Tx, col, el, row,
};
use serde_json::{Value, json};

use crate::{
    actions::{ComponentAction, approval_path, dispatch},
    api::Api,
    review_motion::reveal_without_exit,
    state::{Page, State, items, string},
    theme::{
        CARD_HEAD, LABEL, META, ROW_TITLE, TITLE, Theme, WORKSPACE_TOP, action, button, card,
        catalog_ghost_icon, catalog_icon, dot, icon, inline, input, label, paragraph, space,
    },
};

const VIEW: &str = "browser/view";
const URL: &str = "browser-address";
const TEXT: &str = "browser-input";
const BROWSER: &str = "M3.25 4.25h13.5v11.5H3.25z M3.25 7.75h13.5 M5.6 6h.6";
const NOTES: &str = "M5 3.25h10a1.5 1.5 0 0 1 1.5 1.5v10.5a1.5 1.5 0 0 1-1.5 1.5H5a1.5 1.5 0 0 1-1.5-1.5V4.75A1.5 1.5 0 0 1 5 3.25Z M3.5 7.5h13 M6.5 10.5h7 M6.5 13h5";

pub fn mac_access(s: &State, item: &Value, t: Theme) -> Option<El> {
    let app = item["args"]["app"].as_str()?;
    if item["tool"] != "open_app"
        || !matches!(app, "Notes" | "Keynote")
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
        .child(label(format!("Open {app}?"), CARD_HEAD, t.ink).wrap_anywhere());
    let context = if context.is_empty() && app == "Keynote" {
        "Bud needs to open Keynote to work on your presentation."
    } else {
        context
    };
    if !context.is_empty() {
        detail = detail.child(label(context, META, t.secondary).wrap_anywhere());
    }
    if let Some(mac) = item["args"]["mac"].as_str() {
        detail = detail.child(label(mac, META, t.secondary).wrap_anywhere());
    }
    let body = card(t)
        .key("mac-app-access")
        .max_w(380.0)
        .radius(t.radius.md)
        .padding(10.0)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    el().size(32.0, 32.0)
                        .shrink_by(0.0)
                        .radius(t.radius.sm)
                        .fill(if t.dark {
                            t.well
                        } else {
                            rune::color::hex(if app == "Keynote" {
                                "#DEE8F1"
                            } else {
                                "#F3E9BF"
                            })
                            .unwrap()
                        })
                        .center()
                        .child(icon(NOTES, t.ink).size(18.0, 18.0)),
                )
                .child(detail),
        );
    Some(
        crate::cards::review_details(body, item, t).child(
            row()
                .w_full()
                .items_center()
                .justify_end()
                .flex_wrap()
                .gap(6.0)
                .child(
                    inline("Don’t allow", t)
                        .key("mac-access-decline")
                        .h(28.0)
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
                )
                .child(
                    button("Allow once", t, true)
                        .key("mac-access-allow")
                        .h(28.0)
                        .disabled(!crate::cards::can_approve(s, item))
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            crate::cards::approve_reviewed(s, tx, &approve_session, &request, false)
                        }),
                ),
        ),
    )
}

enum InlineCapture {
    Loading,
    Unavailable,
    Ready(Image),
}

#[derive(Default)]
pub struct ComputerFlow {
    generation: u64,
    selected: Option<String>,
    frame: Option<Image>,
    archived: Option<String>,
    inline_capture: Option<(String, InlineCapture)>,
    loading: bool,
    posting: bool,
    control_pending: bool,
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
    flow.control_pending = matches!(&post, Some(("takeover" | "resume", _)));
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
        handle.update(move |s, tx| {
            if !current(s, generation) {
                return;
            }
            if s.computer.control_pending
                || doc.as_ref().is_ok_and(|next| {
                    next["private"] != s.doc(VIEW)["private"]
                        || next["handoff_open"] != s.doc(VIEW)["handoff_open"]
                })
            {
                tx.instant();
            }
            let flow = &mut s.computer;
            flow.posting = false;
            flow.control_pending = false;
            flow.loading = tab.is_some();
            if flow.selected != tab
                || doc.as_ref().ok().map(|d| &d["private"]) != Some(&s.doc(VIEW)["private"])
            {
                s.clear_fields(&[URL, TEXT]);
                s.computer.frame = None;
            }
            if s.computer.selected != tab
                && let Some(id) = tab.as_ref()
            {
                tx.scroll_into_view(format!("tab-{id}"));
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
    if s.computer.posting
        || s.computer.control_pending
        || s.doc(VIEW)["private"] == true
        || s.doc(VIEW)["handoff_open"] == true
        || !valid_frame(id)
        || !s.snapshot.transcript.iter().any(|turn| {
            turn.browser_frames
                .iter()
                .any(|frame| string(frame, "frame_id") == id)
        })
    {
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
        keys = keys.child(
            inline(key, t)
                .label(format!("Send {key} to Chrome"))
                .help(format!("Send {key} to Chrome"))
                .press_on_return()
                .on_press(move |s: &mut State| {
                    control(s, "control/key", json!({"key": key}));
                }),
        );
    }
    for (title, glyph, dy) in [
        ("Scroll up", "arrow-up", -480),
        ("Scroll down", "arrow-down", 480),
    ] {
        keys = keys.child(catalog_ghost_icon(title, title, glyph, t).on_press(
            move |s: &mut State| {
                control(s, "control/scroll", json!({"dx":0,"dy":dy}));
            },
        ));
    }
    col()
        .w_full()
        .gap(8.0)
        .disabled(s.computer.loading)
        .child(
            row()
                .items_center()
                .w_full()
                .gap(6.0)
                .child(
                    input(s, URL, "https://", t)
                        .label("Browser address")
                        .min_w(0.0)
                        .grow(1.0)
                        .on_submit(|s: &mut State, _| go(s)),
                )
                .child(
                    button("Go", t, false)
                        .label("Open address in Chrome")
                        .on_press(go),
                ),
        )
        .child(
            row()
                .items_center()
                .w_full()
                .gap(6.0)
                .child(
                    input(s, TEXT, "Type into the selected field", t)
                        .label("Text for the selected Chrome field")
                        .secure()
                        .min_w(0.0)
                        .grow(1.0)
                        .on_submit(|s: &mut State, _| type_text(s)),
                )
                .child(
                    button("Type", t, false)
                        .label("Type into selected Chrome field")
                        .on_press(type_text),
                ),
        )
        .child(keys)
}

/// Leave room for the owner-only address, type and keyboard controls at compact sizes.
fn private_preview_width(frame: &Image, window_height: f32) -> Option<f32> {
    let (width, height) = frame.pixels().size();
    if height == 0 || width < height {
        // Keep tall captures readable in the existing scroll area.
        return None;
    }
    // Reserve the final keyboard row and the workspace's bottom inset,
    // not just its nominal screen rectangle.
    let chrome = if window_height < 600.0 { 302.0 } else { 286.0 };
    let available_height = (window_height - chrome).max(160.0);
    Some(available_height * width as f32 / height as f32)
}

fn preview(frame: &Image, interactive: bool, t: Theme) -> El {
    let image = el()
        .key("browser-preview")
        .instant_changes()
        .transition_motion(Anim::INSTANT, Anim::INSTANT)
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
    let mut bar = row().w_full().flex_wrap().items_center().gap(6.0);
    if s.computer.control_pending {
        bar = bar.child(label("Updating browser control…", LABEL, t.ink));
    } else if private {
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
                    .radius(t.radius.md)
                    .disabled(s.computer.posting)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        request(s, Some(("resume", json!({}))));
                        tx.instant();
                    }),
            );
    } else if let Some(id) = selected {
        for (title, interactive) in [("Take over", true), ("Pause in Chrome", false)] {
            let tab = id.to_owned();
            bar = bar.child(
                button(title, t, interactive)
                    .h(28.0)
                    .disabled(s.computer.posting)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        request(
                            s,
                            Some(("takeover", json!({"tab":tab,"interactive":interactive}))),
                        );
                        tx.instant();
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
                .h(28.0)
                .disabled(s.busy)
                .on_press(|s: &mut State| s.session_action("stop", None)),
        );
    }
    bar
}

fn captures(s: &State, t: Theme) -> El {
    let mut list = col()
        .key("browser-captures")
        .instant_changes()
        .transition_motion(Anim::INSTANT, Anim::INSTANT)
        .w_full()
        .gap(8.0);
    let mut seen = std::collections::HashSet::new();
    for frame in s
        .snapshot
        .transcript
        .iter()
        .rev()
        .flat_map(|turn| turn.browser_frames.iter().rev())
    {
        let id = string(frame, "frame_id").to_owned();
        if !valid_frame(&id) || !seen.insert(id.clone()) {
            continue;
        }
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
                        catalog_ghost_icon("Close capture", "Close capture", "x", t)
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
                    .child(catalog_icon("image", t.icon.md, t.secondary))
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

fn valid_frame(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn latest_capture(s: &State) -> Option<&Value> {
    let doc = s.doc(VIEW);
    if s.page != Page::Chat
        || s.session.is_empty()
        || doc["private"] == true
        || doc["handoff_open"] == true
    {
        return None;
    }
    s.snapshot
        .transcript
        .iter()
        .rev()
        .flat_map(|turn| turn.browser_frames.iter().rev())
        .find(|frame| valid_frame(string(frame, "frame_id")))
}

fn load_inline_capture(s: &mut State, id: &str) {
    let (Some(api), Some(handle)) = (s.api.clone(), s.handle.clone()) else {
        return;
    };
    if latest_capture(s).map(|frame| string(frame, "frame_id")) != Some(id)
        || s.computer
            .inline_capture
            .as_ref()
            .is_some_and(|frame| frame.0 == id)
    {
        return;
    }
    let id = id.to_owned();
    let session = s.session.clone();
    let generation = s.computer.generation;
    s.computer.inline_capture = Some((id.clone(), InlineCapture::Loading));
    tokio::spawn(async move {
        let frame = image(&api, &format!("browser/frames/{id}")).await;
        handle.update(move |s, _| settle_inline_capture(s, &session, generation, id, frame));
    });
}

fn settle_inline_capture(
    s: &mut State,
    session: &str,
    generation: u64,
    id: String,
    frame: Option<Image>,
) {
    if s.computer.generation != generation
        || s.session != session
        || !s
            .computer
            .inline_capture
            .as_ref()
            .is_some_and(|(pending, state)| {
                pending == &id && matches!(state, InlineCapture::Loading)
            })
    {
        return;
    }
    s.computer.inline_capture =
        if latest_capture(s).map(|frame| string(frame, "frame_id")) == Some(id.as_str()) {
            Some((
                id,
                frame.map_or(InlineCapture::Unavailable, InlineCapture::Ready),
            ))
        } else {
            // The card may remount after a private pause. Do not leave a stale Loading marker
            // (or a returned image) that would suppress a fresh request on that mount.
            None
        };
}

/// Render a session-owned archived capture. Live/private tabs remain on the browser surface.
pub fn chat_preview(s: &State, t: Theme) -> Option<El> {
    let frame = latest_capture(s)?;
    let id = string(frame, "frame_id");
    let title = string(frame, "title");
    let title = if title.is_empty() {
        "Browser capture"
    } else {
        title
    };
    let capture = s
        .computer
        .inline_capture
        .as_ref()
        .filter(|saved| saved.0 == id);
    let open = id.to_owned();
    let load = id.to_owned();
    let mut panel = card(t)
        .key(format!("inline-browser-capture-{id}"))
        .instant_changes()
        .transition_motion(Anim::INSTANT, Anim::INSTANT)
        .max_w(400.0)
        .padding(10.0)
        .gap(6.0)
        .on_mount(move |s: &mut State, tx: &mut Tx| {
            load_inline_capture(s, &load);
            tx.live_only();
        })
        .child(
            row()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(icon(BROWSER, t.secondary))
                .child(
                    label(title, ROW_TITLE, t.ink)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate_fade(),
                )
                .child(
                    crate::theme::catalog_ghost_icon(
                        "open-inline-browser",
                        "Open browser capture",
                        "maximize-2",
                        t,
                    )
                    .on_press(move |s: &mut State| {
                        if latest_capture(s).map(|frame| string(frame, "frame_id"))
                            == Some(open.as_str())
                        {
                            s.navigate(Page::Browser);
                            open_capture(s, &open);
                        }
                    }),
                ),
        );
    if let Some((_, InlineCapture::Ready(pixels))) = capture {
        panel = panel.child(
            el().w_full()
                .aspect_ratio(16.0 / 9.0)
                .max_h(204.0)
                .radius(t.radius.sm)
                .clip_rounded(t.radius.sm)
                .pixels_fit(pixels.pixels(), rune::SurfaceFit::Fit)
                .role("image")
                .label("Browser capture"),
        );
    } else if let Some((_, InlineCapture::Unavailable)) = capture {
        let retry = id.to_owned();
        panel = panel.child(
            row()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(
                    label("Capture couldn’t load.", META, t.secondary)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(inline("Retry", t).on_press(move |s: &mut State| {
                    if latest_capture(s).map(|frame| string(frame, "frame_id"))
                        == Some(retry.as_str())
                    {
                        s.computer.inline_capture = None;
                        load_inline_capture(s, &retry);
                    }
                })),
        );
    }
    Some(panel)
}

fn tab_title(tab: &Value, include_host: bool) -> String {
    let title = string(tab, "title");
    let host = string(tab, "host");
    match (title.is_empty(), host.is_empty(), include_host) {
        (true, true, _) => "Browser tab".into(),
        (true, false, _) => host.to_owned(),
        (false, false, true) => format!("{title} ({host})"),
        _ => title.to_owned(),
    }
}

fn select_tab(s: &mut State, tx: &mut Tx, id: &str) {
    let doc = s.doc(VIEW);
    if s.computer.posting
        || s.computer.control_pending
        || doc["private"] == true
        || target(doc, Some(id)) != Some(id)
        || s.computer.selected.as_deref() == Some(id) && s.computer.archived.is_none()
    {
        return;
    }
    s.computer.selected = Some(id.to_owned());
    s.computer.frame = None;
    tx.scroll_into_view(format!("tab-{id}"));
    refresh(s);
}

fn tab_strip(s: &State, doc: &Value, id: &str, available: f32, t: Theme) -> El {
    let private = doc["private"] == true;
    let mut seen = std::collections::HashSet::new();
    let tabs: Vec<_> = items(&doc["tabs"])
        .iter()
        .filter(|tab| {
            let key = string(tab, "id");
            valid_tab(key) && (!private || key == id) && seen.insert(key)
        })
        .collect();
    if tabs.len() == 1 || private {
        let tab = tabs.first().copied().unwrap_or(&Value::Null);
        let title = tab_title(tab, false);
        return row()
            .key("browser-tabs")
            .w_full()
            .h(32.0)
            .items_center()
            .gap(8.0)
            .child(icon(BROWSER, t.secondary))
            .child(
                label(&title, LABEL, t.ink)
                    .min_w(0.0)
                    .grow(1.0)
                    .truncate_fade()
                    .help_when_truncated(title.clone()),
            );
    }
    let selected = tabs.iter().position(|tab| string(tab, "id") == id);
    let mut strip = row().gap(4.0).items_center();
    for tab in &tabs {
        let key = string(tab, "id").to_owned();
        let title = tab_title(tab, false);
        let name = tab_title(tab, true);
        let active = key == id;
        let focus_key = format!("tab-{key}");
        let button = inline(&title, t)
            .key(focus_key.clone())
            .label(name.clone())
            .w(144.0)
            .h(28.0)
            .shrink_by(0.0)
            .help(name)
            .press_on_return()
            .fill(if active {
                t.selected
            } else {
                rune::Color::TRANSPARENT
            })
            .a11y_selected(active)
            .disabled(s.computer.posting)
            .on_focus_change(move |_: &mut State, focused, tx| {
                if focused {
                    tx.scroll_into_view(focus_key.clone());
                }
            })
            .on_press(move |s: &mut State, tx: &mut Tx| select_tab(s, tx, &key));
        strip = strip.child(button);
    }
    let mut out = row()
        .key("browser-tabs")
        .w_full()
        .h(32.0)
        .items_center()
        .gap(4.0)
        .child(
            row()
                .key("browser-tab-strip")
                .grow(1.0)
                .min_w(0.0)
                .h(32.0)
                .scroll_x()
                .scroll_x_wheel(true)
                .scroll_edge_fade(9.0)
                .child(strip),
        );
    if tabs.len() as f32 * 148.0 - 4.0 <= available {
        return out;
    }
    for (key, title, glyph, adjacent) in [
        (
            "browser-tab-prev",
            "Previous tab",
            "chevron-left",
            selected.and_then(|i| i.checked_sub(1)),
        ),
        (
            "browser-tab-next",
            "Next tab",
            "chevron-right",
            selected.and_then(|i| tabs.get(i + 1).map(|_| i + 1)),
        ),
    ] {
        let adjacent = adjacent.map(|i| string(tabs[i], "id").to_owned());
        let disabled = adjacent.is_none() || s.computer.posting;
        let mut control_theme = t;
        if disabled {
            control_theme.secondary = t.disabled_ink;
        }
        out = out.child(
            catalog_ghost_icon(key, title, glyph, control_theme)
                .disabled(disabled)
                .press_on_return()
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if let Some(id) = &adjacent {
                        select_tab(s, tx, id);
                    }
                }),
        );
    }
    out
}

pub fn view(s: &State, t: Theme, cx: &mut Cx<State>) -> El {
    let doc = s.doc(VIEW);
    let flow = &s.computer;
    let private = doc["private"] == true;
    // Never retain departing preview surfaces or their metadata during a handoff.
    let selected = (!flow.control_pending)
        .then(|| target(doc, flow.selected.as_deref()))
        .flatten();
    let width = if private && cx.window_size().0 >= 1020.0 {
        920.0
    } else {
        720.0
    };
    let mut body = col()
        .w_full()
        .max_w(width)
        .pt(WORKSPACE_TOP)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    crate::theme::catalog_ghost_icon(
                        "browser-back",
                        "Back to chat",
                        "chevron-left",
                        t,
                    )
                    .press_on_return()
                    .on_press(|s: &mut State| s.navigate(Page::Chat)),
                )
                .child(reveal_without_exit(
                    label("Browser", TITLE, t.ink).key("browser-title"),
                    t,
                ))
                .child(space())
                .child(
                    crate::theme::catalog_ghost_icon(
                        "refresh-browser",
                        if flow.loading {
                            "Refreshing browser"
                        } else {
                            "Refresh browser"
                        },
                        "refresh-cw",
                        if flow.posting || flow.loading {
                            Theme {
                                secondary: t.disabled_ink,
                                ..t
                            }
                        } else {
                            t
                        },
                    )
                    .press_on_return()
                    .disabled(flow.posting || flow.loading)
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
    let mut panel = card(t)
        .key("browser-view-panel")
        .instant_changes()
        .transition_motion(Anim::INSTANT, Anim::INSTANT)
        .radius(t.radius.md)
        .padding(10.0)
        .gap(8.0);

    if private {
        body = body.child(
            row()
                .key("browser-control")
                .instant_changes()
                .transition_motion(Anim::INSTANT, Anim::INSTANT)
                .w_full()
                .justify_center()
                .child(
                    crate::theme::glass(toolbar(s, t, selected), t, t.radius.md)
                        .key("browser-control-pill")
                        .max_w(328.0)
                        .padding(4.0)
                        .px(8.0),
                ),
        );
    } else if s.snapshot.run_active && selected.is_some() && flow.archived.is_none() {
        body = body.child(
            row()
                .key("browser-agent-control")
                .transition_motion(Anim::INSTANT, Anim::INSTANT)
                .items_center()
                .gap(7.0)
                .child(dot(t.primary, 5.0))
                .child(label("Working in browser", LABEL, t.ink)),
        );
    }
    if flow.archived.is_none()
        && let Some(error) = flow.error
    {
        panel = panel.child(
            paragraph(error, t.error)
                .key("browser-preview-error")
                .wrap_anywhere(),
        );
    }
    if let Some(id) = selected {
        panel = panel.child(tab_strip(
            s,
            doc,
            id,
            (cx.window_size().0 - 128.0).min(width - 22.0),
            t,
        ));
        if !private && flow.archived.is_none() {
            panel = panel.child(toolbar(s, t, selected));
        }
        if flow.archived.is_some() {
            panel = panel.child(inline("Return to preview", t).on_press(refresh));
        } else if let Some(frame) = &flow.frame {
            let image = preview(frame, private && !flow.loading, t);
            panel = panel.child(
                if private && let Some(max_width) = private_preview_width(frame, cx.window_size().1)
                {
                    // Only constrain width: Rune derives the height from the image aspect ratio.
                    // Do not letterbox or crop; click coordinates are normalized to this rect.
                    row()
                        .w_full()
                        .justify_center()
                        .child(image.max_w(max_width))
                } else {
                    image
                },
            );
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
    } else if flow.control_pending {
        if !private {
            panel = panel.child(paragraph("Updating browser control…", t.secondary));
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
            "Browser is offline. Reconnect the Chrome extension, then refresh."
        } else {
            "Open a tab in Chrome, then refresh."
        };
        panel = panel.child(
            row()
                .items_center()
                .gap(8.0)
                .child(catalog_icon("lock", t.icon.md, t.secondary))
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
    if !private
        && !flow.control_pending
        && flow.archived.is_none()
        && selected.is_none()
        && s.snapshot.run_active
    {
        panel = panel.child(toolbar(s, t, selected));
    }
    if !(private && flow.control_pending) {
        body = body.child(panel);
    }
    if !private
        && !flow.control_pending
        && doc["handoff_open"] != true
        && s.snapshot.transcript.iter().any(|turn| {
            turn.browser_frames
                .iter()
                .any(|frame| valid_frame(string(frame, "frame_id")))
        })
    {
        body = body
            .child(label("Captures from this chat", CARD_HEAD, t.ink))
            .child(captures(s, t));
    }
    crate::scroll_workspace(body).transition_motion(Anim::INSTANT, Anim::INSTANT)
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
    chat_sample(s, INTERVIEW_PROMPT);
    s.snapshot.pending_approvals.push(json!({
        "approval_id":"open-keynote", "tool":"open_app", "args":{"app":"Keynote"},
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

const PREVIEW_CAPTURE_ID: &str = "0123456789abcdef0123456789abcdef";

fn fixture_browser_image() -> Image {
    let cache = ImageCache::new(Arc::new(|| {}));
    let image =
        cache.load(include_bytes!("../assets/fixtures/presentation-preview.jpg").as_slice());
    let _ = image.wait();
    image
}

pub fn preview_computer_use(s: &mut State) {
    chat_sample(s, INTERVIEW_PROMPT);
    s.snapshot.transcript.push(
        serde_json::from_value(json!({
            "role":"assistant", "message_id":"presentation-preview", "seq":2, "text":"",
            "browser_frames":[{"frame_id":PREVIEW_CAPTURE_ID,"title":"Presentation preview"}]
        }))
        .expect("browser capture preview"),
    );
    s.computer.inline_capture = Some((
        PREVIEW_CAPTURE_ID.into(),
        InlineCapture::Ready(fixture_browser_image()),
    ));
}

pub fn preview_active_desktop_control(s: &mut State) {
    browser_sample(s, false, true);
    s.computer.frame = Some(fixture_browser_image());
    s.computer.loading = false;
}

pub fn preview_user_takeover(s: &mut State) {
    browser_sample(s, true, true);
    s.computer.frame = Some(fixture_browser_image());
    s.computer.loading = false;
}

pub fn preview_presentation_ready(s: &mut State) {
    chat_sample(s, INTERVIEW_PROMPT);
    crate::artifacts::fixture_image(
        s,
        "Interview/Design Engineering Interview.pdf",
        include_bytes!("../assets/fixtures/presentation-ready.jpg"),
    );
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
    fn inline_capture_is_never_rendered_during_takeover_or_outside_its_chat() {
        let mut s = State::default();
        preview_computer_use(&mut s);
        assert_eq!(
            latest_capture(&s).map(|frame| string(frame, "frame_id")),
            Some(PREVIEW_CAPTURE_ID)
        );
        s.docs.insert(VIEW, json!({"private":true}));
        assert!(latest_capture(&s).is_none());
        s.docs.insert(VIEW, json!({"handoff_open":true}));
        assert!(latest_capture(&s).is_none());
        s.docs.remove(VIEW);
        s.snapshot.transcript.clear();
        assert!(latest_capture(&s).is_none());
        assert!(s.computer.inline_capture.is_some());
        navigate(&mut s);
        assert!(s.computer.inline_capture.is_none());
    }

    #[test]
    fn capture_results_clear_pending_on_private_transition_and_offer_retry_after_failure() {
        let mut s = State::default();
        preview_computer_use(&mut s);
        let session = s.session.clone();
        let generation = s.computer.generation;
        s.computer.inline_capture = Some((PREVIEW_CAPTURE_ID.into(), InlineCapture::Loading));
        s.docs.insert(VIEW, json!({"private":true}));
        settle_inline_capture(
            &mut s,
            &session,
            generation,
            PREVIEW_CAPTURE_ID.into(),
            None,
        );
        assert!(s.computer.inline_capture.is_none());
        s.docs.remove(VIEW);
        s.computer.inline_capture = Some((PREVIEW_CAPTURE_ID.into(), InlineCapture::Loading));
        settle_inline_capture(
            &mut s,
            &session,
            generation,
            PREVIEW_CAPTURE_ID.into(),
            None,
        );
        assert!(matches!(
            s.computer.inline_capture,
            Some((_, InlineCapture::Unavailable))
        ));
        navigate(&mut s);
        settle_inline_capture(
            &mut s,
            &session,
            generation,
            PREVIEW_CAPTURE_ID.into(),
            Some(fixture_browser_image()),
        );
        assert!(s.computer.inline_capture.is_none());
    }

    #[test]
    fn desktop_tab_overflow_is_one_row_and_keeps_the_active_target_reachable() {
        for size in [(720.0, 510.0), (1120.0, 780.0)] {
            for reduced in [true, false] {
                let mut rt = crate::app()
                    .init(|| {
                        let mut s = State::default();
                        preview_active_desktop_control(&mut s);
                        let tabs = s.docs.get_mut(VIEW).unwrap()["tabs"].as_array_mut().unwrap();
                        for i in 2..=32 {
                            tabs.push(json!({"id":format!("audit-{i}"),
                                "title":format!("Research tab {i}: Aleksandra Wiśniewska-Kowalczyk · 東京研究チーム · Quarterly launch"),
                                "host":"international-research.northwind.example.com"}));
                        }
                        // Invalid and duplicate backend IDs must not create conflicting targets.
                        tabs.push(json!({"id":"../invalid", "title":"Invalid"}));
                        tabs.push(json!({"id":"audit-2", "title":"Duplicate"}));
                        s
                    })
                    .headless_runtime(size, rune::Env::default());
                rt.set_system_reduced_motion(reduced);
                rt.frame(0.0);
                let ([x, y, w, h], _) = rt.presented("browser-tabs").unwrap();
                let ([_, control_y, _, control_h], _) = rt.presented("Take over").unwrap();
                assert!(
                    h <= 34.0 && control_y + control_h < size.1,
                    "tab row displaced controls"
                );
                assert!(x >= 0.0 && x + w <= size.0 && y >= 0.0);
                assert!(rt.duplicate_keys().is_empty());
                assert!(rt.find("tab-../invalid").is_none());
                assert!(rt.presented("browser-preview").unwrap().0[1] < 200.0);
                rt.click("browser-tab-next");
                assert_eq!(rt.state.computer.selected.as_deref(), Some("audit-2"));
                rt.frame(0.0);
                for _ in 0..30 {
                    rt.click("browser-tab-next");
                    rt.frame(1.0 / 60.0);
                }
                assert_eq!(rt.state.computer.selected.as_deref(), Some("audit-32"));
                for _ in 0..90 {
                    rt.frame(1.0 / 60.0);
                }
                let ([left, _, width, _], _) = rt.presented("tab-audit-32").unwrap();
                let ([strip_left, _, strip_width, _], _) =
                    rt.presented("browser-tab-strip").unwrap();
                assert!(
                    left >= strip_left - 1.0 && left + width <= strip_left + strip_width + 1.0,
                    "active tab not fully visible: {left} {width} vs {strip_left} {strip_width}"
                );
                rt.click("browser-tab-prev");
                assert_eq!(rt.state.computer.selected.as_deref(), Some("audit-31"));

                // The private handoff must remove sibling titles immediately, even when animated.
                rt.update(|s, tx| {
                    s.docs.get_mut(VIEW).unwrap()["private"] = json!(true);
                    s.docs.get_mut(VIEW).unwrap()["interactive"] = json!(true);
                    s.docs.get_mut(VIEW).unwrap()["takeover_tab"] = json!("audit-31");
                    tx.animated();
                });
                rt.frame(1.0 / 60.0);
                assert!(rt.presented("browser-tab-strip").is_none());
                assert!(rt.find("browser-tab-next").is_none());
                assert!(rt.find("tab-audit-32").is_none());
                assert!(rt.find("Resume").is_some());
            }
        }
    }

    #[test]
    fn compact_browser_shows_only_the_actions_for_its_current_control_mode() {
        for private in [false, true] {
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    browser_sample(&mut s, private, true);
                    let cache = ImageCache::new(Arc::new(|| {}));
                    s.computer.frame = Some(cache.rgba(4, 16, vec![255_u8; 4 * 16 * 4]));
                    s.computer.loading = false;
                    s
                })
                .headless_runtime((720.0, 510.0), rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            assert!(rt.find("browser-preview").is_some());
            let required = if private {
                ["Resume", "browser-control-status", "stop-browser-run"]
            } else {
                ["Take over", "Pause in Chrome", "stop-browser-run"]
            };
            for key in required {
                let ([_, y, _, height], _) = rt.presented(key).expect(key);
                assert!(y >= 0.0 && y + height < 510.0, "{key} is clipped");
            }
            let hidden = if private { "Take over" } else { "Resume" };
            assert!(rt.find(hidden).is_none());
        }
    }

    #[test]
    fn landscape_takeover_keeps_keyboard_controls_reachable_without_distorting_click_target() {
        for size in [(720.0, 510.0), (1120.0, 780.0)] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview_user_takeover(&mut s);
                    s
                })
                .headless_runtime(size, rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            let ([_, _, w, h], _) = rt.presented("browser-preview").unwrap();
            let (image_w, image_h) = rt.state.computer.frame.as_ref().unwrap().pixels().size();
            assert!((w / h - image_w as f32 / image_h as f32).abs() < 0.02);
            for key in [
                URL,
                TEXT,
                "Tab",
                "Enter",
                "Escape",
                "Backspace",
                "Go",
                "Type",
            ] {
                let ([x, y, width, height], _) = rt.presented(key).expect(key);
                assert!(y >= 0.0 && y + height <= size.1, "{key} is clipped");
                assert!(
                    x >= 0.0 && x + width <= size.0,
                    "{key} is outside the window"
                );
            }
        }
    }

    #[test]
    fn handoff_never_retains_private_preview_during_animated_commit() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_user_takeover(&mut s);
                s
            })
            .headless_runtime((900.0, 650.0), rune::Env::default());
        rt.set_system_reduced_motion(false);
        rt.frame(0.0);
        assert!(rt.presented("browser-preview").is_some());
        assert!(rt.find("browser-control-status").is_some());
        rt.update(|s, tx| {
            // Leave a stale image in memory so the view itself is what protects it.
            s.computer.control_pending = true;
            tx.animated();
        });
        rt.frame(0.016);
        assert!(rt.presented("browser-preview").is_none());
        assert!(rt.find("browser-control-status").is_none());
        assert!(rt.find("Resume").is_none());
        rt.update(|s, tx| {
            s.computer.control_pending = false;
            s.docs.get_mut(VIEW).unwrap()["handoff_open"] = json!(true);
            tx.animated();
        });
        rt.frame(0.032);
        assert!(rt.presented("browser-preview").is_none());
        assert!(rt.find("Resume").is_some());
    }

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
