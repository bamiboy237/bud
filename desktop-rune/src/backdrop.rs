mod paper;
use crate::{
    state::State,
    theme::{CARD_HEAD, META, Theme, label},
};
use rune::{Color, El, ElementShader, ImageFilter, Pixels, ShaderSpec, col, row};
use std::sync::OnceLock;

pub const OPTIONS: [(&str, &str); 11] = [
    ("Plain", "plain"),
    ("Bayer Drift", "bayer"),
    ("Dithering", "dithering"),
    ("Grain Gradient", "grain-gradient"),
    ("Neuro Noise", "neuro-noise"),
    ("Warp", "warp"),
    ("Waves", "waves"),
    ("Dot Orbit", "dot-orbit"),
    ("Mesh Gradient", "mesh-gradient"),
    ("Voronoi", "voronoi"),
    ("Fluted Warm Glass", "fluted"),
];

pub const STUDIES: [(&str, Effect); 4] = [
    ("Bayer Drift", Effect::Bayer),
    ("Fluted Warm Glass", Effect::Glass),
    ("Quiet Horizon", Effect::Horizon),
    ("Voice Field", Effect::Voice),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Effect {
    Bayer,
    Glass,
    Horizon,
    Voice,
}

pub fn valid(key: &str) -> bool {
    OPTIONS.iter().any(|(_, id)| *id == key)
}
fn spec() -> &'static ShaderSpec {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    SPEC.get_or_init(|| ShaderSpec::new(include_str!("../assets/stitch-shaders/effects.wgsl")))
}
const BAYER: [u8; 64] = [
    0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60,
    28, 52, 20, 62, 30, 54, 22, 3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25, 15,
    47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21,
];
const W: u32 = 256;
const H: u32 = 144;
fn srgb(c: Color) -> [f32; 3] {
    let q = c.premul_srgb(1.);
    [q[0] * 255., q[1] * 255., q[2] * 255.]
}
fn blend(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn to_rgba(c: [f32; 3], alpha: f32) -> [u8; 4] {
    [
        c[0].clamp(0., 255.).round() as u8,
        c[1].clamp(0., 255.).round() as u8,
        c[2].clamp(0., 255.).round() as u8,
        (alpha.clamp(0., 1.) * 255.).round() as u8,
    ]
}

fn fallback_pixel(effect: Effect, t: Theme, x: u32, y: u32) -> [u8; 4] {
    let u = x as f32 / W as f32;
    let v = y as f32 / H as f32;
    let base = srgb(t.canvas);
    let primary = srgb(t.primary);
    match effect {
        Effect::Bayer => {
            let a = (u * 4.2 + (v * 3.1).cos()).sin();
            let b = (v * 5. + (u * 2.8).sin()).cos();
            let c = ((u + v) * 3.4).sin();
            let dist = ((u - 0.5).powi(2) * 1.15 + (v - 0.52).powi(2) * 1.45).sqrt();
            let mask = ((dist - 0.14) / 0.44).clamp(0., 1.);
            let f =
                ((a * 0.45 + b * 0.35 + c * 0.2) * 0.5 + 0.5) * (0.12 + 0.88 * mask * mask) * 0.62;
            let lit = f > (f32::from(BAYER[((y & 7) * 8 + (x & 7)) as usize]) + 0.5) / 64.;
            let fg = if t.preset == 0 {
                if t.dark {
                    [94., 92., 82.]
                } else {
                    [168., 164., 152.]
                }
            } else {
                srgb(if t.dark { t.muted } else { t.disabled_ink })
            };
            to_rgba(
                if lit {
                    blend(base, fg, if t.dark { 0.38 } else { 0.34 })
                } else {
                    base
                },
                1.,
            )
        }
        Effect::Glass => {
            let (base, warm, spec, bronze) = if t.preset == 0 {
                if t.dark {
                    (
                        [20., 19., 16.],
                        [48., 45., 36.],
                        [185., 182., 164.],
                        [115., 98., 68.],
                    )
                } else {
                    (
                        [249., 245., 237.],
                        [231., 224., 206.],
                        [255., 253., 248.],
                        [194., 168., 120.],
                    )
                }
            } else {
                (base, srgb(t.well), srgb(t.card), srgb(t.warn))
            };
            let angle = u * 18. * std::f32::consts::TAU;
            let normal = angle.sin();
            let crest = angle.cos().max(0.).powi(4);
            let rx = u + normal * 0.025;
            let ry = v + (v * 2.5).sin() * 0.01;
            let c1 = (-((rx - 0.5).powi(2) * 3.2 + (ry - 0.4).powi(2) * 2.2)).exp();
            let c2 = 0.5 + 0.5 * (rx * 3.6 - ry * 2.4 + normal * 0.6).sin();
            let a = (c1 * 0.55 + c2 * 0.28).min(1.);
            let b = crest * (if t.dark { 0.14 } else { 0.42 }) * (0.55 + 0.45 * c1);
            let c = c1 * crest * if t.dark { 0.18 } else { 0.22 };
            let edge = 1. - (-normal).max(0.) * if t.dark { 0.16 } else { 0.05 };
            let q = blend(base, warm, a);
            to_rgba(
                std::array::from_fn(|i| {
                    (q[i] + (spec[i] - q[i]) * b + (bronze[i] - q[i]) * c) * edge
                }),
                1.,
            )
        }
        Effect::Horizon => to_rgba(primary, if y >= H - 2 { 0.14 } else { 0. }),
        Effect::Voice => {
            let c = ((u - 0.08) / 0.84 * 37.).round();
            let r = ((v - 0.14) / 0.72 * 14.).round();
            if !(0.0..=37.0).contains(&c) || !(0.0..=14.0).contains(&r) {
                return [0; 4];
            }
            let nx = c / 37. * 2. - 1.;
            let ny = r / 14. * 2. - 1.;
            let radial = (-(nx * nx * 1.4 + ny * ny * 1.8)).exp();
            let energy = radial * 0.25;
            let dx = (u - (0.08 + c * 0.84 / 37.)) * W as f32;
            let dy = (v - (0.14 + r * 0.72 / 14.)) * H as f32;
            let radius = ((1.6 + energy * 3.4) * W as f32 / 540.).max(1.);
            let a = (radius + 0.5 - dx.hypot(dy)).clamp(0., 1.) * (0.16 + energy * 0.78);
            to_rgba(primary, a)
        }
    }
}
fn fallback(effect: Effect, t: Theme) -> &'static Pixels {
    static CACHE: [OnceLock<Pixels>; 24] = [const { OnceLock::new() }; 24];
    CACHE[(t.preset * 2 + usize::from(t.dark)) * 4 + effect as usize].get_or_init(|| {
        let mut rgba = Vec::with_capacity((W * H * 4) as usize);
        for y in 0..H {
            for x in 0..W {
                rgba.extend(fallback_pixel(effect, t, x, y));
            }
        }
        Pixels::from_rgba(W, H, rgba)
    })
}

pub fn effect(
    kind: Effect,
    t: Theme,
    amp: f32,
    speaking: bool,
    animate: bool,
    point: [f32; 2],
) -> El {
    if kind == Effect::Horizon && amp <= 0. {
        return rune::el()
            .key("stitch-shader-Horizon")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.));
    }
    let reduce = t.reduced_motion || t.solid;
    let source = rune::el()
        .key(format!("stitch-shader-{kind:?}"))
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .pixels(fallback(kind, t))
        .image_filter(if kind == Effect::Bayer {
            ImageFilter::Nearest
        } else {
            ImageFilter::Linear
        });
    if t.solid {
        return source;
    }
    source.shader(
        ElementShader::new(spec())
            .clock(animate && !reduce)
            .uniform_f32(kind as u8 as f32)
            .uniform_f32(if t.dark { 1. } else { 0. })
            .uniform_f32(if reduce { 1. } else { 0. })
            .uniform_f32(amp.clamp(0., 1.))
            .uniform_f32(if speaking { 1. } else { 0. })
            .uniform_f32(t.preset as f32)
            .uniform_f32(if reduce { 0.5 } else { point[0] })
            .uniform_f32(if reduce { 0.4 } else { point[1] })
            .uniform_color(t.ink)
            .uniform_color(t.canvas)
            .uniform_color(t.primary)
            .uniform_color(t.warn)
            .uniform_color(t.well)
            .uniform_color(t.card)
            .uniform_color(t.muted)
            .uniform_color(t.disabled_ink),
    )
}

pub fn surface(id: &str, t: Theme, preview: bool) -> Option<El> {
    let kind = match id {
        "bayer" => Effect::Bayer,
        "fluted" => Effect::Glass,
        _ => return paper::surface(id, t, preview),
    };
    if t.solid && !preview {
        return None;
    }
    Some(effect(kind, t, 1., false, !preview, [0.5, 0.4]))
}

// This accepts actual amplitude and voice state from a future native audio HUD.
// The gallery is explicitly a demonstration, not a connected microphone.
pub fn voice_field(t: Theme, amplitude: f32, speaking: bool, active: bool) -> El {
    effect(
        Effect::Voice,
        t,
        if active { amplitude } else { 0. },
        speaking,
        active,
        [0.5, 0.4],
    )
}

pub fn gallery(s: &State, t: Theme) -> El {
    let selected = s
        .flags
        .iter()
        .find_map(|f| f.strip_prefix("shader-study:"))
        .unwrap_or("0");
    let index = selected
        .parse::<usize>()
        .unwrap_or(0)
        .min(STUDIES.len() - 1);
    let (name, kind) = STUDIES[index];
    let quiet = s.flags.contains("shader-study-static");
    let point = s.shader_pointer.unwrap_or([0.5, 0.4]);
    let t = Theme {
        reduced_motion: t.reduced_motion || quiet,
        ..t
    };
    let study_state = if s.flags.contains("shader-state-rest") {
        0
    } else if s.flags.contains("shader-state-secondary") {
        2
    } else {
        1
    };
    let visual = rune::el()
        .key("shader-study-visual")
        .w_full()
        .h(160.)
        .radius(8.)
        .clip_rounded(8.)
        .fill(t.canvas)
        .child(if kind == Effect::Voice {
            voice_field(
                t,
                if study_state == 2 { 0.8 } else { 0.65 },
                study_state == 2,
                study_state != 0,
            )
        } else if kind == Effect::Horizon {
            effect(
                kind,
                t,
                if study_state == 0 {
                    0.
                } else if study_state == 2 {
                    0.65
                } else {
                    1.
                },
                false,
                study_state != 0,
                point,
            )
        } else {
            effect(kind, t, 1., false, true, point)
        })
        .on_pointer_move_local(move |s: &mut State, p, _tx| {
            if t.reduced_motion || kind != Effect::Glass {
                return;
            }
            let target = [
                (p.x / p.w.max(1.)).clamp(0.1, 0.9),
                (p.y / p.h.max(1.)).clamp(0.1, 0.9),
            ];
            let current = s.shader_pointer.unwrap_or([0.5, 0.4]);
            s.shader_pointer = Some([
                current[0] + (target[0] - current[0]) * 0.08,
                current[1] + (target[1] - current[1]) * 0.08,
            ]);
        });
    let step = |delta: usize| {
        crate::theme::ghost_icon(
            if delta == 1 {
                "shader-next"
            } else {
                "shader-prev"
            },
            if delta == 1 {
                "Next shader"
            } else {
                "Previous shader"
            },
            if delta == 1 {
                crate::theme::ICON_FORWARD
            } else {
                crate::theme::ICON_BACK
            },
            t,
        )
        .on_press(move |s: &mut State| {
            s.flags
                .retain(|v| !v.starts_with("shader-study:") && !v.starts_with("shader-state-"));
            s.flags
                .insert(format!("shader-study:{}", (index + delta) % STUDIES.len()));
        })
    };
    let controls = (matches!(kind, Effect::Horizon | Effect::Voice)).then(|| {
        let states = if kind == Effect::Voice {
            ["Ready", "Listening", "Speaking"]
        } else {
            ["Idle", "Working", "Thinking"]
        };
        row()
            .key("shader-study-controls")
            .items_center()
            .gap(4.)
            .children(states.into_iter().enumerate().map(|(i, name)| {
                let flag = match i {
                    0 => "shader-state-rest",
                    2 => "shader-state-secondary",
                    _ => "shader-state-active",
                };
                crate::theme::inline(name, t)
                    .key(format!("shader-state-{i}"))
                    .role("radio")
                    .checked(study_state == i)
                    .fill(if study_state == i {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press(move |s: &mut State| {
                        s.flags.retain(|f| !f.starts_with("shader-state-"));
                        s.flags.insert(flag.into());
                    })
            }))
    });
    col()
        .key("stitch-shader-studies")
        .w_full()
        .gap(8.)
        .child(
            row()
                .key("shader-study-header")
                .items_center()
                .child(label("Shader studies", CARD_HEAD, t.ink))
                .child(crate::theme::space())
                .child(
                    crate::theme::inline(if quiet { "Play" } else { "Reduce Motion" }, t).on_press(
                        |s: &mut State| {
                            if !s.flags.remove("shader-study-static") {
                                s.flags.insert("shader-study-static".into());
                            }
                        },
                    ),
                ),
        )
        .child(
            row()
                .key("shader-study-stage")
                .w_full()
                .center()
                .child(if kind == Effect::Voice {
                    visual.max_w(540.)
                } else {
                    visual
                }),
        )
        .children(controls)
        .child(
            row()
                .key("shader-study-navigation")
                .items_center()
                .child(step(STUDIES.len() - 1))
                .child(crate::theme::space())
                .child(label(name, META, t.secondary))
                .child(if kind == Effect::Voice {
                    label(" · Demo amplitude", META, t.muted)
                } else {
                    rune::el()
                })
                .child(crate::theme::space())
                .child(step(1)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::hash::{DefaultHasher, Hash, Hasher};
    #[test]
    fn static_fallbacks_have_distinct_pixels_in_all_palettes() {
        for theme in ["studio", "paper", "stone"] {
            for mode in ["light", "dark"] {
                let t = Theme::new(&serde_json::json!({"theme":theme,"mode":mode}), false);
                let mut set = HashSet::new();
                for (_, effect) in STUDIES {
                    let mut h = DefaultHasher::new();
                    for y in 0..H {
                        for x in 0..W {
                            fallback_pixel(effect, t, x, y).hash(&mut h);
                        }
                    }
                    assert!(set.insert(h.finish()));
                    assert_eq!(fallback(effect, t).size(), (W, H));
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires native GPU"]
fn native_stitch_program_renders_all_four_effects_in_each_palette() {
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
    use std::collections::HashSet;
    use std::hash::{DefaultHasher, Hash, Hasher};
    fn view(state: &(Effect, Theme), _: &mut rune::Cx<(Effect, Theme)>) -> El {
        rune::el()
            .size(320., 180.)
            .fill(state.1.canvas)
            .child(effect(state.0, state.1, 0.65, false, true, [0.5, 0.4]))
    }
    let gpu = Gpu::test_headless().expect("native GPU");
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let target = Offscreen::new(&gpu.device, 320, 180);
    for theme in ["studio", "paper", "stone"] {
        for appearance in ["light", "dark"] {
            let mut hashes = HashSet::new();
            for (_, kind) in STUDIES {
                let t = Theme::new(&serde_json::json!({"theme":theme,"mode":appearance}), false);
                let mut rt =
                    rune::Runtime::new((kind, t), view, (320., 180.), rune::Env::default());
                rt.set_renderer_kind(rune::RendererKind::Gpu);
                rt.frame(0.5);
                renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
                let rgba = target.read(&gpu.device);
                let mut h = DefaultHasher::new();
                rgba.hash(&mut h);
                assert!(
                    hashes.insert(h.finish()),
                    "duplicate {theme}/{appearance}/{kind:?}"
                );
                assert!(
                    renderer.layer_stats().extra_passes >= 1,
                    "native effect not rendered: {kind:?}"
                );
                assert!(
                    rgba.as_chunks::<4>()
                        .0
                        .iter()
                        .map(|p| p[0])
                        .collect::<HashSet<_>>()
                        .len()
                        > 1,
                    "blank {kind:?}"
                );
                let static_theme = Theme {
                    reduced_motion: true,
                    ..t
                };
                let mut fixed = rune::Runtime::new(
                    (kind, static_theme),
                    view,
                    (320., 180.),
                    rune::Env::default(),
                );
                fixed.set_renderer_kind(rune::RendererKind::Gpu);
                fixed.frame(0.);
                renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut fixed);
                let still = target.read(&gpu.device);
                fixed.frame(1.5);
                renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut fixed);
                assert!(
                    still == target.read(&gpu.device),
                    "Reduce Motion changed {kind:?}"
                );
            }
        }
    }
}

#[cfg(test)]
#[test]
fn theme_only_port_does_not_insert_horizon_into_the_existing_composer() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            crate::chat::preview(&mut s);
            s.snapshot.run_active = false;
            s
        })
        .headless_runtime((720., 510.), rune::Env::default());
    rt.frame(0.);
    assert!(rt.find("quiet-horizon").is_none());
    rt.update(|s, _| {
        s.snapshot.run_active = true;
        s.snapshot.pending_approvals.clear();
        s.snapshot.pending_setup.clear();
    });
    rt.frame(0.);
    assert!(rt.find("quiet-horizon").is_none());
    rt.update(|s, _| {
        s.snapshot
            .pending_approvals
            .push(serde_json::json!({"approval_id":"waiting","tool":"test","args":{}}))
    });
    rt.frame(0.);
    assert!(rt.find("quiet-horizon").is_none());
}
