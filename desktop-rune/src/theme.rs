use rune::tok::{TextStyle, motion};
use rune::{Color, Cursor, El, LineCap, Shape, TextEdit, col, el, row, text, text_input};

use crate::state::{State, string};

pub const BODY: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);
pub const EMAIL_BODY: TextStyle = TextStyle::new(15.0, 400.0).lh(22.0);
pub const LABEL: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0);
pub const ROW_TITLE: TextStyle = TextStyle::new(13.5, 500.0).lh(19.0);
pub const CARD_HEAD: TextStyle = TextStyle::new(15.5, 600.0).tracking(-0.15).lh(21.0);
pub const META: TextStyle = TextStyle::new(12.5, 400.0).lh(17.0);
pub const MICRO: TextStyle = TextStyle::new(11.5, 500.0).lh(15.0);
pub const TABULAR: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0).features("tnum");
pub const KPI: TextStyle = TextStyle::new(24.0, 400.0)
    .tracking(-0.5)
    .lh(28.0)
    .features("tnum");
pub const TITLE: TextStyle = TextStyle::new(19.0, 500.0).lh(26.0);
pub const MARKDOWN_WEIGHT: f32 = 500.0;
pub const CHEVRON: &str = "M5 8l5 5 5-5";
pub const ICON_FORWARD: &str = "M7.5 4.5l5.5 5.5-5.5 5.5";
pub const ICON_EDIT: &str = "M4 16l1-4 8.5-8.5 3 3L8 15z M12 5l3 3";
pub const ICON_CLOSE: &str = "M5 5l10 10 M15 5L5 15";
pub const ICON_PLUS: &str = "M10 4v12 M4 10h12";
pub const ICON_OPEN: &str = "M8 4H4v12h12v-4 M10 10l6-6 M10.5 4H16v5.5";
pub const ICON_BACK: &str = "M12.5 4.5L7 10l5.5 5.5";
pub const CHECK: &str = "M4.75 10.5L8.25 14L15.25 6.5";
static SEND_ICON: rune::Icon =
    rune::Icon::svg("send", include_str!("../assets/icons-in-motion/send.svg"));
pub const ICON_CHECK_CIRCLE: &str =
    "M16.75 10a6.75 6.75 0 1 1-13.5 0 6.75 6.75 0 0 1 13.5 0Z M7.25 10.25L9.25 12.25L13 8";
pub const ICON_CLOCK: &str =
    "M16.75 10a6.75 6.75 0 1 1-13.5 0 6.75 6.75 0 0 1 13.5 0Z M10 6.5V10L12.5 11.5";
pub const ICON_SLIDERS: &str = "M3.75 6.5H16.25 M3.75 13.5H16.25 M9.5 6.5a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z M14.5 13.5a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z";
pub const ICON_FILE: &str = "M5.25 3.5h5.5l4 4v9h-9.5z M10.75 3.5v4h4";
pub const ICON_ALERT: &str = "M10 3.75l6.75 12H3.25z M10 8.5v3.25 M10 14v.1";
pub const ICON_REFRESH: &str = "M15.75 10a5.75 5.75 0 1 1-1.6-3.98 M15.75 4.25v2.75h-2.75";
pub const ICON_USER: &str =
    "M10 9.75a2.75 2.75 0 1 0 0-5.5 2.75 2.75 0 0 0 0 5.5z M4.75 16.25a5.25 5.25 0 0 1 10.5 0";

#[derive(Clone, Copy)]
pub struct SpaceTokens {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub xl: f32,
    pub xxl: f32,
}

#[derive(Clone, Copy)]
pub struct RadiusTokens {
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub card: f32,
    pub pill: f32,
}

#[derive(Clone, Copy)]
pub struct IconTokens {
    pub sm: f32,
    pub md: f32,
    pub stroke: f32,
}

#[derive(Clone, Copy)]
pub struct ElevationTokens {
    pub card_y: f32,
    pub card_blur: f32,
    pub card_shadow: Color,
    pub floating_y: f32,
    pub floating_blur: f32,
    pub floating_shadow: Color,
}

#[derive(Clone, Copy)]
pub struct InteractionTokens {
    pub hover: Color,
    pub press: Color,
    pub focus_ring: Color,
}

const DEFAULT_SPACE: SpaceTokens = SpaceTokens {
    xs: 4.0,
    sm: 8.0,
    md: 12.0,
    xl: 20.0,
    xxl: 28.0,
};

const DEFAULT_RADII: RadiusTokens = RadiusTokens {
    sm: 6.0,
    md: 10.0,
    lg: 12.0,
    card: 14.0,
    pill: 999.0,
};

const DEFAULT_ICONS: IconTokens = IconTokens {
    sm: 13.0,
    md: 16.0,
    stroke: 1.25,
};

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub preset: usize,
    pub compact: bool,
    /// Short windows keep review controls reachable while exact contents scroll locally.
    pub short_viewport: bool,
    pub reduced_motion: bool,
    pub canvas: Color,
    pub canvas_border: Color,
    pub rail: Color,
    pub rail_icon: Color,
    pub card: Color,
    pub card_border: Color,
    pub tint_header: Color,
    pub solid: bool,
    pub well: Color,
    pub code: Color,
    pub code_border: Color,
    pub floating: Color,
    pub user_bubble: Color,
    pub send_idle: Color,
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
    pub disabled_ink: Color,
    pub rule: Color,
    pub strong_rule: Color,
    pub fill: Color,
    pub selected: Color,
    pub hover: Color,
    pub primary: Color,
    pub on_primary: Color,
    pub accent: Color,
    pub good: Color,
    pub warn: Color,
    pub error: Color,
    pub rose: Color,
    pub rose_bg: Color,
    pub series: [Color; 6],
    pub space: SpaceTokens,
    pub radius: RadiusTokens,
    pub icon: IconTokens,
    pub elevation: ElevationTokens,
    pub interaction: InteractionTokens,
}

fn hex_color(rgb: u32) -> Color {
    rune::color::hex(&format!("#{rgb:06x}")).expect("RGB token")
}

impl Theme {
    pub fn new(appearance: &serde_json::Value, system_dark: bool) -> Self {
        let dark = match string(appearance, "mode") {
            "dark" => true,
            "system" => system_dark,
            _ => false,
        };
        let pick = |light, night| hex_color(if dark { night } else { light });
        let placeholder_elevation = ElevationTokens {
            card_y: 5.0,
            card_blur: 16.0,
            card_shadow: Color::TRANSPARENT,
            floating_y: 12.0,
            floating_blur: 34.0,
            floating_shadow: Color::BLACK.alpha(0.25),
        };
        let placeholder_interaction = InteractionTokens {
            hover: Color::TRANSPARENT,
            press: Color::TRANSPARENT,
            focus_ring: Color::TRANSPARENT,
        };
        let mut theme = match string(appearance, "theme") {
            "paper" => Self {
                dark,
                preset: 1,
                compact: false,
                short_viewport: false,
                reduced_motion: false,
                rail: pick(0xF4F4F1, 0x111110),
                canvas: pick(0xFFFFFF, 0x0B0B0A),
                canvas_border: pick(0x181816, 0xF5F5F2).alpha(if dark { 0.12 } else { 0.18 }),
                rail_icon: pick(0x52524E, 0xB0B0AA),
                card: pick(0xFFFFFF, 0x1E1E1C),
                card_border: pick(0x181816, 0xF5F5F2).alpha(if dark { 0.14 } else { 0.20 }),
                tint_header: pick(0xF8F8F6, 0x171715),
                solid: false,
                well: pick(0xF8F8F6, 0x171715),
                code: hex_color(0x1E1E1C),
                code_border: hex_color(0xF5F5F2).alpha(0.14),
                floating: pick(0xFFFFFF, 0x1E1E1C),
                user_bubble: pick(0xF4F4F1, 0x252522),
                send_idle: pick(0xF8F8F6, 0x171715),
                switch_off: pick(0xB5B5AE, 0x464642),
                syntax_keyword: pick(0x1F1F1C, 0xEFECE6),
                syntax_string: pick(0x3A5A40, 0x7FA886),
                syntax_literal: pick(0x8A6220, 0xCFA65C),
                ink: pick(0x181816, 0xF5F5F2),
                row_ink: pick(0x181816, 0xF5F5F2),
                prose: pick(0x181816, 0xF5F5F2),
                emphasis: pick(0x181816, 0xF5F5F2),
                secondary: pick(0x52524E, 0xB0B0AA),
                muted: pick(0x787872, 0x767670),
                disabled_ink: pick(0xB5B5AE, 0x464642),
                rule: pick(0x181816, 0xF5F5F2).alpha(if dark { 0.10 } else { 0.12 }),
                strong_rule: pick(0x181816, 0xF5F5F2).alpha(if dark { 0.14 } else { 0.22 }),
                fill: pick(0xF8F8F6, 0x171715),
                selected: pick(0xE6E6E1, 0x252522),
                hover: pick(0xE6E6E1, 0x252522),
                primary: pick(0x1F1F1C, 0xEFECE6),
                on_primary: pick(0xFFFFFF, 0x111110),
                accent: pick(0x1F1F1C, 0xEFECE6),
                good: pick(0x3A5A40, 0x7FA886),
                warn: pick(0x8A6220, 0xCFA65C),
                error: pick(0x9E3B3B, 0xD98484),
                rose: pick(0x9E3B3B, 0xD98484),
                rose_bg: pick(0xF9E4E7, 0x4C242A),
                series: [Color::TRANSPARENT; 6],
                space: DEFAULT_SPACE,
                radius: DEFAULT_RADII,
                icon: DEFAULT_ICONS,
                elevation: placeholder_elevation,
                interaction: placeholder_interaction,
            },
            "stone" => Self {
                dark,
                preset: 2,
                compact: false,
                short_viewport: false,
                reduced_motion: false,
                rail: pick(0xECEFF2, 0x111418),
                canvas: pick(0xF8FAFC, 0x0C0E11),
                canvas_border: pick(0x475569, 0xE2E8F0).alpha(if dark { 0.12 } else { 0.18 }),
                rail_icon: pick(0x525D6A, 0x9DA7B3),
                card: pick(0xFFFFFF, 0x1D2229),
                card_border: pick(0x475569, 0xE2E8F0).alpha(if dark { 0.14 } else { 0.20 }),
                tint_header: pick(0xF1F4F7, 0x161A20),
                solid: false,
                well: pick(0xF1F4F7, 0x161A20),
                code: hex_color(0x1D2229),
                code_border: hex_color(0xE2E8F0).alpha(0.14),
                floating: pick(0xFFFFFF, 0x1D2229),
                user_bubble: pick(0xECEFF2, 0x232932),
                send_idle: pick(0xF1F4F7, 0x161A20),
                switch_off: pick(0xB0B9C3, 0x3E4650),
                syntax_keyword: pick(0x3B4958, 0xC2CCD6),
                syntax_string: pick(0x42685B, 0x759F90),
                syntax_literal: pick(0x8E6E3E, 0xC4A56E),
                ink: pick(0x1E242B, 0xE4E9EF),
                row_ink: pick(0x1E242B, 0xE4E9EF),
                prose: pick(0x1E242B, 0xE4E9EF),
                emphasis: pick(0x1E242B, 0xE4E9EF),
                secondary: pick(0x525D6A, 0x9DA7B3),
                muted: pick(0x7A8694, 0x687380),
                disabled_ink: pick(0xB0B9C3, 0x3E4650),
                rule: pick(0x475569, 0xE2E8F0).alpha(if dark { 0.10 } else { 0.12 }),
                strong_rule: pick(0x475569, 0xE2E8F0).alpha(if dark { 0.14 } else { 0.22 }),
                fill: pick(0xF1F4F7, 0x161A20),
                selected: pick(0xDDE3EA, 0x232932),
                hover: pick(0xDDE3EA, 0x232932),
                primary: pick(0x3B4958, 0xC2CCD6),
                on_primary: pick(0xF8FAFC, 0x111418),
                accent: pick(0x3B4958, 0xC2CCD6),
                good: pick(0x42685B, 0x759F90),
                warn: pick(0x8E6E3E, 0xC4A56E),
                error: pick(0x964E54, 0xCC858B),
                rose: pick(0x964E54, 0xCC858B),
                rose_bg: pick(0xFBE9E8, 0x4A2226),
                series: [Color::TRANSPARENT; 6],
                space: DEFAULT_SPACE,
                radius: DEFAULT_RADII,
                icon: DEFAULT_ICONS,
                elevation: placeholder_elevation,
                interaction: placeholder_interaction,
            },
            _ => Self {
                dark,
                preset: 0,
                compact: false,
                short_viewport: false,
                reduced_motion: false,
                rail: pick(0xF1EEE4, 0x141310),
                canvas: pick(0xFEFCFA, 0x0F0E0C),
                canvas_border: pick(0x828177, 0xE9E5DA).alpha(if dark { 0.12 } else { 0.18 }),
                rail_icon: pick(0x66645C, 0xAEABA1),
                card: pick(0xFFFFFF, 0x20201A),
                card_border: pick(0x828177, 0xE9E5DA).alpha(if dark { 0.14 } else { 0.20 }),
                tint_header: pick(0xF7F3EB, 0x1A1A15),
                solid: false,
                well: pick(0xF7F3EB, 0x1A1A15),
                code: hex_color(0x20201A),
                code_border: hex_color(0xE9E5DA).alpha(0.14),
                floating: pick(0xFFFFFF, 0x20201A),
                user_bubble: pick(0xECE8DD, 0x27261F),
                send_idle: pick(0xF7F3EB, 0x1A1A15),
                switch_off: pick(0xBCB9AF, 0x494840),
                syntax_keyword: pick(0x5F5F52, 0xC8C7B7),
                syntax_string: pick(0x4E6A52, 0x7E9E82),
                syntax_literal: pick(0x8C6F42, 0xC2A878),
                ink: pick(0x393831, 0xE9E5DA),
                row_ink: pick(0x393831, 0xE9E5DA),
                prose: pick(0x393831, 0xE9E5DA),
                emphasis: pick(0x393831, 0xE9E5DA),
                secondary: pick(0x66645C, 0xAEABA1),
                muted: pick(0x828177, 0x77766D),
                disabled_ink: pick(0xBCB9AF, 0x494840),
                rule: pick(0x828177, 0xE9E5DA).alpha(if dark { 0.10 } else { 0.12 }),
                strong_rule: pick(0x828177, 0xE9E5DA).alpha(if dark { 0.14 } else { 0.22 }),
                fill: pick(0xF7F3EB, 0x1A1A15),
                selected: pick(0xE5E3D2, 0x27261F),
                hover: pick(0xE5E3D2, 0x27261F),
                primary: pick(0x5F5F52, 0xC8C7B7),
                on_primary: pick(0xFAF8E7, 0x404135),
                accent: pick(0x5F5F52, 0xC8C7B7),
                good: pick(0x4E6A52, 0x7E9E82),
                warn: pick(0x8C6F42, 0xC2A878),
                error: pick(0x8D5555, 0xCE8D8D),
                rose: pick(0x8D5555, 0xCE8D8D),
                rose_bg: pick(0xFFDAD9, 0x6A3839),
                series: [Color::TRANSPARENT; 6],
                space: DEFAULT_SPACE,
                radius: DEFAULT_RADII,
                icon: DEFAULT_ICONS,
                elevation: placeholder_elevation,
                interaction: placeholder_interaction,
            },
        };
        theme.elevation = if dark {
            ElevationTokens {
                card_y: 6.0,
                card_blur: 18.0,
                card_shadow: Color::BLACK.alpha(0.28),
                floating_y: 12.0,
                floating_blur: 34.0,
                floating_shadow: Color::BLACK.alpha(0.32),
            }
        } else {
            ElevationTokens {
                card_y: 2.0,
                card_blur: 10.0,
                card_shadow: theme.ink.alpha(0.035),
                floating_y: 12.0,
                floating_blur: 34.0,
                floating_shadow: Color::BLACK.alpha(0.13),
            }
        };
        theme.series = [
            theme.primary,
            theme.secondary,
            theme.muted,
            theme.good,
            theme.warn,
            theme.error,
        ];
        theme.interaction = InteractionTokens {
            hover: theme.fill,
            press: theme.hover,
            focus_ring: theme.accent,
        };
        theme
    }

    /// Approved Stitch density for the workspace; sign-in retains its existing treatment.
    pub fn compact_workspace(mut self) -> Self {
        self.compact = true;
        self.space = SpaceTokens {
            xs: 4.0,
            sm: 6.0,
            md: 8.0,
            xl: 12.0,
            xxl: 20.0,
        };
        self.radius = RadiusTokens {
            sm: 6.0,
            md: 8.0,
            lg: 10.0,
            card: 10.0,
            pill: DEFAULT_RADII.pill,
        };
        self.elevation.card_y = 1.0;
        self.elevation.card_blur = 6.0;
        self
    }

    pub fn accessibility(
        mut self,
        reduced_motion: bool,
        reduced_transparency: bool,
        contrast: bool,
    ) -> Self {
        self.reduced_motion = reduced_motion;
        self.solid = reduced_transparency || contrast;
        if contrast {
            self.secondary = self.ink;
            self.muted = self.ink;
            self.disabled_ink = self.ink.alpha(0.65);
            self.rail_icon = self.ink;
            self.rule = self.ink.alpha(0.55);
            self.strong_rule = self.rule;
            self.card_border = self.rule;
            self.canvas_border = self.rule;
            self.interaction.focus_ring = self.ink;
        }
        self
    }

    pub fn log(self) -> Self {
        let theme = ["studio", "paper", "stone"][self.preset];
        let dark = Self::new(&serde_json::json!({"theme":theme,"mode":"dark"}), true);
        Self {
            prose: dark.ink,
            ink: dark.ink,
            secondary: dark.secondary,
            muted: dark.muted,
            rule: dark.rule,
            primary: dark.primary,
            on_primary: dark.on_primary,
            syntax_keyword: dark.primary,
            syntax_literal: dark.warn,
            syntax_string: dark.good,
            interaction: dark.interaction,
            ..self
        }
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

    pub fn lifecycle_color(&self, state: &str) -> Color {
        match state {
            "completed" | "done" => self.good,
            "awaiting_input" | "awaiting_approval" | "needs_you" | "interrupted" => self.warn,
            "failed" => self.error,
            "cancelled" | "preparing" => self.secondary,
            _ => self.accent,
        }
    }

    pub fn lifecycle_label(state: &str) -> &'static str {
        match state {
            "preparing" => "Preparing",
            "working" | "active" => "Working",
            "awaiting_input" | "needs_you" => "Needs input",
            "awaiting_approval" => "Needs approval",
            "completed" | "done" => "Completed",
            "interrupted" => "Interrupted",
            "failed" => "Failed",
            "cancelled" => "Cancelled",
            _ => "Working",
        }
    }
}

pub fn label(value: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(value).font(style).color(color)
}

pub fn paragraph(value: impl Into<String>, color: Color) -> El {
    label(value, BODY, color).w_full().wrap_anywhere()
}

fn badge_text_color(color: Color, t: Theme) -> Color {
    // The badge tint is semantic decoration; its small text must remain readable
    // on every surface that can host a badge (including selected rows).
    let opacity = if t.dark { 0.14 } else { 0.10 };
    let contrast = |foreground: Color, background: Color| {
        let (fg, bg) = (foreground.luminance(), background.luminance());
        (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05)
    };
    if color == t.secondary
        || [t.canvas, t.card, t.well, t.selected]
            .iter()
            .any(|surface| contrast(color, surface.mix(color, opacity)) < 4.5)
    {
        t.row_ink
    } else {
        color
    }
}

pub fn badge(value: impl Into<String>, color: Color, t: Theme) -> El {
    let text_color = badge_text_color(color, t);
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
        header = header.child(label(detail, META, t.secondary).shrink_by(0.0));
    }
    header
}

pub fn hairline(t: Theme) -> El {
    el().w_full().h(1.0).shrink_by(0.0).fill(t.rule)
}

pub fn card(t: Theme) -> El {
    col()
        .w_full()
        .radius(t.radius.card)
        .fill(t.card)
        .border(1.0, t.card_border)
        .shadow(
            t.elevation.card_y,
            t.elevation.card_blur,
            t.elevation.card_shadow,
        )
}

pub fn space() -> El {
    el().grow(1.0)
}

// Workspace rails establish the outside column; workspace content starts one
// three-step gutter in. Individual surfaces can cap their readable measure.
pub const WORKSPACE_GUTTER: f32 = 24.0;
pub const WORKSPACE_TOP: f32 = 24.0;
pub const WORKSPACE_COLUMN_GAP: f32 = 24.0;

pub fn workspace_frame() -> El {
    col().w_full().min_w(0.0).px(WORKSPACE_GUTTER)
}

pub fn content(width: f32) -> El {
    col().w_full().max_w(width + 56.0).px(28.0)
}

pub fn button(title: impl Into<String>, t: Theme, primary: bool) -> El {
    let title = title.into();
    let fill = if primary { t.primary } else { t.card };
    let border = if primary { t.primary } else { t.rule };
    action(&title, t)
        .center()
        .h(if t.compact { 29.0 } else { 32.0 })
        .min_w(44.0)
        .px(if t.compact { 10.0 } else { 14.0 })
        .radius(t.radius.md)
        .fill(fill)
        .border(1.0, border)
        .hover_fill(if primary {
            fill.alpha(0.90)
        } else {
            t.interaction.hover
        })
        .press_fill(if primary {
            fill.alpha(0.80)
        } else {
            t.interaction.press
        })
        .child(label(
            title,
            LABEL,
            if primary { t.on_primary } else { t.ink },
        ))
}

fn primary_icon_frame(key: impl Into<String>, title: &str, t: Theme) -> El {
    icon_control(key, title.to_owned(), t)
        .size(44.0, 32.0)
        .fill(t.primary)
        .hover_fill(t.primary.alpha(0.90))
        .press_fill(t.primary.alpha(0.80))
}

pub fn catalog_primary_icon(key: impl Into<String>, title: &str, name: &str, t: Theme) -> El {
    primary_icon_frame(key, title, t).child(catalog_icon(name, t.icon.md, t.on_primary))
}

pub fn send_glyph(t: Theme, color: Color) -> El {
    rune::icon(&SEND_ICON, t.icon.md)
        .color(color)
        .a11y_hidden()
        .shrink_by(0.0)
}

pub fn primary_send(key: impl Into<String>, title: &str, t: Theme, enabled: bool) -> El {
    let control = primary_icon_frame(key, title, t)
        .fill(if enabled { t.primary } else { t.send_idle })
        .child(
            send_glyph(
                t,
                if enabled {
                    t.on_primary
                } else {
                    t.disabled_ink
                },
            )
            .key("email-send-plane"),
        )
        .disabled(!enabled)
        .press_on_return();
    if enabled && !t.reduced_motion {
        control.press_scale(0.97).press_motion(
            rune::tok::motion::INSTANT,
            rune::Curve::tween(0.12, rune::Easing::EASE_OUT),
        )
    } else {
        control
    }
}

pub fn ghost_icon(key: impl Into<String>, title: impl Into<String>, path: &str, t: Theme) -> El {
    icon_control(key, title.into(), t).child(icon_sized(
        path,
        t.icon.md,
        t.icon.stroke,
        t.secondary,
    ))
}

pub fn catalog_ghost_icon(
    key: impl Into<String>,
    title: impl Into<String>,
    name: &str,
    t: Theme,
) -> El {
    icon_control(key, title.into(), t).child(catalog_icon(name, t.icon.md, t.secondary))
}

pub fn attachment_icon(s: &State, t: Theme) -> El {
    let name = "paperclip";
    let key = "attach-files";
    let icon = crate::icon_motion::lookup(name).expect("catalog attachment icon");
    let glyph = if !t.reduced_motion && crate::settings::motion_active(s, key, name) {
        icon.play(
            t.icon.md,
            t.secondary,
            rune::AnimPlayback::play()
                .once()
                .speed(icon.period_ms as f32 / 180.0)
                .restart(s.settings_motion[key].token),
        )
        .key("attach-accepted-motion")
    } else {
        catalog_icon(name, t.icon.md, t.secondary).key("attach-still")
    };
    icon_control(key, "Add attachment".into(), t).child(glyph)
}

fn icon_control(key: impl Into<String>, title: String, t: Theme) -> El {
    el().key(key.into())
        .role("button")
        .help(title.clone())
        .label(title)
        .focusable(true)
        .focus_ring(1.0, 1.0, t.interaction.focus_ring)
        .cursor(Cursor::Pointer)
        .size(32.0, 32.0)
        .shrink_by(0.0)
        .center()
        .radius(7.0)
        .fill(Color::TRANSPARENT)
        .hover_fill(t.interaction.hover)
        .press_fill(t.interaction.press)
        .motion(motion::SNAPPY)
}

pub fn action(title: &str, t: Theme) -> El {
    crate::review_motion::interaction(
        row()
            .key(title.to_owned())
            .role("button")
            .label(title.to_owned())
            .focusable(true)
            .cursor(Cursor::Pointer)
            .radius(t.radius.sm)
            .items_center()
            .hover_fill(t.interaction.hover)
            .press_fill(t.interaction.press)
            .focus_ring(1.0, 1.0, t.interaction.focus_ring)
            .motion(motion::SNAPPY),
        t,
    )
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
        .checked(on)
        .help(title.to_owned())
        .size(40.0, 24.0)
        .radius(12.0)
        .fill(if on { t.primary } else { t.switch_off })
        .border(
            1.0,
            if on {
                Color::TRANSPARENT
            } else {
                t.strong_rule
            },
        )
        .hover_fill(if on { t.primary.alpha(0.90) } else { t.hover })
        .child(
            dot(Color::WHITE, 20.0)
                .key("thumb")
                .absolute(if on { 18.0 } else { 2.0 }, 2.0)
                .shadow(0.5, 2.0, Color::BLACK.alpha(0.16))
                .animate_layout()
                .motion(motion::SNAPPY),
        )
}
pub fn glass(base: El, t: Theme, radius: f32) -> El {
    glass_with_light_opacity(base, t, radius, 0.86)
}

pub fn glass_with_light_opacity(base: El, t: Theme, radius: f32, opacity: f32) -> El {
    let base = base.radius(radius);
    if t.solid {
        return base.fill(t.card).border(1.0, t.strong_rule);
    }
    base.system_material(rune::SystemMaterial::Glass)
        .backdrop_blur(16.0)
        .fill(t.floating.alpha(if t.dark { 0.91 } else { opacity }))
        .border(1.0, Color::WHITE.alpha(if t.dark { 0.23 } else { 0.85 }))
}

pub fn floating(t: Theme) -> El {
    glass(col(), t, 16.0).shadow(
        t.elevation.floating_y,
        t.elevation.floating_blur,
        t.elevation.floating_shadow,
    )
}

pub fn copy_icon(s: &State, block_id: &str, title: &str, t: Theme) -> El {
    let feedback = s.copied_blocks.get(block_id);
    let copied = feedback.is_some();
    let icon = crate::icon_motion::lookup(if copied { "check" } else { "copy" })
        .expect("catalog copy feedback icon");
    let glyph = if let Some(feedback) = feedback
        && feedback.motion_until.is_some()
        && !t.reduced_motion
    {
        icon.play(
            t.icon.md,
            t.primary,
            rune::AnimPlayback::play()
                .once()
                .speed(icon.period_ms as f32 / (crate::state::COPY_MOTION_SECONDS as f32 * 1_000.))
                .restart(feedback.token),
        )
        .key("copy-feedback-motion")
    } else {
        icon.still(t.icon.md, if copied { t.primary } else { t.secondary })
            .key(if copied {
                "copy-feedback-check"
            } else {
                "copy-feedback-idle"
            })
    };
    crate::review_motion::interaction(
        icon_control(title, (if copied { "Copied" } else { title }).to_owned(), t)
            .press_on_return()
            .child(glyph),
        t,
    )
}
pub fn confirmed_receipt_icon(s: &State, key: &str, size: f32, color: Color, t: Theme) -> El {
    let clip = "shield-check";
    let icon = crate::icon_motion::lookup(clip).expect("catalog confirmation icon");
    if !t.reduced_motion && crate::settings::motion_active(s, key, clip) {
        icon.play(
            size,
            color,
            rune::AnimPlayback::play()
                .once()
                .speed(icon.period_ms as f32 / 180.0)
                .restart(s.settings_motion[key].token),
        )
        .key("receipt-confirmed-motion")
    } else {
        catalog_icon(clip, size, color).key("receipt-confirmed-still")
    }
}

#[cfg(test)]
#[test]
fn log_confirmed_copy_ink_has_contrast_in_every_theme() {
    for preset in ["studio", "paper", "stone"] {
        for mode in ["light", "dark"] {
            let t = Theme::new(&serde_json::json!({"theme":preset,"mode":mode}), false).log();
            let (fg, bg) = (t.primary.luminance(), t.code.luminance());
            let contrast = (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05);
            assert!(contrast >= 4.5, "{preset} {mode}: {contrast}");
        }
    }
}

#[cfg(test)]
#[test]
fn active_small_metadata_and_tinted_badges_remain_legible() {
    for preset in ["studio", "paper", "stone"] {
        for mode in ["light", "dark"] {
            let t = Theme::new(&serde_json::json!({"theme":preset,"mode":mode}), false);
            let opacity = if t.dark { 0.14 } else { 0.10 };
            for surface in [t.canvas, t.card, t.well, t.selected] {
                let contrast = |fg: Color, bg: Color| {
                    let (fg, bg) = (fg.luminance(), bg.luminance());
                    (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05)
                };
                assert!(
                    contrast(t.secondary, surface) >= 4.5,
                    "{preset} {mode} metadata"
                );
                for color in [t.secondary, t.good, t.warn, t.error] {
                    let bg = surface.mix(color, opacity);
                    let ink = badge_text_color(color, t);
                    assert!(contrast(ink, bg) >= 4.5, "{preset} {mode} badge: {color:?}");
                }
            }
        }
    }
}

pub fn input(state: &State, key: impl Into<String>, hint: &str, t: Theme) -> El {
    let key = key.into();
    let empty = TextEdit::default();
    text_input(state.fields.get(&key).unwrap_or(&empty), BODY)
        .key(key.clone())
        .label(hint.to_owned())
        .placeholder(hint, t.secondary)
        .color(t.ink)
        .caret(t.ink, t.accent.alpha(0.24))
        .fill(t.well)
        .radius(t.radius.sm)
        .border(1.0, t.strong_rule)
        .focus_ring(1.0, 0.0, t.interaction.focus_ring)
        .px(10.0)
        .py(4.0)
        .min_h(30.0)
        .on_edit(move |s: &mut State| s.fields.entry(key.clone()).or_default())
}

pub fn catalog_icon(name: &str, size: f32, color: Color) -> El {
    crate::icon_motion::lookup(name)
        .expect("approved native catalog icon")
        .still(size, color)
        .shrink_by(0.0)
}

pub fn icon(path: &str, color: Color) -> El {
    icon_sized(path, DEFAULT_ICONS.md, DEFAULT_ICONS.stroke, color)
}

pub fn icon_sized(path: &str, size: f32, stroke: f32, color: Color) -> El {
    el().size(size, size).a11y_hidden().shrink_by(0.0).shape(
        Shape::new()
            .stroke_svg(path, stroke, LineCap::Round, color)
            .view_box(20.0, 20.0),
    )
}

pub fn dot(color: Color, size: f32) -> El {
    el().size(size, size)
        .shrink_by(0.0)
        .radius(size / 2.0)
        .fill(color)
}

pub fn icon_button(title: &str, glyph: El, t: Theme, active: bool) -> El {
    crate::review_motion::interaction(
        el().key(title.to_owned())
            .help(title.to_owned())
            .a11y_selected(active)
            .role("button")
            .label(title.to_owned())
            .focusable(true)
            .focus_ring(1.0, 1.0, t.interaction.focus_ring)
            .cursor(Cursor::Pointer)
            .size(36.0, 36.0)
            .center()
            .radius(8.0)
            .fill(if active { t.fill } else { Color::TRANSPARENT })
            .hover_fill(t.fill)
            .press_fill(t.hover)
            .motion(motion::SNAPPY)
            .child(glyph),
        t,
    )
}

/// Approved Bayer Drift, retained for explicitly decorated components.
pub fn dither_backdrop(t: Theme) -> El {
    crate::backdrop::effect(
        crate::backdrop::Effect::Bayer,
        t,
        1.,
        false,
        true,
        [0.5, 0.4],
    )
}

#[cfg(test)]
mod stitch_palette_tests {
    use super::*;
    #[test]
    fn approved_six_palettes_match_role_values() {
        let roles = [
            (
                "studio",
                "light",
                [
                    0xF1EEE4, 0xFEFCFA, 0xF7F3EB, 0xFFFFFF, 0x393831, 0x66645C, 0x828177, 0xBCB9AF,
                    0x5F5F52, 0x4E6A52, 0x8C6F42, 0x8D5555,
                ],
            ),
            (
                "studio",
                "dark",
                [
                    0x141310, 0x0F0E0C, 0x1A1A15, 0x20201A, 0xE9E5DA, 0xAEABA1, 0x77766D, 0x494840,
                    0xC8C7B7, 0x7E9E82, 0xC2A878, 0xCE8D8D,
                ],
            ),
            (
                "paper",
                "light",
                [
                    0xF4F4F1, 0xFFFFFF, 0xF8F8F6, 0xFFFFFF, 0x181816, 0x52524E, 0x787872, 0xB5B5AE,
                    0x1F1F1C, 0x3A5A40, 0x8A6220, 0x9E3B3B,
                ],
            ),
            (
                "paper",
                "dark",
                [
                    0x111110, 0x0B0B0A, 0x171715, 0x1E1E1C, 0xF5F5F2, 0xB0B0AA, 0x767670, 0x464642,
                    0xEFECE6, 0x7FA886, 0xCFA65C, 0xD98484,
                ],
            ),
            (
                "stone",
                "light",
                [
                    0xECEFF2, 0xF8FAFC, 0xF1F4F7, 0xFFFFFF, 0x1E242B, 0x525D6A, 0x7A8694, 0xB0B9C3,
                    0x3B4958, 0x42685B, 0x8E6E3E, 0x964E54,
                ],
            ),
            (
                "stone",
                "dark",
                [
                    0x111418, 0x0C0E11, 0x161A20, 0x1D2229, 0xE4E9EF, 0x9DA7B3, 0x687380, 0x3E4650,
                    0xC2CCD6, 0x759F90, 0xC4A56E, 0xCC858B,
                ],
            ),
        ];
        for (name, mode, expected) in roles {
            let t = Theme::new(&serde_json::json!({"theme":name,"mode":mode}), false);
            assert_eq!(
                [
                    t.rail,
                    t.canvas,
                    t.well,
                    t.card,
                    t.ink,
                    t.secondary,
                    t.muted,
                    t.disabled_ink,
                    t.primary,
                    t.good,
                    t.warn,
                    t.error
                ],
                expected.map(hex_color),
                "{name} {mode}"
            );
        }
    }
}
