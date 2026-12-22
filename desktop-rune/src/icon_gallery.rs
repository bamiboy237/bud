//! The Component Gallery's searchable, paged native icon workbench.
use rune::{AnimPlayback, Cursor, El, col, el, row};

use crate::{
    icon_motion::{self, MotionIcon},
    state::State,
    theme::{BODY, CARD_HEAD, META, Theme, button, ghost_icon, input, label},
};

pub const MODE: &str = "gallery-motion-icons";
pub const SEARCH: &str = "gallery-motion-search-field";
const PREV: &str = "M12.5 4.5L7 10l5.5 5.5";
const NEXT: &str = "M7.5 4.5L13 10l-5.5 5.5";
const PICKS: &[&str] = &[
    "send",
    "search",
    "bell",
    "calendar",
    "check",
    "settings",
    "folder-open",
    "paperclip",
    "mail",
    "sparkles",
];
const PLAY: &str = "M7 4.5l8 5.5-8 5.5z";
pub const SPARK: &str = "M10 2.5l1.9 5.6 5.6 1.9-5.6 1.9-1.9 5.6-1.9-5.6L2.5 10l5.6-1.9z";

pub struct Preview {
    selected: String,
    query: String,
    page: usize,
    replay: u64,
    slow: bool,
    playing: bool,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            selected: "send".into(),
            query: String::new(),
            page: 0,
            replay: 0,
            slow: false,
            playing: false,
        }
    }
}

impl Preview {
    pub fn select(&mut self, name: &str) {
        self.selected = name.to_owned();
        self.play();
    }

    fn stop(&mut self) {
        self.playing = false;
    }

    pub fn play(&mut self) {
        self.replay = self.replay.wrapping_add(1);
        self.playing = true;
    }
}

fn locate(query: &str) -> Vec<&'static MotionIcon> {
    let q = query.to_ascii_lowercase();
    let mut hits: Vec<_> = icon_motion::catalog()
        .icons
        .iter()
        .filter(|icon| {
            q.split_whitespace().all(|part| {
                icon.name.contains(part) || icon.tags.iter().any(|tag| tag.contains(part))
            })
        })
        .collect();
    if q.is_empty() {
        hits.sort_by_key(|icon| {
            PICKS
                .iter()
                .position(|&name| name == icon.name)
                .unwrap_or(PICKS.len())
        });
    } else {
        hits.sort_by_key(|icon| (icon.name != q, !icon.name.starts_with(&q)));
    }
    hits
}

pub fn view(s: &State, t: Theme, width: f32) -> El {
    let model = &s.icon_preview;
    let query = s
        .fields
        .get(SEARCH)
        .map(|e| e.text.as_str())
        .unwrap_or("")
        .trim();
    let shown = locate(query);
    let cols = if width < 600. { 6 } else { 10 };
    let page_size = cols * 4;
    let pages = shown.len().div_ceil(page_size).max(1);
    let page = if query == model.query {
        model.page.min(pages - 1)
    } else {
        0
    };
    let selected = icon_motion::catalog_lookup(&model.selected).expect("default catalog icon");
    let is_slow = model.slow;
    let mut grid = col().key("motion-icon-grid").w_full().gap(4.);
    for (row_index, icons) in shown
        .iter()
        .skip(page * page_size)
        .take(page_size)
        .copied()
        .collect::<Vec<_>>()
        .chunks(cols)
        .enumerate()
    {
        let mut line = row()
            .key(format!("motion-grid-row-{row_index}"))
            .w_full()
            .gap(4.);
        for icon in icons {
            let chosen = icon.name == selected.name;
            let name = icon.name.as_str();
            let cell = el()
                .key(format!("gallery-icon-{name}"))
                .grow(1.)
                .w(0.)
                .min_w(0.)
                .h(42.)
                .center()
                .radius(t.radius.sm)
                .role("button")
                .help(name)
                .label(name)
                .focusable(true)
                .press_on_return()
                .cursor(Cursor::Pointer)
                .focus_ring(1., 1., t.interaction.focus_ring)
                .fill(if chosen { t.interaction.press } else { t.well })
                .hover_fill(t.interaction.hover)
                .child(icon.still(20., if chosen { t.ink } else { t.secondary }))
                .on_press(move |s: &mut State| {
                    s.icon_preview.select(name);
                    if t.reduced_motion {
                        s.icon_preview.playing = false;
                    }
                });
            line = line.child(cell);
        }
        // An incomplete last row has the same cell widths as the full rows.
        for index in icons.len()..cols {
            line = line.child(
                el().key(format!("motion-empty-{index}"))
                    .grow(1.)
                    .w(0.)
                    .min_w(0.)
                    .h(42.)
                    .a11y_hidden(),
            );
        }
        grid = grid.child(line);
    }
    if shown.is_empty() {
        grid = grid.child(label("No icons match that search.", BODY, t.secondary).py(12.));
    }

    let controls = row()
        .w_full()
        .items_center()
        .gap(8.)
        .child(input(s, SEARCH, "Search icons by name or use", t).grow(1.))
        .child(
            ghost_icon("gallery-icon-prev", "Previous icon page", PREV, t)
                .disabled(page == 0)
                .press_on_return()
                .on_press(move |s: &mut State| set_page(s, page.saturating_sub(1))),
        )
        .child(label(format!("{} / {pages}", page + 1), META, t.secondary))
        .child(
            ghost_icon("gallery-icon-next", "Next icon page", NEXT, t)
                .disabled(page + 1 >= pages)
                .press_on_return()
                .on_press(move |s: &mut State| set_page(s, page + 1)),
        );

    let image = if model.playing && !t.reduced_motion {
        selected
            .play(
                72.,
                t.ink,
                AnimPlayback::play()
                    .once()
                    .speed(if is_slow { 0.5 } else { 1. })
                    .restart(model.replay),
            )
            .key("gallery-motion-clip")
    } else if t.reduced_motion {
        selected
            .still(72., t.ink)
            .key("gallery-motion-reduced")
            .on_mount(|s: &mut State, _| s.icon_preview.stop())
    } else {
        selected.still(72., t.ink).key("gallery-motion-still")
    };
    let inspector = row()
        .key("gallery-icon-inspector")
        .w_full()
        .items_center()
        .gap(14.)
        .px(12.)
        .py(9.)
        .fill(t.well)
        .radius(t.radius.md)
        .child(
            el().key("gallery-icon-preview")
                .size(92., 92.)
                .shrink_by(0.)
                .center()
                .child(image),
        )
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(4.)
                .child(label(&selected.name, CARD_HEAD, t.ink).wrap_anywhere())
                .child(
                    label(
                        if t.reduced_motion {
                            "Reduce Motion is on."
                        } else {
                            &selected.description
                        },
                        META,
                        t.secondary,
                    )
                    .wrap_anywhere(),
                ),
        )
        .child(
            button(if is_slow { "0.5×" } else { "1×" }, t, false)
                .key("gallery-icon-speed")
                .disabled(t.reduced_motion)
                .help("Toggle slow playback")
                .on_press(move |s: &mut State| {
                    if !t.reduced_motion {
                        // Rune preserves the current clip position when only speed changes.
                        s.icon_preview.slow = !s.icon_preview.slow;
                    }
                }),
        )
        .child(
            ghost_icon("gallery-icon-replay", "Replay animation", PLAY, t)
                .disabled(t.reduced_motion)
                .press_on_return()
                .on_press(move |s: &mut State| {
                    if !t.reduced_motion {
                        s.icon_preview.play();
                    }
                }),
        );

    col()
        .key("motion-icons")
        .on_mount(|s: &mut State, _| s.icon_preview.stop())
        .w_full()
        .gap(8.)
        .child(inspector)
        .child(controls)
        .child(grid)
        .child(label(
            format!(
                "{} icons · Lucide {}",
                shown.len(),
                icon_motion::catalog().version
            ),
            META,
            t.secondary,
        ))
}

fn set_page(s: &mut State, page: usize) {
    s.icon_preview.page = page;
    s.icon_preview.query = s
        .fields
        .get(SEARCH)
        .map(|e| e.text.trim().to_owned())
        .unwrap_or_default();
}

pub fn preview(s: &mut State) {
    crate::gallery::preview_dark(s);
    s.flags.insert(MODE.into());
}

pub fn preview_light(s: &mut State) {
    crate::gallery::preview_light(s);
    s.flags.insert(MODE.into());
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, TextEdit};

    #[test]
    fn gallery_filters_pages_and_plays_with_accessible_controls() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                crate::gallery::preview_dark(&mut s);
                s
            })
            .headless_runtime((960., 600.), Env::default());
        rt.frame(0.);
        rt.click("gallery-toggle-icons");
        assert!(rt.state.flags.contains(MODE));
        assert_eq!(rt.state.icon_preview.selected, "send");
        rt.click("gallery-icon-next");
        assert_eq!(rt.state.icon_preview.page, 1);
        rt.update(|s, _| {
            s.fields.insert(SEARCH.into(), TextEdit::new("bell"));
        });
        rt.frame(0.);
        assert_eq!(locate("bell")[0].name, "bell");
        rt.click("gallery-icon-bell");
        assert_eq!(rt.state.icon_preview.selected, "bell");
        assert!(rt.state.icon_preview.playing);
        let replay = rt.state.icon_preview.replay;
        rt.click("gallery-icon-speed");
        assert!(rt.state.icon_preview.slow);
        assert_eq!(
            rt.state.icon_preview.replay, replay,
            "speed does not restart playback"
        );
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        let replay = rt.state.icon_preview.replay;
        rt.click("gallery-icon-replay");
        assert_eq!(rt.state.icon_preview.replay, replay);
        rt.click("gallery-toggle-mode");
        assert!(!rt.state.flags.contains(MODE));
    }

    #[test]
    fn gallery_grid_and_header_fit_a_narrow_window() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s
            })
            .headless_runtime((320., 630.), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        for key in [
            "gallery-toggle-theme",
            "gallery-icon-grid",
            "gallery-icon-inspector",
            SEARCH,
        ] {
            let ([x, _, w, _], _) = rt
                .presented(if key == "gallery-icon-grid" {
                    "motion-icon-grid"
                } else {
                    key
                })
                .unwrap();
            assert!(x >= 0. && w > 0. && x + w <= 320.5, "{key}: {x}+{w}");
        }
    }
}
