//! Bud's native animated icon catalog. The bundled data contains geometry and
//! sampled poses only: no HTML, scripts, network access, or browser runtime.
use std::{fmt::Write, sync::OnceLock};

use rune::{AnimPlayback, Color, El, OwnedIcon, col};
use serde::Deserialize;

const DATA: &[u8] = include_bytes!("../assets/icons-in-motion/catalog.json.gz");
const HEAD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round">"#;
const IDENTITY: [f32; 6] = [1., 0., 0., 1., 0., 0.];

#[derive(Deserialize)]
pub struct Catalog {
    pub version: String,
    pub icons: Vec<MotionIcon>,
}

type Pose = (
    usize,
    Option<[f32; 6]>,
    Option<f32>,
    Option<Vec<f32>>,
    Option<f32>,
);

#[derive(Deserialize)]
pub struct MotionIcon {
    pub name: String,
    pub tags: Vec<String>,
    pub description: String,
    pub parts: Vec<String>,
    pub period_ms: u32,
    pub frames: Vec<Vec<Pose>>,
    #[serde(default)]
    settings_stroke: bool,
    #[serde(skip)]
    still: OnceLock<OwnedIcon>,
    #[serde(skip)]
    moving: OnceLock<Vec<OwnedIcon>>,
}

fn catalog_from_data() -> Catalog {
    let mut catalog: Catalog =
        serde_json::from_reader(std::io::BufReader::new(flate2::read::GzDecoder::new(DATA)))
            .expect("valid bundled icon catalog");
    catalog.icons.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    catalog
}

pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(catalog_from_data)
}

pub fn lookup(name: &str) -> Option<&'static MotionIcon> {
    production(name).or_else(|| catalog_lookup(name))
}

// The gallery uses the original source stroke at its larger preview sizes.
pub(crate) fn catalog_lookup(name: &str) -> Option<&'static MotionIcon> {
    let icons = &catalog().icons;
    icons
        .binary_search_by(|icon| icon.name.as_str().cmp(name))
        .ok()
        .map(|i| &icons[i])
}

fn production(name: &str) -> Option<&'static MotionIcon> {
    static CLIPS: OnceLock<Vec<MotionIcon>> = OnceLock::new();
    CLIPS
        .get_or_init(|| {
            serde_json::from_str(include_str!(
                "../assets/icons-in-motion/production-motion.json"
            ))
            .expect("valid settings motion data")
        })
        .iter()
        .find(|clip| clip.name == name)
}

#[cfg(test)]
#[test]
fn settings_lookup_uses_the_original_catalog_geometry_and_poses() {
    for name in [
        "sliders-horizontal",
        "plus",
        "key",
        "pencil",
        "chevron-right",
        "chevron-left",
        "x",
        "external-link",
        "refresh-cw",
        "log-in",
        "log-out",
        "check",
        "monitor",
        "sun",
        "moon",
        "trash-2",
        "chevron-down",
        "search",
        "arrow-up",
        "save",
        "eye",
        "eye-off",
        "plug",
        "unplug",
        "rotate-ccw",
        "arrow-left",
        "circle-check",
        "circle-x",
        "circle-exclamation-point",
        "copy",
        "house",
        "message-square",
        "bell",
        "paperclip",
        "mail",
        "calendar",
        "clock-3",
        "file-text",
        "folder-open",
        "image",
        "undo-2",
        "play",
        "pause",
        "square",
        "ellipsis",
        "lock",
        "shield-check",
        "maximize-2",
        "arrow-down",
        "folder",
        "bookmark",
        "bookmark-check",
        "columns-2",
    ] {
        let compact = lookup(name).unwrap();
        let original = catalog_lookup(name).unwrap();
        assert_eq!(compact.parts, original.parts);
        assert_eq!(compact.frames, original.frames);
        assert_eq!(compact.period_ms, original.period_ms);
        assert!(compact.settings_stroke);
    }
}

impl MotionIcon {
    pub fn still(&self, size: f32, color: Color) -> El {
        let icon = self.still.get_or_init(|| {
            let mut svg = if self.settings_stroke {
                HEAD.replace("1.65", "2.25")
            } else {
                HEAD.to_owned()
            };
            self.parts.iter().for_each(|part| svg.push_str(part));
            svg.push_str("</svg>");
            OwnedIcon::svg(self.name.as_str(), svg)
        });
        rune::icon(icon.clone(), size).color(color).a11y_hidden()
    }

    pub fn play(&self, size: f32, color: Color, playback: AnimPlayback) -> El {
        // Each original path gets its own clip, so even a densely authored
        // icon fits Rune's per-SVG animation limits and retains its paint order.
        let clips = self.moving.get_or_init(|| {
            self.parts
                .iter()
                .enumerate()
                .map(|(index, part)| self.compile_part(index, part))
                .collect()
        });
        col()
            .size(size, size)
            .a11y_hidden()
            .children(clips.iter().cloned().map(|clip| {
                rune::icon(clip, size)
                    .color(color)
                    .icon_playback(playback)
                    .absolute(0., 0.)
            }))
    }

    fn compile_part(&self, index: usize, part: &str) -> OwnedIcon {
        let mut svg = if self.settings_stroke {
            HEAD.replace("1.65", "2.25")
        } else {
            HEAD.to_owned()
        };
        let poses: Vec<_> = self
            .frames
            .iter()
            .map(|frame| frame.iter().find(|pose| pose.0 == index))
            .collect();
        if poses.iter().all(|pose| pose.is_none()) {
            svg.push_str(part);
        } else {
            let raw: Vec<_> = poses
                .iter()
                .map(|p| p.and_then(|p| p.1).unwrap_or(IDENTITY))
                .collect();
            let xs: Vec<_> = raw.iter().map(|m| m[4]).collect();
            let ys: Vec<_> = raw.iter().map(|m| m[5]).collect();
            let full_cycle: Vec<_> = raw.iter().chain(raw.first()).copied().collect();
            let basis = decompose(&full_cycle);
            let sampled = &basis[..raw.len()];
            let dur = self.period_ms.max(1);
            let mut groups = 0;
            let transforms = [
                (
                    "translate",
                    paired(&xs, &ys),
                    xs.iter().chain(&ys).any(|&x| x.abs() > 0.0001),
                ),
                (
                    "rotate",
                    basis.iter().map(|b| n(b[0])).collect::<Vec<_>>().join(";"),
                    basis.iter().any(|b| b[0].abs() > 0.0001),
                ),
                (
                    "skewX",
                    scalar(&sampled.iter().map(|b| b[1]).collect::<Vec<_>>()),
                    basis.iter().any(|b| b[1].abs() > 0.0001),
                ),
                (
                    "scale",
                    paired(
                        &sampled.iter().map(|b| b[2]).collect::<Vec<_>>(),
                        &sampled.iter().map(|b| b[3]).collect::<Vec<_>>(),
                    ),
                    basis
                        .iter()
                        .any(|b| (b[2] - 1.).abs().max((b[3] - 1.).abs()) > 0.0001),
                ),
            ];
            for (kind, values, active) in transforms {
                if active {
                    groups += 1;
                    svg.push_str("<g>");
                    let _ = write!(
                        svg,
                        r#"<animateTransform attributeName="transform" type="{kind}" values="{values}" dur="{dur}ms" repeatCount="1" fill="freeze"/>"#
                    );
                }
            }
            let (geometry, tag) = part
                .strip_suffix("/>")
                .and_then(|prefix| {
                    prefix
                        .strip_prefix('<')
                        .and_then(|s| s.split_whitespace().next())
                        .map(|tag| (prefix, tag))
                })
                .expect("validated icon primitive");
            svg.push_str(geometry);
            svg.push('>');
            let opacity: Vec<_> = poses
                .iter()
                .map(|p| p.and_then(|p| p.2).unwrap_or(1.))
                .collect();
            if opacity.iter().any(|&x| x < 0.9999) {
                animate(&mut svg, "opacity", &scalar(&opacity), dur);
            }
            let dash_len = poses
                .iter()
                .filter_map(|p| p.and_then(|p| p.3.as_ref()).filter(|d| !d.is_empty()))
                .map(Vec::len)
                .max()
                .unwrap_or(0);
            if dash_len > 0 {
                let mut dash: Vec<String> = poses
                    .iter()
                    .map(|p| {
                        let numbers = p.and_then(|p| p.3.as_ref()).filter(|d| !d.is_empty());
                        (0..dash_len)
                            .map(|i| {
                                n(numbers
                                    .and_then(|d| d.get(i % d.len()))
                                    .copied()
                                    .unwrap_or(if i % 2 == 0 { 256. } else { 0. }))
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .collect();
                if let Some(first) = dash.first().cloned() {
                    dash.push(first);
                }
                animate(&mut svg, "stroke-dasharray", &dash.join(";"), dur);
            }
            let offsets: Vec<_> = poses
                .iter()
                .map(|p| p.and_then(|p| p.4).unwrap_or(0.))
                .collect();
            if offsets.iter().any(|&x| x.abs() > 0.0001) {
                animate(&mut svg, "stroke-dashoffset", &scalar(&offsets), dur);
            }
            let _ = write!(svg, "</{tag}>");
            for _ in 0..groups {
                svg.push_str("</g>");
            }
        }
        svg.push_str("</svg>");
        OwnedIcon::svg(format!("{}-{index}", self.name), svg)
    }
}

fn n(x: f32) -> String {
    format!("{x:.4}")
}

fn scalar(values: &[f32]) -> String {
    values
        .iter()
        .chain(values.first())
        .map(|&v| n(v))
        .collect::<Vec<_>>()
        .join(";")
}

fn paired(x: &[f32], y: &[f32]) -> String {
    x.iter()
        .chain(x.first())
        .zip(y.iter().chain(y.first()))
        .map(|(&a, &b)| format!("{} {}", n(a), n(b)))
        .collect::<Vec<_>>()
        .join(";")
}

fn animate(svg: &mut String, attr: &str, values: &str, dur: u32) {
    let _ = write!(
        svg,
        r#"<animate attributeName="{attr}" values="{values}" dur="{dur}ms" repeatCount="1" fill="freeze"/>"#
    );
}

/// Factor each CSS affine pose as translate × rotate × skew × scale.
/// Choose the equivalent rotation nearest the previous pose so turns and
/// reflections don't make the native interpolator spin backwards.
fn decompose(matrices: &[[f32; 6]]) -> Vec<[f32; 4]> {
    let mut previous = 0.;
    matrices
        .iter()
        .map(|&[a, b, c, d, _, _]| {
            let mut sx = a.hypot(b);
            let mut sy = if sx > 0.00001 {
                (a * d - b * c) / sx
            } else {
                c.hypot(d)
            };
            let mut rotation = if sx > 0.00001 {
                b.atan2(a).to_degrees()
            } else if sy > 0.00001 {
                (-c).atan2(d).to_degrees()
            } else {
                previous
            };
            let k = if sx > 0.00001 && sy.abs() > 0.00001 {
                ((a * c + b * d) / (sx * sy)).atan().to_degrees()
            } else {
                0.
            };
            let close = |v: f32| previous + (v - previous + 180.).rem_euclid(360.) - 180.;
            let direct = close(rotation);
            let flipped = close(rotation + 180.);
            if (flipped - previous).abs() + 0.001 < (direct - previous).abs() {
                sx = -sx;
                sy = -sy;
                rotation = flipped;
            } else {
                rotation = direct;
            }
            previous = rotation;
            [rotation, k, sx, sy]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_covers_every_icon_and_builds_native_clips() {
        let list = &catalog().icons;
        assert_eq!(list.len(), 2176);
        assert!(list.windows(2).all(|pair| pair[0].name < pair[1].name));
        for icon in list {
            assert!(!icon.frames.is_empty(), "{}", icon.name);
            assert!(icon.period_ms > 0);
            for frame in &icon.frames {
                assert!(frame.iter().all(|p| p.0 < icon.parts.len()));
            }
        }
        for name in ["send", "search", "bell", "settings", "activity"] {
            let icon = lookup(name).unwrap();
            let animated = icon
                .parts
                .iter()
                .enumerate()
                .map(|(i, p)| icon.compile_part(i, p))
                .collect::<Vec<_>>();
            assert!(
                animated.iter().any(|p| p.body().contains("<animate")),
                "{name}"
            );
            assert!(animated.iter().all(|p| !p.body().contains("<script")));
        }
    }

    #[test]
    fn decompose_keeps_reflections_and_turns_continuous() {
        let result = decompose(&[IDENTITY, [-1., 0., 0., 1., 0., 0.], IDENTITY]);
        assert_eq!(result[1], [0., 0., -1., 1.]);
        let turn: Vec<_> = (0..=8)
            .map(|i| {
                let a = std::f32::consts::FRAC_PI_4 * i as f32;
                let (s, c) = a.sin_cos();
                [c, s, -s, c, 0., 0.]
            })
            .collect();
        assert!((decompose(&turn)[8][0] - 360.).abs() < 0.001);
    }
}
