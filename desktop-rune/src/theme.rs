use std::sync::OnceLock;

use rune::tok::{TextStyle, motion};
use rune::{
    Color, Cursor, El, ElementShader, ImageFilter, LineCap, Pixels, ShaderSpec, Shape, TextEdit,
    Transition, col, el, row, text, text_input,
};

use crate::state::{State, string};

pub const BODY: TextStyle = TextStyle::new(14.0, 400.0).lh(21.7);
pub const LABEL: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0);
pub const ROW_TITLE: TextStyle = TextStyle::new(13.5, 500.0).lh(19.0);
pub const META: TextStyle = TextStyle::new(12.5, 400.0).lh(17.0);
pub const MICRO: TextStyle = TextStyle::new(11.5, 500.0).lh(15.0);
pub const TABULAR: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0).features("tnum");
pub const KPI: TextStyle = TextStyle::new(24.0, 400.0)
    .tracking(-0.5)
    .lh(28.0)
    .features("tnum");
pub const TITLE: TextStyle = TextStyle::new(19.0, 500.0).lh(26.0);
pub const HERO: TextStyle = TextStyle::new(25.0, 500.0).tracking(-0.5).lh(32.0);
pub const MARKDOWN_WEIGHT: f32 = 500.0;
pub const CHEVRON: &str = "M5 8l5 5 5-5";
pub const CHECK: &str = "M4 10l4 4 8-8";

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub reduced_motion: bool,
    pub canvas: Color,
    pub canvas_border: Color,
    pub rail: Color,
    pub rail_icon: Color,
    pub card: Color,
    pub card_border: Color,
    pub tint_header: Color,
    pub composer: Color,
    pub composer_border: Color,
    pub well: Color,
    pub code: Color,
    pub code_border: Color,
    pub floating: Color,
    pub switch_off: Color,
    pub syntax_keyword: Color,
    pub syntax_string: Color,
    pub syntax_literal: Color,
    pub ink: Color,
    pub row_ink: Color,
    pub prose: Color,
    pub emphasis: Color,
    pub secondary: Color,
    pub muted: Color,
    pub rule: Color,
    pub strong_rule: Color,
    pub fill: Color,
    pub hover: Color,
    pub accent: Color,
    pub good: Color,
    pub warn: Color,
    pub error: Color,
    pub inverted: Color,
    pub series: [Color; 6],
}

fn hex_color(rgb: u32) -> Color {
    rune::color::hex(&format!("#{rgb:06x}")).expect("RGB token")
}

impl Theme {
    pub fn new(appearance: &serde_json::Value, system_dark: bool) -> Self {
        let dark = match string(appearance, "mode") {
            "light" => false,
            "system" => system_dark,
            _ => true,
        };
        let pick = |light, night| hex_color(if dark { night } else { light });
        match string(appearance, "theme") {
            "paper" => Self {
                dark,
                reduced_motion: false,
                rail: pick(0xF3F0EA, 0x0E0E0B),
                canvas: pick(0xFDFDFC, 0x141412),
                canvas_border: pick(0xE5E2DC, 0x2A2A24),
                rail_icon: pick(0x5F5E5A, 0x8A8882),
                card: pick(0xFFFFFF, 0x1E1E1B),
                card_border: pick(0xE5E2DC, 0x31312D),
                tint_header: pick(0xF3F0EA, 0x252521),
                composer: pick(0xFFFFFF, 0x1E1E1B),
                composer_border: pick(0xDEDBD4, 0x353530),
                well: pick(0xF8F7F4, 0x191916),
                code: pick(0xF5F3EE, 0x121210),
                code_border: pick(0xE5E2DC, 0x2C2C27),
                floating: pick(0xFFFFFF, 0x1B1B18),
                switch_off: pick(0x787772, 0x383832),
                syntax_keyword: pick(0x405C99, 0xA4B6EB),
                syntax_string: pick(0x2F6846, 0x9DC0A8),
                syntax_literal: pick(0x775E39, 0xD0B891),
                ink: pick(0x1A1A16, 0xF3F0EA),
                row_ink: pick(0x22221D, 0xECE9E2),
                prose: pick(0x2B2B25, 0xE4E1D9),
                emphasis: pick(0x141412, 0xFDFDFC),
                secondary: pick(0x5F5E5A, 0xADABA5),
                muted: pick(0x787772, 0x8A8882),
                rule: pick(0xE8E5DF, 0x2C2C27),
                strong_rule: pick(0xD9D6CE, 0x3B3B35),
                fill: pick(0xF3F0EA, 0x252521),
                hover: pick(0xEAE7DF, 0x31312D),
                accent: pick(0x1C1B1B, 0xD8D4C8),
                good: pick(0x2F6846, 0x4ADE9F),
                warn: pick(0x9A6315, 0xD4A14A),
                error: pick(0xA54453, 0xEC7C8A),
                inverted: pick(0xFDFDFC, 0x141412),
                series: [
                    pick(0x3B6EF5, 0x5B86FA),
                    pick(0x2F6846, 0x4ADE9F),
                    pick(0x9A6315, 0xD4A14A),
                    pick(0x6E648F, 0x9C92BD),
                    pick(0x5F5E5A, 0xADABA5),
                    pick(0xA54453, 0xEC7C8A),
                ],
            },
            "studio" => Self {
                dark,
                reduced_motion: false,
                rail: pick(0xF1EEE4, 0x0F0E0C),
                canvas: pick(0xFEFCFA, 0x141310),
                canvas_border: pick(0xDFDCD1, 0x2D2C24),
                rail_icon: pick(0x66645C, 0x8E8B80),
                card: pick(0xFFFFFF, 0x1A1A15),
                card_border: pick(0xD4D1C6, 0x3B3A33),
                tint_header: pick(0xF7F3EB, 0x20201A),
                composer: pick(0xFFFFFF, 0x1A1A15),
                composer_border: pick(0xCECBC0, 0x494840),
                well: pick(0xF7F3EB, 0x20201A),
                code: pick(0xF4F0E7, 0x11100D),
                code_border: pick(0xDCD8CD, 0x313029),
                floating: pick(0xFEFCFA, 0x1A1A15),
                switch_off: pick(0x828177, 0x494840),
                syntax_keyword: pick(0x4E6280, 0x9FB2CF),
                syntax_string: pick(0x4E6A52, 0x90B094),
                syntax_literal: pick(0x8C6F42, 0xC2A878),
                ink: pick(0x393831, 0xE9E5DA),
                row_ink: pick(0x3F3E37, 0xDDD9CD),
                prose: pick(0x46453E, 0xD4D0C4),
                emphasis: pick(0x20201B, 0xFAF8E7),
                secondary: pick(0x66645C, 0xAEABA1),
                muted: pick(0x828177, 0x77766D),
                rule: pick(0xEAE6DA, 0x2B2A23),
                strong_rule: pick(0xD4D0C4, 0x494840),
                fill: pick(0xF1EEE4, 0x24231D),
                hover: pick(0xE6E2D6, 0x2E2D26),
                accent: pick(0x5F5F52, 0xC8C7B7),
                good: pick(0x4E6A52, 0x7E967E),
                warn: pick(0x8C6F42, 0xC2A878),
                error: pick(0x8D5555, 0xCE8D8D),
                inverted: pick(0xFEFCFA, 0x0F0E0C),
                series: [
                    pick(0x5F6E82, 0x8FA3BD),
                    pick(0x4E6A52, 0x7E967E),
                    pick(0x8C6F42, 0xC2A878),
                    pick(0x746B7D, 0xA89DB3),
                    pick(0x66645C, 0xAEABA1),
                    pick(0x8D5555, 0xCE8D8D),
                ],
            },
            _ => Self {
                dark,
                reduced_motion: false,
                rail: pick(0xF5F4F2, 0x0C0C0E),
                canvas: pick(0xFFFFFF, 0x141416),
                canvas_border: pick(0xE6E6E2, 0x222226),
                rail_icon: pick(0x6B6A66, 0x8A8A92),
                card: pick(0xFFFFFF, 0x1A1A1D),
                card_border: pick(0xE6E6E2, 0x26262A),
                tint_header: pick(0xF1F4FA, 0x1D1F28),
                composer: pick(0xFFFFFF, 0x1A1A1E),
                composer_border: pick(0xDDDDD8, 0x2A2A30),
                well: pick(0xF7F7F5, 0x111114),
                code: pick(0xF5F4F2, 0x101012),
                code_border: pick(0xE6E6E2, 0x232327),
                floating: pick(0xFFFFFF, 0x18181B),
                switch_off: pick(0x9A9994, 0x2C2C32),
                syntax_keyword: pick(0x3B5998, 0xA4B6EB),
                syntax_string: pick(0x2F6846, 0xAAC3B0),
                syntax_literal: pick(0x8A6329, 0xD0B891),
                ink: pick(0x111110, 0xF2F2F5),
                row_ink: pick(0x1A1A18, 0xECECF0),
                prose: pick(0x1F1F1D, 0xE2E2E6),
                emphasis: pick(0x0F0F0E, 0xF5F5F7),
                secondary: pick(0x6B6A66, 0x9898A0),
                muted: pick(0x7A7974, 0x84848C),
                rule: pick(0xEBEBE7, 0x242428),
                strong_rule: pick(0xDCDBD5, 0x2E2E34),
                fill: pick(0xF4F3F0, 0x202024),
                hover: pick(0xEAE9E4, 0x29292E),
                accent: pick(0x3B6EF5, 0x4F7DF9),
                good: pick(0x2F6846, 0x4ADE9F),
                warn: pick(0x9A6315, 0xD4A14A),
                error: pick(0xB42318, 0xF87171),
                inverted: pick(0xFFFFFF, 0x111113),
                series: [
                    pick(0x3B6EF5, 0x4F7DF9),
                    pick(0x2F6846, 0x4ADE9F),
                    pick(0x9A6315, 0xD4A14A),
                    pick(0x6D5FC7, 0x9A8DF0),
                    pick(0x6B6A66, 0x9898A0),
                    pick(0xB42318, 0xF87171),
                ],
            },
        }
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    pub fn tone_color(&self, tone: &str) -> Color {
        match tone {
            "accent" => self.accent,
            "good" => self.good,
            "warn" => self.warn,
            "error" => self.error,
            _ => self.secondary,
        }
    }
}

pub fn label(value: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(value).font(style).color(color)
}

pub fn paragraph(value: impl Into<String>, color: Color) -> El {
    label(value, BODY, color).w_full().wrap()
}

pub fn badge(value: impl Into<String>, color: Color, t: Theme) -> El {
    let text_color = if color == t.secondary {
        t.row_ink
    } else {
        color
    };
    row()
        .h(20.0)
        .px(7.0)
        .radius(10.0)
        .items_center()
        .shrink_by(0.0)
        .fill(color.alpha(if t.dark { 0.14 } else { 0.10 }))
        .border(1.0, color.alpha(if t.dark { 0.28 } else { 0.22 }))
        .child(label(value, MICRO, text_color))
}

pub fn section_header(title: impl Into<String>, detail: Option<&str>, t: Theme) -> El {
    let mut header = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(label(title, ROW_TITLE, t.ink).grow(1.0).min_w(0.0));
    if let Some(detail) = detail.filter(|text| !text.trim().is_empty()) {
        header = header.child(label(detail, META, t.muted).shrink_by(0.0));
    }
    header
}

pub fn hairline(t: Theme) -> El {
    el().w_full().h(1.0).shrink_by(0.0).fill(t.rule)
}

pub fn card(t: Theme) -> El {
    col()
        .w_full()
        .radius(12.0)
        .fill(t.card)
        .border(1.0, t.card_border)
}

pub fn space() -> El {
    el().grow(1.0)
}

pub fn content(width: f32) -> El {
    col().w_full().max_w(width + 56.0).px(28.0)
}

pub fn button(title: impl Into<String>, t: Theme, primary: bool) -> El {
    let title = title.into();
    let fill = if primary { t.ink } else { t.fill };
    action(&title, t)
        .center()
        .h(30.0)
        .min_w(44.0)
        .px(11.0)
        .fill(fill)
        .border(1.0, if primary { t.ink } else { t.strong_rule })
        .hover_fill(if primary { fill.alpha(0.91) } else { t.hover })
        .press_fill(if primary {
            fill.alpha(0.80)
        } else {
            t.strong_rule
        })
        .child(label(
            title,
            LABEL,
            if primary { t.inverted } else { t.row_ink },
        ))
}

pub fn action(title: &str, t: Theme) -> El {
    row()
        .key(title.to_owned())
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .radius(6.0)
        .items_center()
        .hover_fill(t.fill)
        .press_fill(t.hover)
        .focus_ring(1.0, 1.0, t.accent)
        .motion(motion::SNAPPY)
}

pub fn inline(title: &str, t: Theme) -> El {
    action(title, t)
        .h(28.0)
        .px(8.0)
        .gap(5.0)
        .child(label(title, LABEL, t.row_ink).min_w(0.0).truncate_fade())
}

pub fn toggle(title: &str, on: bool, t: Theme) -> El {
    action(title, t)
        .role("switch")
        .label(format!("{title}, {}", if on { "on" } else { "off" }))
        .size(36.0, 20.0)
        .radius(10.0)
        .fill(if on { t.accent } else { t.switch_off })
        .border(1.0, if on { t.accent } else { t.strong_rule })
        .hover_fill(if on { t.accent.alpha(0.87) } else { t.hover })
        .press_scale(0.94)
        .child(
            dot(Color::WHITE, 14.0)
                .key("thumb")
                .absolute(if on { 18.0 } else { 2.0 }, 3.0)
                .animate_layout()
                .motion(motion::SNAPPY),
        )
}

pub fn floating(t: Theme) -> El {
    col()
        .fill(t.floating)
        .border(1.0, t.composer_border)
        .radius(12.0)
        .shadow(12.0, 34.0, Color::BLACK.alpha(0.25))
        .transition(Transition::opacity().combined(Transition::offset(0.0, 5.0)))
        .transition_motion(motion::SNAPPY, motion::SNAPPY)
}

pub fn input(state: &State, key: impl Into<String>, hint: &str, t: Theme) -> El {
    let key = key.into();
    let empty = TextEdit::default();
    text_input(state.fields.get(&key).unwrap_or(&empty), BODY)
        .key(key.clone())
        .label(hint.to_owned())
        .placeholder(hint, t.muted)
        .color(t.ink)
        .caret(t.ink, t.accent.alpha(0.24))
        .fill(t.well)
        .radius(6.0)
        .border(1.0, t.strong_rule)
        .focus_ring(1.0, 0.0, t.accent)
        .px(10.0)
        .py(4.0)
        .min_h(30.0)
        .on_edit(move |s: &mut State| s.fields.entry(key.clone()).or_default())
}

pub fn icon(path: &str, color: Color) -> El {
    el().size(16.0, 16.0).shrink_by(0.0).shape(
        Shape::new()
            .stroke_svg(path, 1.2, LineCap::Round, color)
            .view_box(20.0, 20.0),
    )
}

pub fn dot(color: Color, size: f32) -> El {
    el().size(size, size)
        .shrink_by(0.0)
        .radius(size / 2.0)
        .fill(color)
}

pub fn icon_button(title: &str, path: &str, t: Theme, active: bool) -> El {
    el().key(title.to_owned())
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .focus_ring(1.0, 1.0, t.accent)
        .cursor(Cursor::Pointer)
        .size(36.0, 36.0)
        .center()
        .radius(8.0)
        .fill(if active { t.fill } else { Color::TRANSPARENT })
        .hover_fill(t.fill)
        .press_fill(t.hover)
        .motion(motion::SNAPPY)
        .child(icon(path, if active { t.ink } else { t.rail_icon }))
}

const DITHER_COLS: u32 = 192;
const DITHER_ROWS: u32 = 96;

const BAYER8: [u8; 64] = [
    0, 48, 12, 60, 3, 51, 15, 63, 32, 16, 44, 28, 35, 19, 47, 31, 8, 56, 4, 52, 11, 59, 7, 55, 40,
    24, 36, 20, 43, 27, 39, 23, 2, 50, 14, 62, 1, 49, 13, 61, 34, 18, 46, 30, 33, 17, 45, 29, 10,
    58, 6, 54, 9, 57, 5, 53, 42, 26, 38, 22, 41, 25, 37, 21,
];

const DITHER_WGSL: &str = r#"
const BAYER8: array<f32, 64> = array<f32, 64>(
    0.0,48.0,12.0,60.0,3.0,51.0,15.0,63.0,32.0,16.0,44.0,28.0,35.0,19.0,47.0,31.0,
    8.0,56.0,4.0,52.0,11.0,59.0,7.0,55.0,40.0,24.0,36.0,20.0,43.0,27.0,39.0,23.0,
    2.0,50.0,14.0,62.0,1.0,49.0,13.0,61.0,34.0,18.0,46.0,30.0,33.0,17.0,45.0,29.0,
    10.0,58.0,6.0,54.0,9.0,57.0,5.0,53.0,42.0,26.0,38.0,22.0,41.0,25.0,37.0,21.0
);
@fragment fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let pt = max(in.uv * u_rune.size, vec2<f32>(0.0));
    let cell = vec2<u32>(floor(pt / 3.0));
    let uv = vec2<f32>(cell) / max(floor(u_rune.size / 3.0), vec2<f32>(1.0));
    let t = u_rune.time * 0.30;
    let w1 = sin(uv.x * 3.4 + uv.y * 2.6 - t);
    let w2 = cos(uv.x * 2.8 - uv.y * 3.6 + t * 0.82 + 0.7 * w1);
    let w3 = sin((uv.x + uv.y) * 4.5 - t * 1.15 + 0.6 * w2);
    let d = uv - vec2<f32>(0.52, 0.50);
    let c = clamp((0.44 * w1 + 0.34 * w2 + 0.22 * w3 + min(0.22, dot(d, d) * 0.55) - 0.04) * 0.82, 0.0, 1.0);
    if (c * c * (3.0 - 2.0 * c) * 0.76 <= (BAYER8[(cell.y & 7u) * 8u + (cell.x & 7u)] + 0.5) / 64.0) {
        return vec4<f32>(0.0);
    }
    let lin = vec3<f32>(rune_param(0u), rune_param(1u), rune_param(2u));
    let a = rune_param(3u);
    if (u_rune.srgb_blend != 0u) { return vec4<f32>(rune_linear_to_srgb(lin) * a, a); }
    return vec4<f32>(lin * a, a);
}
"#;

fn dither_pixels() -> &'static Pixels {
    static PIXELS: OnceLock<Pixels> = OnceLock::new();
    PIXELS.get_or_init(|| {
        let mut rgba = vec![0u8; (DITHER_COLS * DITHER_ROWS * 4) as usize];
        let (ix, iy) = (
            1.0 / (DITHER_COLS - 1) as f64,
            1.0 / (DITHER_ROWS - 1) as f64,
        );
        for y in 0..DITHER_ROWS {
            for x in 0..DITHER_COLS {
                let (u, v) = (x as f64 * ix, y as f64 * iy);
                let w1 = (u * 3.4 + v * 2.6).sin();
                let w2 = (u * 2.8 - v * 3.6 + 0.7 * w1).cos();
                let w3 = ((u + v) * 4.5 + 0.6 * w2).sin();
                let (dx, dy) = (u - 0.52, v - 0.50);
                let edge = ((dx * dx + dy * dy) * 0.55).min(0.22);
                let c =
                    (((0.44 * w1 + 0.34 * w2 + 0.22 * w3 + edge) - 0.04) * 0.82).clamp(0.0, 1.0);
                let thr = (f64::from(BAYER8[((y & 7) * 8 + (x & 7)) as usize]) + 0.5) / 64.0;
                if c * c * (3.0 - 2.0 * c) * 0.76 > thr {
                    let off = ((y * DITHER_COLS + x) * 4) as usize;
                    rgba[off..off + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        Pixels::from_rgba(DITHER_COLS, DITHER_ROWS, rgba)
    })
}

fn dither_shader_spec() -> &'static ShaderSpec {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    SPEC.get_or_init(|| ShaderSpec::new(DITHER_WGSL))
}

/// Subtle 8x8 Bayer ordered-dithering backdrop with Metal live motion and CpuPainter fallback.
pub fn dither_backdrop(t: Theme) -> El {
    let tint = t.ink.alpha(if t.dark { 0.055 } else { 0.042 });
    let base = el()
        .key("dither-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .pixels(dither_pixels())
        .image_filter(ImageFilter::Nearest)
        .pixels_tint(tint);
    if t.reduced_motion {
        base
    } else {
        base.shader(
            ElementShader::new(dither_shader_spec())
                .clock(true)
                .uniform_color(tint),
        )
    }
}
