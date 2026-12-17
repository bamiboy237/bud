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

use crate::{app, chat, home, paint_cpu_frame, shortcut, state::State};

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

/// A separate real input walkthrough: compact Home review/back, command palette, and Settings.
pub fn capture_app(path: &Path) -> Result<(), Box<dyn Error>> {
    const SIZE: (u32, u32) = (720, 510);
    const COUNT: u32 = 256;
    fs::create_dir_all(path)?;
    let mut runtime = app()
        .on_key_capture(shortcut)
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
                runtime.key(KeyEvent {
                    key: Key::Command('k'),
                    mods: Mods {
                        cmd: true,
                        ..Mods::default()
                    },
                });
                Some("Open Commands")
            }
            83..=87 => {
                runtime.repeat_key(KeyEvent {
                    key: Key::Command('k'),
                    mods: Mods {
                        cmd: true,
                        ..Mods::default()
                    },
                });
                Some("Held shortcut does not toggle Commands")
            }
            100 => {
                runtime.key(KeyEvent {
                    key: Key::Text("Appearance".into()),
                    mods: Mods::default(),
                });
                Some("Search Appearance")
            }
            119 => {
                runtime.key(KeyEvent {
                    key: Key::Enter,
                    mods: Mods::default(),
                });
                Some("Open Appearance")
            }
            145 => {
                click(&mut runtime, "General")?;
                Some("Open General settings")
            }
            153 => {
                click(&mut runtime, "settings-shortcuts")?;
                Some("Open Keyboard shortcuts")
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
            (79, "command-palette"),
            (89, "command-palette"),
            (123, "appearance-tab"),
            (156, "shortcuts-tab"),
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
            for key in [
                "home-right",
                "command-palette",
                "appearance-tab",
                "shortcuts-tab",
            ] {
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
