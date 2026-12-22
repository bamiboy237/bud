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

/// Record the real native carousel with offscreen Metal, no window or user interaction.
pub fn capture_backdrops(path: &Path) -> Result<(), Box<dyn Error>> {
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
    let size = if std::env::var_os("BUD_DEMO_WIDE").is_some() {
        (1120, 780)
    } else {
        (720, 510)
    };
    let dark = std::env::var_os("BUD_DEMO_LIGHT").is_none();
    let preset = std::env::var("BUD_DEMO_THEME").unwrap_or_else(|_| "studio".into());
    assert!(matches!(preset.as_str(), "studio" | "paper" | "stone"));
    let samples_only = std::env::var_os("BUD_DEMO_SAMPLES_ONLY").is_some();
    let reduced = std::env::var_os("BUD_DEMO_REDUCED").is_some();
    const FPS: u32 = 20;
    const HOLD: u32 = 30;
    const LAST: u32 = crate::backdrop::OPTIONS.len() as u32 + 1;
    const COUNT: u32 = HOLD * (LAST + 2);
    fs::create_dir_all(path)?;
    let gpu = Gpu::headless();
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let target = Offscreen::new(&gpu.device, size.0, size.1);
    let mut rt = app()
        .init(move || {
            let mut s = State::default();
            crate::settings::gate_preview(&mut s, "appearance", dark);
            s.docs.entry("settings").or_insert_with(|| json!({}))["appearance"]["theme"] =
                json!(preset);
            s
        })
        .headless_runtime((size.0 as f32, size.1 as f32), Env::default());
    rt.set_renderer_kind(RendererKind::Gpu);
    rt.set_system_reduced_motion(reduced);
    rt.frame(0.);
    let mut out = if samples_only {
        None
    } else {
        Some(BufWriter::new(File::create(path.join("frames.rgba"))?))
    };
    let mut timeline = Vec::new();
    for frame in 0..COUNT {
        let action = if frame == HOLD {
            Some("theme-next")
        } else if frame == HOLD * 2 {
            Some("theme-previous")
        } else if frame >= HOLD * 3 && frame <= HOLD * LAST && frame % HOLD == 0 {
            Some("backdrop-next")
        } else if frame == HOLD * (LAST + 1) {
            Some("backdrop-previous")
        } else {
            None
        };
        if let Some(key) = action {
            click(&mut rt, key)?;
            timeline.push(json!({"frame":frame,"action":key}));
        }
        if frame % HOLD == 4 {
            rt.pointer_move(380., 420.);
        }
        rt.frame(1.0 / f64::from(FPS));
        if samples_only && frame % HOLD != 12 {
            continue;
        }
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
        let rgba = target.read(&gpu.device);
        if let Some(out) = &mut out {
            out.write_all(&rgba)?;
        }
        if frame % HOLD == 12 {
            let selected = rt.state.doc("settings")["appearance"]["backdrop"]
                .as_str()
                .unwrap_or("plain");
            let image = path.join(format!("sample-{frame:03}-{selected}.png"));
            rune::render::write_png(&image, size.0, size.1, &rgba)?;
        }
    }
    if let Some(out) = &mut out {
        out.flush()?;
    }
    fs::write(
        path.join("capture.json"),
        serde_json::to_vec_pretty(
            &json!({"width":size.0,"height":size.1,"fps":FPS,"frames":COUNT,"timeline":timeline,"renderer":"Native GPU offscreen"}),
        )?,
    )?;
    Ok(())
}

/// Capture actual native shader study interactions. All state and voice samples are local fixtures.
pub fn capture_stitch(path: &Path) -> Result<(), Box<dyn Error>> {
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
    let size = (960, 600);
    let dark = std::env::var_os("BUD_DEMO_LIGHT").is_none();
    let reduced = std::env::var_os("BUD_DEMO_REDUCED").is_some();
    let still = std::env::var_os("BUD_DEMO_SAMPLES_ONLY").is_some();
    fs::create_dir_all(path)?;
    let gpu = Gpu::headless();
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let target = Offscreen::new(&gpu.device, size.0, size.1);
    let mut rt = app()
        .init(move || {
            let mut s = State::default();
            if dark {
                crate::gallery::preview_dark(&mut s)
            } else {
                crate::gallery::preview_light(&mut s)
            }
            s
        })
        .headless_runtime((size.0 as f32, size.1 as f32), Env::default());
    rt.set_renderer_kind(RendererKind::Gpu);
    rt.set_system_reduced_motion(reduced);
    rt.frame(0.);
    let mut out = if still {
        None
    } else {
        Some(BufWriter::new(File::create(path.join("frames.rgba"))?))
    };
    for frame in 0..240u32 {
        if frame > 0 && frame % 60 == 0 {
            click(&mut rt, "shader-next")?;
        }
        if frame % 60 == 6 {
            rt.pointer_move(480., 450.);
        }
        if !still && frame / 60 >= 2 {
            match frame % 60 {
                20 => click(&mut rt, "shader-state-0")?,
                40 => click(&mut rt, "shader-state-2")?,
                _ => {}
            }
        }
        rt.frame(1. / 20.);
        if still && frame % 60 != 12 {
            continue;
        }
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
        let rgba = target.read(&gpu.device);
        if let Some(out) = &mut out {
            out.write_all(&rgba)?;
        }
        if frame % 60 == 12 {
            rune::render::write_png(
                &path.join(format!(
                    "{}-{}.png",
                    frame / 60 + 1,
                    crate::backdrop::STUDIES[(frame / 60) as usize]
                        .0
                        .replace(' ', "-")
                )),
                size.0,
                size.1,
                &rgba,
            )?;
        }
    }
    if let Some(out) = &mut out {
        out.flush()?
    }
    Ok(())
}

/// Native interaction record for the Settings icon pass. Connection states are
/// isolated local samples; no actual tool source or account is altered.
pub fn capture_settings_icons(path: &Path) -> Result<(), Box<dyn Error>> {
    const SIZE: (u32, u32) = (840, 620);
    const FRAMES: u32 = 192;
    fs::create_dir_all(path)?;
    let mut rt = app()
        .init(|| {
            let mut s = State::default();
            crate::tool_connections::preview_source(&mut s, true, false, false);
            s
        })
        .headless_runtime((SIZE.0 as f32, SIZE.1 as f32), Env::default());
    rt.set_renderer_kind(RendererKind::Cpu);
    cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
    rt.frame(0.);
    let mut output = BufWriter::new(File::create(path.join("frames.rgba"))?);
    let arrow = "source-details-fixture-source";
    let trash = "remove-source-fixture-source";
    for frame in 0..FRAMES {
        match frame {
            20 => click(&mut rt, arrow)?,
            46 => {
                let (x, y) = center(&rt, trash)?;
                rt.pointer_move(x, y);
            }
            64 => click(&mut rt, trash)?,
            90 => click(&mut rt, "cancel-remove-fixture-source")?,
            110 => click(&mut rt, arrow)?,
            122 => {
                let (x, y) = center(&rt, "disconnect-gmail")?;
                rt.pointer_move(x, y);
            }
            136 => click(&mut rt, "disconnect-gmail")?,
            158 => click(&mut rt, "cancel-disconnect-gmail")?,
            172 => {
                rt.set_system_reduced_motion(true);
                click(&mut rt, arrow)?;
            }
            _ => {}
        }
        rt.frame(1. / 24.);
        output.write_all(&paint_cpu_frame(&mut rt, SIZE)?)?;
    }
    output.flush()?;
    Ok(())
}

/// Local native fixture: click straight into the email body, review/reset edits,
/// then demonstrate the chat arrow's server-accepted cue. No email is sent.
pub fn capture_direct_edit(path: &Path) -> Result<(), Box<dyn Error>> {
    const SIZE: (u32, u32) = (840, 620);
    const FRAMES: u32 = 164;
    fs::create_dir_all(path)?;
    let mut rt = app()
        .init(|| {
            let mut s = State::default();
            crate::chat::preview(&mut s);
            s
        })
        .headless_runtime((SIZE.0 as f32, SIZE.1 as f32), Env::default());
    rt.set_renderer_kind(RendererKind::Cpu);
    cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
    rt.frame(0.);
    let mut output = BufWriter::new(File::create(path.join("frames.rgba"))?);
    for frame in 0..FRAMES {
        match frame {
            20 => click(&mut rt, "draft-preview-body")?,
            27 => rt.key(KeyEvent {
                key: Key::Text("Thanks!".into()),
                mods: Mods::default(),
            }),
            61 => click(&mut rt, "email-reset-preview")?,
            90 => rt.update(|s, _| {
                *s = State::default();
                chat::preview_empty(s);
                s.draft = rune::TextEdit::new("Check the project notes.");
            }),
            117 => rt.update(|s, _| s.sending = true),
            132 => rt.update(|s, tx| {
                s.sending = false;
                s.draft = rune::TextEdit::default();
                s.snapshot.transcript = serde_json::from_value(json!([
                    {"role":"user","text":"Check the project notes."}
                ]))
                .expect("valid demo transcript");
                s.show_accepted_send(tx);
            }),
            _ => {}
        }
        rt.frame(1. / 24.);
        output.write_all(&paint_cpu_frame(&mut rt, SIZE)?)?;
    }
    output.flush()?;
    Ok(())
}

pub fn capture_nitpick_pass(path: &Path) -> Result<(), Box<dyn Error>> {
    const SIZE: (u32, u32) = (960, 620);
    const FRAMES: u32 = 246;
    fs::create_dir_all(path)?;
    let settings_path = path.join("fixture-ui-state.json");
    fs::create_dir(&settings_path)?;
    let state_path = settings_path.clone();
    let mut rt = app()
        .init(move || {
            let mut s = State::default();
            crate::settings::gate_preview(&mut s, "appearance", false);
            s.load_ui_state(state_path);
            s
        })
        .headless_runtime((SIZE.0 as f32, SIZE.1 as f32), Env::default());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.set_renderer_kind(RendererKind::Cpu);
    cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
    rt.frame(0.);
    let mut output = BufWriter::new(File::create(path.join("frames.rgba"))?);
    for frame in 0..FRAMES {
        match frame {
            16 => click(&mut rt, "theme-next")?,
            40 => {
                if !rt.state.settings_errors.contains_key("appearance-theme") {
                    return Err("Expected a real local persistence failure".into());
                }
                fs::remove_dir(&settings_path)?;
                click(&mut rt, "theme-next")?;
            }
            70 => {
                if rt.state.doc("settings")["appearance"]["theme"] != "stone" {
                    return Err("Expected successful retry".into());
                }
                rt.set_system_reduced_motion(true);
                click(&mut rt, "theme-next")?;
            }
            90 => {
                rt.set_system_reduced_motion(false);
                rt.update(|s, _| {
                    *s = State::default();
                    crate::tool_connections::preview_source(s, true, false, false);
                    s.settings_errors.insert(
                        "disconnect-connection-gmail".into(),
                        "Couldn’t disconnect. Try again.".into(),
                    );
                });
            }
            108 => click(&mut rt, "disconnect-gmail")?,
            132 => click(&mut rt, "cancel-disconnect-gmail")?,
            146 => rt.update(|s, _| {
                *s = State::default();
                chat::preview_table(s);
            }),
            182 => rt.update(|s, _| {
                *s = State::default();
                chat::preview_code(s);
                s.snapshot.pending_approvals.clear();
                s.activities.clear();
            }),
            198 => click(&mut rt, "copy")?,
            207 => {
                if rt.state.copied_blocks.is_empty() {
                    return Err("Expected an acknowledged clipboard write".into());
                }
            }
            238 => {
                if !rt.state.copied_blocks.is_empty() {
                    return Err("Expected expired copy feedback".into());
                }
            }
            _ => {}
        }
        rt.frame(1. / 24.);
        output.write_all(&paint_cpu_frame(&mut rt, SIZE)?)?;
    }
    output.flush()?;
    fs::remove_file(settings_path)?;
    Ok(())
}

pub fn capture_catalog_adoption(path: &Path) -> Result<(), Box<dyn Error>> {
    const SIZE: (u32, u32) = (960, 620);
    const FRAMES: u32 = 256;
    fs::create_dir_all(path)?;
    let attachment = path.join("Northwind quarterly handoff and engineering readiness.txt");
    fs::write(&attachment, "Local preview fixture, no external action.")?;
    let mut rt = app()
        .init(|| {
            let mut s = State::default();
            chat::preview_empty(&mut s);
            s
        })
        .headless_runtime((SIZE.0 as f32, SIZE.1 as f32), Env::default());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.set_renderer_kind(RendererKind::Cpu);
    cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
    rt.frame(0.);
    let mut output = BufWriter::new(File::create(path.join("frames.rgba"))?);
    for frame in 0..FRAMES {
        match frame {
            15 => {
                let missing = attachment.with_extension("missing");
                rt.update(move |s, tx| s.drop_attachments(&[missing], tx));
            }
            42 => {
                let file = attachment.clone();
                rt.update(move |s, tx| s.drop_attachments(&[file], tx));
            }
            48 => {
                if rt.state.attachments.len() != 1 {
                    return Err("Attachment staging did not succeed".into());
                }
            }
            77 => {
                rt.set_system_reduced_motion(true);
                let file = attachment.clone();
                rt.update(move |s, tx| {
                    if let Some(id) = s.attachments.first().map(|a| a.id.clone()) {
                        s.remove_attachment(&id);
                    }
                    s.drop_attachments(&[file], tx);
                });
            }
            100 => {
                rt.set_system_reduced_motion(false);
                rt.update(|s, _| {
                    *s = State::default();
                    chat::preview_code(s);
                    s.snapshot.pending_approvals.clear();
                    s.activities.clear();
                });
            }
            119 => click(&mut rt, "copy")?,
            127 => {
                if rt.state.copied_blocks.is_empty() {
                    return Err("No clipboard confirmation".into());
                }
            }
            160 => rt.update(|s, _| {
                *s = State::default();
                chat::preview_empty(s);
                s.preview_review_execution("receipt-sample", "send_email", crate::state::ReviewStep::Returned);
            }),
            177 => rt.update(|s, tx| {
                let snapshot = serde_json::from_value(json!({
                    "last_seq":1,"run_active":false,"queue_paused":false,
                    "pending_approvals":[],"queued_messages":[],
                    "transcript":[
                        {"role":"assistant","text":"The project handoff is ready.",
                         "approval_receipts":[{"approval_id":"receipt-sample","label":"Sent the sample handoff email","decision":"approved","status":"confirmed"}]}
                    ]
                })).expect("valid sample snapshot");
                s.apply_live_event(crate::api::Event {
                    kind:"run.completed".into(), data:Value::Null, seq:1, live:true,
                }, Some(snapshot), tx);
            }),
            183 => {
                if !rt.state.snapshot.transcript.iter().any(|turn| !turn.approval_receipts.is_empty()) {
                    return Err("Missing confirmed sample receipt".into());
                }
            }
            215 => rt.update(|s, _| {
                *s = State::default();
                crate::routines::preview(s);
            }),
            _ => {}
        }
        rt.frame(1. / 24.);
        output.write_all(&paint_cpu_frame(&mut rt, SIZE)?)?;
    }
    output.flush()?;
    fs::remove_file(attachment)?;
    Ok(())
}
