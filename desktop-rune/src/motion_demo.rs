//! Offline, deterministic recording of the native Rune review flow.
//!
//! The server events are fixture-only. User review gestures go through Rune's actual
//! pointer queue, then each frame is painted from the same runtime at a fixed time step.

use std::{
    error::Error,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::Path,
};

use rune::{Env, Key, KeyEvent, Mods, RendererKind, Runtime, render::cpu_boot};
use serde_json::{Value, json};

use crate::{app, chat, handle_global_key, home, paint_cpu_frame, state::State};

const VIEW_SIZE: (u32, u32) = (1120, 680);
const CROP: (u32, u32, u32, u32) = (298, 18, 750, 632);
const FPS: u32 = 24;
const FRAMES: u32 = 222;

const STAGES: [(u32, &str); 5] = [
    (0, "working"),
    (30, "evidence"),
    (66, "awaiting-approval"),
    (146, "executing"),
    (182, "receipt"),
];

const SEND: &str = "email-send-fixture-send";
const CLICKS: [(u32, &str); 2] = [
    (120, "review-row-fixture-calendar"),
    (137, "decision-confirm-fixture-calendar"),
];

fn center(runtime: &Runtime<State>, key: &str) -> io::Result<(f32, f32)> {
    let ([x, y, w, h], _) = runtime
        .presented(key)
        .filter(|([_, _, w, h], _)| *w > 0.0 && *h > 0.0)
        .ok_or_else(|| io::Error::other(format!("Missing native demo action: {key}")))?;
    Ok((x + w / 2.0, y + h / 2.0))
}

fn click(runtime: &mut Runtime<State>, key: &str) -> io::Result<()> {
    let (x, y) = center(runtime, key)?;
    // Runtime::click settles the scene before every click; queue physical input instead
    // so that the renderer owns every intermediate animation frame.
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    Ok(())
}

pub fn capture(path: &Path) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(path)?;
    let (crop_x, crop_y, crop_w, crop_h) = CROP;
    let (view_w, view_h) = VIEW_SIZE;
    let mut runtime = app()
        .init(|| {
            let mut state = State::default();
            chat::preview_review(&mut state, "working");
            state
        })
        .headless_runtime((view_w as f32, view_h as f32), Env::default());
    runtime.set_renderer_kind(RendererKind::Cpu);
    cpu_boot::attach_text(runtime.paint_buffers_mut().atlas);

    let mut output = BufWriter::new(File::create(path.join("frames.rgba"))?);
    let mut timeline: Vec<Value> = Vec::new();
    let mut poses: Vec<Value> = Vec::new();
    for frame in 0..FRAMES {
        if let Some((_, stage)) = STAGES.iter().find(|(at, _)| *at == frame) {
            if frame > 0 {
                runtime.update(|state, tx| {
                    chat::preview_transition(state, stage);
                    tx.animated();
                });
            }
            timeline.push(json!({"frame":frame, "state":stage}));
        }
        if frame == 91 {
            let (x, y) = center(&runtime, SEND)?;
            runtime.pointer_move(x, y);
            runtime.pointer_down(x, y);
            timeline.push(json!({"frame":frame, "pointer_down":SEND}));
        } else if frame == 93 {
            let (x, y) = center(&runtime, SEND)?;
            runtime.pointer_up(x, y);
            timeline.push(json!({"frame":frame, "pointer_up":SEND}));
        }
        if let Some((_, key)) = CLICKS.iter().find(|(at, _)| *at == frame) {
            click(&mut runtime, key)?;
            timeline.push(json!({"frame":frame, "pointer":key}));
        }

        runtime.frame(1.0 / f64::from(FPS));
        if STAGES
            .iter()
            .any(|(at, _)| (*at..*at + 10).contains(&frame))
        {
            let observed: Vec<Value> = [
                "review-lane",
                "review-stage-approval",
                "review-stage-executing",
                "review-stage-receipt",
            ]
            .iter()
            .filter_map(|key| {
                let (rect, opacity) = runtime.presented(key)?;
                Some(json!({"key":key, "rect":rect, "opacity":opacity}))
            })
            .collect();
            if !observed.is_empty() {
                poses.push(json!({"frame":frame, "elements":observed}));
            }
        }
        let image = paint_cpu_frame(&mut runtime, VIEW_SIZE).map_err(io::Error::other)?;
        let width = view_w as usize;
        for row in crop_y..crop_y + crop_h {
            let start = (row as usize * width + crop_x as usize) * 4;
            let stop = start + crop_w as usize * 4;
            output.write_all(&image[start..stop])?;
        }
    }
    output.flush()?;
    fs::write(
        path.join("capture.json"),
        serde_json::to_vec_pretty(&json!({
            "pixel_format":"rgba",
            "width":crop_w,
            "height":crop_h,
            "viewport":VIEW_SIZE,
            "crop":CROP,
            "fps":FPS,
            "frames":FRAMES,
            "timeline":timeline,
            "poses":poses,
            "source":"Single Rune CPU runtime; local Northwind fixture, no network",
        }))?,
    )?;
    Ok(())
}

/// A separate real input walkthrough: compact Home review/back, and Settings.
pub fn capture_app(path: &Path) -> Result<(), Box<dyn Error>> {
    const SIZE: (u32, u32) = (720, 510);
    const COUNT: u32 = 256;
    fs::create_dir_all(path)?;
    let mut runtime = app()
        .on_key_capture(handle_global_key)
        .init(|| {
            let mut state = State::default();
            home::preview(&mut state);
            state
        })
        .headless_runtime((SIZE.0 as f32, SIZE.1 as f32), Env::default());
    runtime.set_renderer_kind(RendererKind::Cpu);
    cpu_boot::attach_text(runtime.paint_buffers_mut().atlas);

    let mut output = BufWriter::new(File::create(path.join("frames.rgba"))?);
    let mut timeline = Vec::new();
    let mut poses = Vec::new();
    for frame in 0..COUNT {
        let event = match frame {
            22 => {
                click(&mut runtime, "queue-approval:launch-decisions")?;
                Some("Select a pending change from Home")
            }
            52 => {
                click(&mut runtime, "review-back")?;
                Some("Back to Home")
            }
            77 => {
                click(&mut runtime, "Settings")?;
                Some("Open Settings")
            }
            119 => {
                click(&mut runtime, "Appearance")?;
                Some("Open Appearance")
            }
            145 => {
                click(&mut runtime, "General")?;
                Some("Open General settings")
            }
            170 => {
                click(&mut runtime, "Appearance")?;
                Some("Return to Appearance")
            }
            193 => {
                click(&mut runtime, "Permissions")?;
                Some("Open Permissions")
            }
            215 => {
                click(&mut runtime, "permissions-computers")?;
                Some("Open paired computers")
            }
            237 => {
                runtime.key(KeyEvent {
                    key: Key::Enter,
                    mods: Mods::default(),
                });
                Some("Keyboard activates the focused Back icon")
            }
            _ => None,
        };
        if let Some(event) = event {
            timeline.push(json!({"frame":frame,"event":event}));
        }
        runtime.frame(1.0 / f64::from(FPS));
        for (at, key) in [
            (24, "review-back"),
            (54, "home-queue"),
            (79, "general-tab"),
            (123, "appearance-tab"),
            (149, "general-tab"),
            (174, "appearance-tab"),
            (218, "settings-subsection-back"),
            (241, "permissions-computers"),
        ] {
            if frame == at && runtime.find(key).is_none() {
                return Err(io::Error::other(format!(
                    "Missing app motion checkpoint {key} at frame {at}"
                ))
                .into());
            }
        }
        if [22, 52, 77, 119, 145, 170]
            .iter()
            .any(|at| (*at..*at + 8).contains(&frame))
        {
            for key in ["home-right", "appearance-tab", "general-tab"] {
                if let Some((rect, opacity)) = runtime.presented(key) {
                    poses.push(json!({"frame":frame,"key":key,"rect":rect,"opacity":opacity}));
                }
            }
        }
        let pixels = paint_cpu_frame(&mut runtime, SIZE).map_err(io::Error::other)?;
        output.write_all(&pixels)?;
    }
    output.flush()?;
    fs::write(
        path.join("capture.json"),
        serde_json::to_vec_pretty(&json!({
            "pixel_format":"rgba",
            "width":SIZE.0,
            "height":SIZE.1,
            "fps":FPS,
            "frames":COUNT,
            "timeline":timeline,
            "poses":poses,
            "source":"Single Rune CPU runtime; real pointer and keyboard input to local fixtures, no network"
        }))?,
    )?;
    Ok(())
}

/// Real native gallery capture. Search queries are local sample input and the
/// animation controls are clicked through Rune's pointer queue.
pub fn capture_icons(path: &Path) -> Result<(), Box<dyn Error>> {
    const SIZE: (u32, u32) = (960, 600);
    const FRAMES: u32 = 528;
    fs::create_dir_all(path)?;
    let mut rt = app()
        .init(|| {
            let mut state = State::default();
            crate::icon_gallery::preview(&mut state);
            state
        })
        .headless_runtime((SIZE.0 as f32, SIZE.1 as f32), Env::default());
    rt.set_renderer_kind(RendererKind::Cpu);
    cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
    let mut output = BufWriter::new(File::create(path.join("frames.rgba"))?);
    let mut timeline = Vec::new();
    for frame in 0..FRAMES {
        let event = match frame {
            33 => {
                click(&mut rt, "gallery-icon-speed")?;
                Some("Replay Send at half speed")
            }
            150 | 240 | 330 => {
                let input = match frame {
                    150 => "search",
                    240 => "bell",
                    _ => "settings",
                };
                rt.update(move |s, _| {
                    s.fields.insert(
                        crate::icon_gallery::SEARCH.into(),
                        rune::TextEdit::new(input),
                    );
                });
                Some(input)
            }
            163 => {
                click(&mut rt, "gallery-icon-search")?;
                Some("Select Search")
            }
            253 => {
                click(&mut rt, "gallery-icon-bell")?;
                Some("Select Bell")
            }
            343 => {
                click(&mut rt, "gallery-icon-settings")?;
                Some("Select Settings")
            }
            418 => {
                rt.update(|s, _| {
                    *s = State::default();
                    chat::preview(s);
                    s.draft = rune::TextEdit::new("Can you pull up my notes for tomorrow?");
                });
                Some("Production chat composer")
            }
            472 => {
                rt.update(|s, _| {
                    *s = State::default();
                    chat::preview_review(s, "awaiting-approval");
                });
                Some("Production email review")
            }
            _ => None,
        };
        if let Some(event) = event {
            timeline.push(json!({"frame":frame,"event":event}));
        }
        rt.frame(1. / f64::from(FPS));
        output.write_all(&paint_cpu_frame(&mut rt, SIZE)?)?;
    }
    output.flush()?;
    fs::write(
        path.join("capture.json"),
        serde_json::to_vec_pretty(&json!({
            "width": SIZE.0, "height": SIZE.1, "fps": FPS, "frames": FRAMES,
            "timeline": timeline, "source": "Native Rune CPU runtime, local gallery and app fixtures"
        }))?,
    )?;
    Ok(())
}

/// Native setup playback with local sign-in receipts. The demo never opens
/// a browser, contacts a provider, or types a real key.
pub fn capture_setup(path: &Path) -> Result<(), Box<dyn Error>> {
    const SIZE: (u32, u32) = (840, 540);
    const FRAMES: u32 = 408;
    fs::create_dir_all(path)?;
    let mut rt = app()
        .init(|| {
            let mut state = State::default();
            crate::onboarding::preview(&mut state, "welcome");
            state.snapshot = Default::default();
            state
        })
        .headless_runtime((SIZE.0 as f32, SIZE.1 as f32), Env::default());
    rt.set_renderer_kind(RendererKind::Cpu);
    cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
    let mut output = BufWriter::new(File::create(path.join("frames.rgba"))?);
    let mut timeline = Vec::new();
    for frame in 0..FRAMES {
        let event = match frame {
            48 => {
                click(&mut rt, "Use an API key")?;
                Some("Choose the API key route")
            }
            100 => {
                click(&mut rt, "choose-OPENAI_API_KEY")?;
                Some("Open the secure API key editor")
            }
            153 | 180 => {
                rt.key(KeyEvent {
                    key: Key::Escape,
                    mods: Mods::default(),
                });
                Some("Back with Escape")
            }
            226 | 285 | 345 => {
                let status = match frame {
                    226 => "waiting",
                    285 => "connecting",
                    _ => "connected",
                };
                rt.update(move |s, tx| {
                    let mut doc = s.doc("onboarding").clone();
                    doc["needs_onboarding"] = json!(status != "connected");
                    doc["chatgpt"] =
                        json!({"status": status, "url": "https://example.invalid/sign-in"});
                    s.apply_onboarding(doc, tx);
                });
                Some(status)
            }
            _ => None,
        };
        if let Some(event) = event {
            timeline.push(json!({"frame": frame, "event": event}));
        }
        rt.frame(1. / f64::from(FPS));
        output.write_all(&paint_cpu_frame(&mut rt, SIZE)?)?;
    }
    output.flush()?;
    fs::write(
        path.join("capture.json"),
        serde_json::to_vec_pretty(&json!({
            "width": SIZE.0, "height": SIZE.1, "fps": FPS, "frames": FRAMES,
            "timeline": timeline, "source": "Native Rune CPU runtime; isolated setup fixture"
        }))?,
    )?;
    Ok(())
}

/// Actual Rune views and controls, with private-free settings and a local
/// accepted-send fixture. The backend send itself is exercised in test_offline.
pub fn capture_settings_send(path: &Path) -> Result<(), Box<dyn Error>> {
    const SIZE: (u32, u32) = (960, 620);
    const FRAMES: u32 = 350;
    fs::create_dir_all(path)?;
    let mut rt = app()
        .init(|| {
            let mut s = State::default();
            crate::settings::preview_integrations(&mut s);
            s
        })
        .headless_runtime((SIZE.0 as f32, SIZE.1 as f32), Env::default());
    rt.set_renderer_kind(RendererKind::Cpu);
    cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
    let mut output = BufWriter::new(File::create(path.join("frames.rgba"))?);
    for frame in 0..FRAMES {
        match frame {
            48 => click(&mut rt, "select-COMPOSIO_API_KEY")?,
            88 => click(&mut rt, "Cancel")?,
            114 => click(&mut rt, "settings-subsection-back")?,
            132 => click(&mut rt, "Appearance")?,
            185 => {
                rt.update(|s, tx| {
                    s.docs.insert("routines", json!({"routines":[]}));
                    crate::navigate_ui(s, tx, crate::state::Page::Routines);
                });
            }
            215 => click(&mut rt, "New routine")?,
            226 => click(&mut rt, "routine-advanced")?,
            233 => click(&mut rt, "routine-advanced")?,
            245 => rt.update(|s, tx| {
                crate::navigate_ui(s, tx, crate::state::Page::Chat);
                s.snapshot = Default::default();
                s.draft = rune::TextEdit::new("Checking Bud");
            }),
            294 => rt.update(|s, tx| {
                s.draft = rune::TextEdit::default();
                s.snapshot.transcript = serde_json::from_value(json!([
                    {"role":"user","text":"Checking Bud"}
                ]))
                .expect("valid fixture transcript");
                s.show_accepted_send(tx);
            }),
            _ => (),
        }
        let rate = if (294..=325).contains(&frame) {
            96.0
        } else {
            f64::from(FPS)
        };
        rt.frame(1.0 / rate);
        output.write_all(&paint_cpu_frame(&mut rt, SIZE)?)?;
    }
    output.flush()?;
    Ok(())
}
