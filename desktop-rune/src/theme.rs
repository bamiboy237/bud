use rune::tok::{TextStyle, motion};
use rune::{Color, Cursor, El, LineCap, Shape, TextEdit, col, el, row, text, text_input};

use crate::state::{State, string};

pub const BODY: TextStyle = TextStyle::new(14.0, 400.0).lh(21.7);
pub const LABEL: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0);
pub const ROW_TITLE: TextStyle = TextStyle::new(13.5, 500.0).lh(19.0);
pub const META: TextStyle = TextStyle::new(12.5, 400.0).lh(17.0);
pub const TITLE: TextStyle = TextStyle::new(19.0, 500.0).lh(26.0);
pub const HERO: TextStyle = TextStyle::new(25.0, 500.0).tracking(-0.5).lh(32.0);
pub const MARKDOWN_WEIGHT: f32 = 550.0;

#[derive(Clone, Copy)]
pub struct Theme {
    pub canvas: Color,
    pub canvas_border: Color,
    pub rail: Color,
    pub rail_icon: Color,
    pub card: Color,
    pub card_border: Color,
    pub composer: Color,
    pub composer_border: Color,
    pub well: Color,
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
    pub error: Color,
    pub inverted: Color,
}

impl Theme {
    pub fn new(appearance: &serde_json::Value, system_dark: bool) -> Self {
        let dark = match string(appearance, "mode") {
            "light" => false,
            "system" => system_dark,
            _ => true,
        };
        let pick = |light, night| {
            rune::color::hex(&format!("#{:06x}", if dark { night } else { light }))
                .expect("RGB token")
        };
        let (rail, canvas, card) = match string(appearance, "theme") {
            "studio" => (
                pick(0xE9EDF2, 0x0D0F13),
                pick(0xF3F5F8, 0x15181D),
                pick(0xFCFDFF, 0x1A1D23),
            ),
            "paper" => (
                pick(0xEEEAE3, 0x11100E),
                pick(0xF7F4EF, 0x191815),
                pick(0xFFFDF9, 0x1E1C19),
            ),
            _ => (
                pick(0xEBEBED, 0x0C0C0E),
                pick(0xF5F5F7, 0x141416),
                pick(0xFFFFFF, 0x1A1A1D),
            ),
        };
        Self {
            canvas,
            canvas_border: pick(0xDADADF, 0x222226),
            rail,
            rail_icon: pick(0x62626B, 0x8A8A92),
            card,
            card_border: pick(0xDFDFE4, 0x26262A),
            composer: pick(0xFFFFFF, 0x1B1B1F),
            composer_border: pick(0xD8D8DE, 0x2B2B31),
            well: pick(0xF5F5F7, 0x131315),
            ink: pick(0x202024, 0xF2F2F5),
            row_ink: pick(0x252529, 0xECECF0),
            prose: pick(0x333339, 0xE2E2E6),
            emphasis: pick(0x151518, 0xF5F5F7),
            secondary: pick(0x5E5E67, 0x9898A0),
            muted: pick(0x64646C, 0x84848C),
            rule: pick(0xE4E4E8, 0x242428),
            strong_rule: pick(0xDADAE0, 0x2E2E34),
            fill: pick(0xF0F0F3, 0x202024),
            hover: pick(0xE7E7EB, 0x29292E),
            accent: pick(0x305DDC, 0x4F7DF9),
            good: pick(0x0F6B46, 0x4ADE9F),
            error: pick(0xB42318, 0xF87171),
            inverted: pick(0xFFFFFF, 0x111113),
        }
    }
}

pub fn label(value: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(value).font(style).color(color)
}

pub fn paragraph(value: impl Into<String>, color: Color) -> El {
    label(value, BODY, color).w_full().wrap()
}

pub fn hairline(t: Theme) -> El {
    el().w_full().h(1.0).shrink_by(0.0).fill(t.rule)
}

pub fn card(t: Theme) -> El {
    col()
        .w_full()
        .radius(10.0)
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
    control(title, t, primary, None)
}

pub fn control(
    title: impl Into<String>,
    t: Theme,
    primary: bool,
    trailing_icon: Option<&str>,
) -> El {
    let title = title.into();
    let color = if primary { t.inverted } else { t.row_ink };
    let mut contents = row()
        .items_center()
        .gap(5.0)
        .child(label(&title, LABEL, color));
    if let Some(path) = trailing_icon {
        contents = contents.child(icon(path, t.rail_icon).size(12.0, 12.0));
    }
    el().key(title.clone())
        .role("button")
        .label(title)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(30.0)
        .min_w(44.0)
        .px(11.0)
        .center()
        .radius(6.0)
        .fill(if primary { t.ink } else { t.fill })
        .border(1.0, if primary { t.ink } else { t.strong_rule })
        .hover_fill(if primary { t.ink.alpha(0.87) } else { t.hover })
        .focus_ring(1.0, 2.0, t.accent)
        .child(contents)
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
        .hover_fill(t.hover)
        .motion(motion::SNAPPY)
        .child(icon(path, if active { t.ink } else { t.rail_icon }))
}
