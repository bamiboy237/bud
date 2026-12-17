use std::sync::OnceLock;

use rune::tok::{TextStyle, motion};
use rune::{
    Color, Cursor, El, ElementShader, ImageFilter, LineCap, Pixels, ShaderSpec, Shape, TextEdit,
    col, el, row, text, text_input,
};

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
pub const HERO: TextStyle = TextStyle::new(32.0, 500.0).tracking(-0.64).lh(38.0);
pub const MARKDOWN_WEIGHT: f32 = 500.0;
pub const CHEVRON: &str = "M5 8l5 5 5-5";
pub const ICON_UP: &str = "M10 16V4 M5.5 8.5L10 4l4.5 4.5";
pub const ICON_DOWN: &str = "M10 4v12 M5.5 11.5L10 16l4.5-4.5";
pub const ICON_FORWARD: &str = "M7.5 4.5l5.5 5.5-5.5 5.5";
pub const ICON_EDIT: &str = "M4 16l1-4 8.5-8.5 3 3L8 15z M12 5l3 3";
pub const ICON_MORE: &str = "M4 10h.2 M10 10h.2 M16 10h.2";
pub const ICON_CLOSE: &str = "M5 5l10 10 M15 5L5 15";
pub const ICON_PLUS: &str = "M10 4v12 M4 10h12";
pub const ICON_OPEN: &str = "M8 4H4v12h12v-4 M10 10l6-6 M10.5 4H16v5.5";
pub const ICON_COPY: &str = "M7 7h10v10H7z M13 5V3H3v10h2";
pub const ICON_BACK: &str = "M12.5 4.5L7 10l5.5 5.5";
pub const CHECK: &str = "M4.75 10.5L8.25 14L15.25 6.5";
pub const ICON_SEND: &str = "M17 3L3 8.75L9.25 10.75L11.25 17L17 3Z M9.25 10.75L17 3";
pub const ICON_MAIL: &str = "M2.75 7C2.75 5.76 3.76 4.75 5 4.75H15C16.24 4.75 17.25 5.76 17.25 7V13C17.25 14.24 16.24 15.25 15 15.25H5C3.76 15.25 2.75 14.24 2.75 13V7Z M3.5 6.25L10 10.75L16.5 6.25";
pub const ICON_CALENDAR: &str = "M3.25 6.5C3.25 5.26 4.26 4.25 5.5 4.25H14.5C15.74 4.25 16.75 5.26 16.75 6.5V14.5C16.75 15.74 15.74 16.75 14.5 16.75H5.5C4.26 16.75 3.25 15.74 3.25 14.5V6.5Z M3.25 8.25H16.75 M7 2.75V5.25 M13 2.75V5.25";
pub const ICON_CHECK_CIRCLE: &str =
    "M16.75 10a6.75 6.75 0 1 1-13.5 0 6.75 6.75 0 0 1 13.5 0Z M7.25 10.25L9.25 12.25L13 8";
pub const ICON_CLOCK: &str =
    "M16.75 10a6.75 6.75 0 1 1-13.5 0 6.75 6.75 0 0 1 13.5 0Z M10 6.5V10L12.5 11.5";
pub const ICON_COMMENT: &str = "M3.75 6.5C3.75 5.12 4.87 4 6.25 4H13.75C15.13 4 16.25 5.12 16.25 6.5V11.5C16.25 12.88 15.13 14 13.75 14H8.5L4.75 16.5V13.6C4.12 13.14 3.75 12.37 3.75 11.5V6.5Z";
pub const ICON_VIDEO: &str = "M2.75 7.5C2.75 6.4 3.65 5.5 4.75 5.5H10.5C11.6 5.5 12.5 6.4 12.5 7.5V12.5C12.5 13.6 11.6 14.5 10.5 14.5H4.75C3.65 14.5 2.75 13.6 2.75 12.5V7.5Z M12.5 8.75L16.75 6.5V13.5L12.5 11.25";
pub const ICON_SIDEBAR: &str = "M2.75 6.25C2.75 4.87 3.87 3.75 5.25 3.75H14.75C16.13 3.75 17.25 4.87 17.25 6.25V13.75C17.25 15.13 16.13 16.25 14.75 16.25H5.25C3.87 16.25 2.75 15.13 2.75 13.75V6.25Z M7.75 3.75V16.25";
pub const ICON_COMPOSE: &str = "M11 4.25H5.75C4.65 4.25 3.75 5.15 3.75 6.25V14.25C3.75 15.35 4.65 16.25 5.75 16.25H13.75C14.85 16.25 15.75 15.35 15.75 14.25V9 M9.25 10.75L15.75 4.25";
pub const ICON_SLIDERS: &str = "M3.75 6.5H16.25 M3.75 13.5H16.25 M9.5 6.5a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z M14.5 13.5a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z";
pub const ICON_FILE: &str = "M5.25 3.5h5.5l4 4v9h-9.5z M10.75 3.5v4h4";
pub const ICON_FOLDER: &str = "M3.25 5.75h4.5l1.5 1.75h7.5v8.75H3.25z";
pub const ICON_IMAGE: &str =
    "M3.5 5h13v10h-13z M6.75 8.5a1 1 0 1 0 0 .01 M4.5 13.5l3.5-3.2 2.5 2.3 2-1.8 3 2.7";
pub const ICON_ALERT: &str = "M10 3.75l6.75 12H3.25z M10 8.5v3.25 M10 14v.1";
pub const ICON_REFRESH: &str = "M15.75 10a5.75 5.75 0 1 1-1.6-3.98 M15.75 4.25v2.75h-2.75";
pub const ICON_UNDO: &str = "M6.5 7.5H12a4 4 0 1 1 0 8H8.5 M6.5 7.5l2.5-2.5 M6.5 7.5l2.5 2.5";
pub const ICON_LOCK: &str = "M5.5 9.25h9v7h-9z M7.25 9.25V7a2.75 2.75 0 1 1 5.5 0v2.25";
pub const ICON_USER: &str =
    "M10 9.75a2.75 2.75 0 1 0 0-5.5 2.75 2.75 0 0 0 0 5.5z M4.75 16.25a5.25 5.25 0 0 1 10.5 0";

#[derive(Clone, Copy)]
pub struct SpaceTokens {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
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
    lg: 16.0,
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
    pub compact: bool,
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
                compact: false,
                reduced_motion: false,
                rail: pick(0xF3F0EA, 0x0E0E0B),
                canvas: pick(0xFDFDFC, 0x141412),
                canvas_border: pick(0xE5E2DC, 0x2A2A24),
                rail_icon: pick(0x5F5E5A, 0x8A8882),
                card: pick(0xFFFFFF, 0x1E1E1B),
                card_border: pick(0xE5E2DC, 0x31312D),
                tint_header: pick(0xF3F0EA, 0x252521),
                solid: false,
                well: pick(0xF8F7F4, 0x191916),
                code: hex_color(0x18181B),
                code_border: hex_color(0x303036),
                floating: pick(0xFFFFFF, 0x1B1B18),
                user_bubble: pick(0xEAE7DF, 0x31312D),
                send_idle: pick(0xE8E5DF, 0x31312D),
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
                selected: pick(0xF3F0EA, 0x252521),
                hover: pick(0xEAE7DF, 0x31312D),
                primary: pick(0x1C1B1B, 0xD8D4C8),
                on_primary: pick(0xFDFDFC, 0x141412),
                accent: pick(0x1C1B1B, 0xD8D4C8),
                good: pick(0x2F6846, 0x4ADE9F),
                warn: pick(0x9A6315, 0xD4A14A),
                error: pick(0xA54453, 0xEC7C8A),
                rose: pick(0xA54453, 0xEC7C8A),
                rose_bg: pick(0xF9E4E7, 0x4C242A),
                series: [
                    pick(0x3B6EF5, 0x5B86FA),
                    pick(0x2F6846, 0x4ADE9F),
                    pick(0x9A6315, 0xD4A14A),
                    pick(0x6E648F, 0x9C92BD),
                    pick(0x5F5E5A, 0xADABA5),
                    pick(0xA54453, 0xEC7C8A),
                ],
                space: DEFAULT_SPACE,
                radius: DEFAULT_RADII,
                icon: DEFAULT_ICONS,
                elevation: placeholder_elevation,
                interaction: placeholder_interaction,
            },
            "stone" => Self {
                dark,
                compact: false,
                reduced_motion: false,
                rail: pick(0xF5F4F2, 0x0C0C0E),
                canvas: pick(0xFFFFFF, 0x141416),
                canvas_border: pick(0xE6E6E2, 0x222226),
                rail_icon: pick(0x6B6A66, 0x8A8A92),
                card: pick(0xFFFFFF, 0x1A1A1D),
                card_border: pick(0xE6E6E2, 0x26262A),
                tint_header: pick(0xF1F4FA, 0x1D1F28),
                solid: false,
                well: pick(0xF7F7F5, 0x111114),
                code: hex_color(0x18181B),
                code_border: hex_color(0x303036),
                floating: pick(0xFFFFFF, 0x18181B),
                user_bubble: pick(0xEAE9E4, 0x29292E),
                send_idle: pick(0xEBEBE7, 0x29292E),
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
                selected: pick(0xF4F3F0, 0x202024),
                hover: pick(0xEAE9E4, 0x29292E),
                primary: pick(0x161615, 0xF2F2F5),
                on_primary: pick(0xFFFFFF, 0x111113),
                accent: pick(0x3B6EF5, 0x4F7DF9),
                good: pick(0x2F6846, 0x4ADE9F),
                warn: pick(0x9A6315, 0xD4A14A),
                error: pick(0xB42318, 0xF87171),
                rose: pick(0x935858, 0xF87171),
                rose_bg: pick(0xFBE9E8, 0x4A2226),
                series: [
                    pick(0x3B6EF5, 0x4F7DF9),
                    pick(0x2F6846, 0x4ADE9F),
                    pick(0x9A6315, 0xD4A14A),
                    pick(0x6D5FC7, 0x9A8DF0),
                    pick(0x6B6A66, 0x9898A0),
                    pick(0xB42318, 0xF87171),
                ],
                space: DEFAULT_SPACE,
                radius: DEFAULT_RADII,
                icon: DEFAULT_ICONS,
                elevation: placeholder_elevation,
                interaction: placeholder_interaction,
            },
            _ => Self {
                dark,
                compact: false,
                reduced_motion: false,
                rail: pick(0xF5F4F2, 0x1A1A15),
                canvas: pick(0xF7F7F5, 0x0F0E0C),
                canvas_border: pick(0xE6E6E2, 0x2D2C24),
                rail_icon: pick(0x66645C, 0xAEABA1),
                card: pick(0xFFFFFF, 0x1A1A15),
                card_border: pick(0xE6E6E2, 0x2D2C24),
                tint_header: pick(0xFAF6F4, 0x201E1B),
                solid: false,
                well: pick(0xF7F7F5, 0x20201A),
                code: hex_color(0x18181B),
                code_border: hex_color(0x303036),
                floating: pick(0xFCFCFA, 0x1A1A15),
                user_bubble: pick(0xECEBE6, 0x3C3C36),
                send_idle: pick(0xE5E4DF, 0x3C3C36),
                switch_off: pick(0xECE8DD, 0x494840),
                syntax_keyword: pick(0x4E6280, 0x9FB2CF),
                syntax_string: pick(0x4E6A52, 0x90B094),
                syntax_literal: pick(0x8C6F42, 0xC2A878),
                ink: pick(0x393831, 0xE9E5DA),
                row_ink: pick(0x393831, 0xE9E5DA),
                prose: pick(0x393831, 0xDDD9CD),
                emphasis: pick(0x20201B, 0xFAF8E7),
                secondary: pick(0x66645C, 0xAEABA1),
                muted: pick(0x66645C, 0xA09F93),
                rule: pick(0xECECE8, 0x2B2A23),
                strong_rule: pick(0xBCB9AF, 0x494840),
                fill: pick(0xEFECE5, 0x27261F),
                selected: pick(0xE5E3D2, 0x47483B),
                hover: pick(0xE5E2DA, 0x302F27),
                primary: pick(0x5F5F52, 0xC8C7B7),
                on_primary: pick(0xFAF8E7, 0x404135),
                accent: pick(0x5E6847, 0xC8C7B7),
                good: pick(0x4E6A52, 0x7E967E),
                warn: pick(0x8C6F42, 0xC2A878),
                error: pick(0x8D5555, 0xCE8D8D),
                rose: pick(0x8D5555, 0xCE8D8D),
                rose_bg: pick(0xFFDAD9, 0x6A3839),
                series: [
                    pick(0x5F6E82, 0x8FA3BD),
                    pick(0x4E6A52, 0x7E967E),
                    pick(0x8C6F42, 0xC2A878),
                    pick(0x746B7D, 0xA89DB3),
                    pick(0x58585F, 0xAEABA1),
                    pick(0x8D5555, 0xCE8D8D),
                ],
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
            lg: 10.0,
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

    pub fn aether_sheet(mut self) -> Self {
        if !self.dark {
            self.rail = hex_color(0xF7F3EB);
            self.canvas = self.card;
            self.selected = self.card;
            self.canvas_border = self.strong_rule.alpha(0.7);
            self.rule = self.canvas_border;
        }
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
        Self {
            prose: hex_color(0xF4F4F5),
            ink: hex_color(0xF4F4F5),
            secondary: hex_color(0xD4D4D8),
            muted: hex_color(0xB4B4BD),
            rule: hex_color(0x353539),
            syntax_keyword: hex_color(0x9EBFFF),
            syntax_literal: hex_color(0xF7CD95),
            syntax_string: hex_color(0xABE0BD),
            interaction: InteractionTokens {
                hover: Color::WHITE.alpha(0.10),
                press: Color::WHITE.alpha(0.16),
                focus_ring: self.accent,
            },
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

pub fn primary_icon(key: impl Into<String>, title: &str, path: &str, t: Theme) -> El {
    icon_control(key, title.to_owned(), t)
        .size(44.0, 32.0)
        .fill(t.primary)
        .hover_fill(t.primary.alpha(0.90))
        .press_fill(t.primary.alpha(0.80))
        .child(icon_sized(path, t.icon.md, t.icon.stroke, t.on_primary))
}

pub fn primary_send(key: impl Into<String>, title: &str, t: Theme, enabled: bool) -> El {
    let control = primary_icon(key, title, ICON_SEND, t)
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
        .fill(if on { t.good } else { t.switch_off })
        .border(
            1.0,
            if on {
                Color::TRANSPARENT
            } else {
                t.strong_rule
            },
        )
        .hover_fill(if on { t.good.alpha(0.90) } else { t.hover })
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

pub fn copy_icon(copied: bool, title: &str, t: Theme) -> El {
    ghost_icon(
        title,
        if copied { "Copied" } else { title },
        if copied { CHECK } else { ICON_COPY },
        t,
    )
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
        .radius(t.radius.sm)
        .border(1.0, t.strong_rule)
        .focus_ring(1.0, 0.0, t.interaction.focus_ring)
        .px(10.0)
        .py(4.0)
        .min_h(30.0)
        .on_edit(move |s: &mut State| s.fields.entry(key.clone()).or_default())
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

pub fn icon_button(title: &str, path: &str, t: Theme, active: bool) -> El {
    crate::review_motion::interaction(
        el().key(title.to_owned())
            .help(title.to_owned())
            .a11y_selected(active)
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
            .child(icon(path, if active { t.ink } else { t.rail_icon })),
        t,
    )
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
