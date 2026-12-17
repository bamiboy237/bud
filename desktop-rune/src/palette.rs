use rune::{Color, El, Key, KeyEvent, Mods, TextEdit, Tx, col, text_input};
use serde_json::json;

use crate::{
    review_motion,
    state::{Page, State, Tab, items, string},
    theme::{BODY, LABEL, META, Theme, action, floating, hairline, icon, label, space},
};

const SEARCH: &str = "M14.25 9a5.25 5.25 0 1 1-10.5 0 5.25 5.25 0 0 1 10.5 0Z M13 13l3.5 3.5";
const DISPLAY: &str = "M3 4h14v10H3z M10 14v3 M7 17h6";
const MOON: &str = "M16.5 12A7 7 0 0 1 8 3.5a7 7 0 1 0 8.5 8.5Z";
const SWATCH: &str = "M3 4h5v10a2.5 2.5 0 1 1-5 0z M8 9l5-5 3 3-8 8 M11 12h6v5H6";
const SUN: &str = "M10 5.5a4.5 4.5 0 1 1 0 9 4.5 4.5 0 0 1 0-9Z M10 2v1 M10 17v1 M2 10h1 M17 10h1";

#[derive(Clone)]
enum Command {
    Open(Page),
    Setting(Tab),
    Routine(String),
    Result(String),
    Review(String),
    NewChat,
    PrimaryChat,
    Conversation(String),
    Appearance(&'static str, &'static str),
}

type Entry = (String, &'static str, &'static str, Command);
const COMMANDS: [(&str, &str, &str, Command); 13] = [
    ("Home", "⌘1", crate::HOME, Command::Open(Page::Home)),
    (
        "Browser",
        "",
        "M3 4h14v12H3z M3 8h14 M6 6h1",
        Command::Open(Page::Browser),
    ),
    ("Chat", "⌘2", crate::CHAT, Command::Open(Page::Chat)),
    (
        "Routines",
        "⌘3",
        crate::ROUTINES,
        Command::Open(Page::Routines),
    ),
    (
        "Settings",
        "⌘,",
        crate::SETTINGS,
        Command::Open(Page::Settings),
    ),
    ("New chat", "", crate::theme::ICON_COMPOSE, Command::NewChat),
    ("Primary chat", "", crate::CHAT, Command::PrimaryChat),
    (
        "Theme: Stone",
        "",
        SWATCH,
        Command::Appearance("theme", "stone"),
    ),
    (
        "Theme: Studio",
        "",
        SWATCH,
        Command::Appearance("theme", "studio"),
    ),
    (
        "Theme: Paper",
        "",
        SWATCH,
        Command::Appearance("theme", "paper"),
    ),
    (
        "Mode: System",
        "",
        DISPLAY,
        Command::Appearance("mode", "system"),
    ),
    ("Mode: Light", "", SUN, Command::Appearance("mode", "light")),
    ("Mode: Dark", "", MOON, Command::Appearance("mode", "dark")),
];

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Chats,
    Pages,
    Actions,
    People,
    Routines,
    Settings,
    Results,
}

const FILTERS: [Filter; 8] = [
    Filter::All,
    Filter::Chats,
    Filter::Actions,
    Filter::Pages,
    Filter::People,
    Filter::Routines,
    Filter::Settings,
    Filter::Results,
];

impl Filter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Chats => "Threads",
            Self::Actions => "Actions",
            Self::Pages => "Pages",
            Self::People => "People",
            Self::Routines => "Routines",
            Self::Settings => "Settings",
            Self::Results => "Results",
        }
    }

    fn cycle(self, reverse: bool) -> Self {
        let index = FILTERS.iter().position(|f| *f == self).unwrap();
        FILTERS[(index + if reverse { FILTERS.len() - 1 } else { 1 }) % FILTERS.len()]
    }
}

impl Command {
    fn filter(&self) -> Filter {
        match self {
            Self::Open(_) => Filter::Pages,
            Self::NewChat | Self::PrimaryChat | Self::Appearance(_, _) => Filter::Actions,
            Self::Conversation(_) => Filter::Chats,
            Self::Setting(_) => Filter::Settings,
            Self::Routine(_) => Filter::Routines,
            Self::Review(_) => Filter::People,
            Self::Result(_) => Filter::Results,
        }
    }
}

fn destinations(s: &State) -> Vec<Entry> {
    let mut entries: Vec<Entry> = [
        ("General preferences", Tab::General),
        ("Appearance", Tab::Appearance),
        ("Shortcuts", Tab::Shortcuts),
        ("Integrations", Tab::Integrations),
        ("Permissions", Tab::Permissions),
        ("Memory", Tab::Memory),
        ("Computers", Tab::Computers),
    ]
    .into_iter()
    .map(|(title, tab)| {
        (
            title.to_owned(),
            "Settings",
            crate::SETTINGS,
            Command::Setting(tab),
        )
    })
    .collect();
    for record in items(&s.doc("routines")["routines"]) {
        let id = string(record, "routine_id");
        if !id.is_empty() {
            entries.push((
                string(record, "title").to_owned(),
                "Routine",
                crate::ROUTINES,
                Command::Routine(id.to_owned()),
            ));
        }
    }
    for card in &s.snapshot.pending_approvals {
        let id = string(card, "approval_id");
        if id.is_empty() || s.snoozed.contains(&format!("approval:{id}")) {
            continue;
        }
        let to = &card["args"]["to"];
        for person in to
            .as_str()
            .into_iter()
            .chain(items(to).iter().filter_map(|v| v.as_str()))
            .filter(|v| !v.is_empty())
        {
            entries.push((
                person.to_owned(),
                "Recipient",
                crate::theme::ICON_MAIL,
                Command::Review(id.to_owned()),
            ));
        }
    }
    for result in &s.snapshot.surfaces {
        let id = string(result, "surface_id");
        if !id.is_empty() && matches!(string(result, "surface"), "" | "chat" | "both") {
            entries.push((
                string(result, "title").to_owned(),
                "Result",
                crate::theme::ICON_FILE,
                Command::Result(id.to_owned()),
            ));
        }
    }
    entries
}

fn matches(s: &State, query: &str) -> Vec<Entry> {
    let query = query.to_lowercase();
    let query: Vec<_> = query.chars().filter(|ch| ch.is_alphanumeric()).collect();
    let mut entries: Vec<_> = COMMANDS
        .into_iter()
        .map(|(name, hint, path, cmd)| (name.to_owned(), hint, path, cmd))
        .chain(
            crate::state::items(&s.doc("sessions")["conversations"])
                .iter()
                .filter_map(|conv| {
                    let id = crate::state::string(conv, "session_id");
                    let title = crate::state::string(conv, "title");
                    (!id.is_empty()).then(|| {
                        (
                            if title.is_empty() {
                                "Untitled chat"
                            } else {
                                title
                            }
                            .to_owned(),
                            "Chat",
                            crate::CHAT,
                            Command::Conversation(id.to_owned()),
                        )
                    })
                }),
        )
        .chain(destinations(s))
        .filter_map(|entry| {
            if matches!(entry.3, Command::Open(Page::Browser))
                && !crate::state::browser_active(s.doc("browser/view"))
                && !s
                    .snapshot
                    .transcript
                    .iter()
                    .any(|turn| !turn.browser_frames.is_empty())
                && !s
                    .snapshot
                    .pending_setup
                    .iter()
                    .any(|v| v["capability"] == "browser")
            {
                return None;
            }
            if s.filter != Filter::All && entry.3.filter() != s.filter {
                return None;
            }
            if matches!(entry.3, Command::PrimaryChat) && s.session == s.primary_session {
                return None;
            }
            if query.is_empty() {
                return Some((0, entry));
            }
            let name = entry.0.to_lowercase();
            let mut chars = name.chars().filter(|ch| ch.is_alphanumeric()).enumerate();
            let start = chars.find(|(_, ch)| ch == &query[0])?.0;
            let mut end = start;
            for ch in &query[1..] {
                end = chars.find(|(_, current)| current == ch)?.0;
            }
            Some((start + (end - start + 1 - query.len()) * 2, entry))
        })
        .collect();
    entries.sort_by_key(|(score, _)| *score);
    entries.into_iter().map(|(_, entry)| entry).collect()
}

fn run(s: &mut State, command: Command, tx: &mut Tx) {
    s.palette = None;
    match command {
        Command::Open(page) => {
            s.onboarding_open = false;
            s.navigate(page);
        }
        Command::Setting(tab) => {
            s.tab = tab;
            s.navigate(Page::Settings);
        }
        Command::Routine(id) => {
            crate::routines::open(s, &id);
            tx.focus("routine-back", true);
            tx.animated();
        }
        Command::Review(id) => {
            s.navigate(Page::Chat);
            // A grouped request can be collapsed; its interactive row still exists.
            let row = format!("review-row-{id}");
            tx.scroll_into_view(format!("review-{id}"));
            tx.scroll_into_view(&row);
            tx.focus(row, true);
        }
        Command::Result(id) => {
            s.navigate(Page::Chat);
            tx.scroll_into_view(format!("result-{id}"));
        }
        Command::Conversation(id) => s.open_chat(Some(id)),
        Command::NewChat => s.open_chat(None),
        Command::PrimaryChat => s.open_chat(Some(s.primary_session.clone())),
        Command::Appearance(key, value) => {
            crate::settings::patch(s, json!({"appearance": {(key): value}}))
        }
    }
}

pub fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.cmd
        && !event.mods.alt
        && !event.mods.ctrl
        && !event.mods.shift
        && event.is_command('k')
    {
        if tx.key_repeat() {
            return true;
        }
        if s.palette.take().is_none() {
            s.filter = Filter::All;
            s.palette = Some((TextEdit::default(), 0));
            tx.animated();
            tx.focus("palette-query", false);
        }
        return true;
    }
    false
}

fn visible_selection(selection: usize, count: usize) -> usize {
    selection.min(count.saturating_sub(1))
}

fn query_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some((edit, selection)) = &s.palette else {
        return false;
    };
    if event.mods != Mods::default()
        && !(event.key == Key::Tab
            && event.mods
                == Mods {
                    shift: true,
                    ..Default::default()
                })
    {
        return false;
    }
    let choices = matches(s, &edit.text);
    match event.key {
        Key::Tab => select_filter(s, tx, s.filter.cycle(event.mods.shift)),
        Key::Escape => s.palette = None,
        Key::Down | Key::Up if !choices.is_empty() => {
            let count = choices.len();
            let selection = visible_selection(*selection, count);
            let next = if event.key == Key::Down {
                (selection + 1) % count
            } else if selection == 0 {
                count - 1
            } else {
                selection - 1
            };
            if let Some((_, index)) = &mut s.palette {
                *index = next;
                tx.scroll_into_view(format!("command-{next}"));
            }
        }
        Key::Down | Key::Up => {}
        _ => return false,
    }
    true
}

fn select_filter(s: &mut State, tx: &mut Tx, filter: Filter) {
    s.filter = filter;
    if let Some((_, index)) = &mut s.palette {
        *index = 0;
    }
    tx.focus("palette-query", false);
    tx.scroll_into_view("command-0");
}

pub fn view(s: &State, t: Theme, edit: &TextEdit, selection: usize) -> El {
    let light = |hex| rune::color::hex(hex).expect("Stitch color");
    let rule = if t.dark {
        t.rule
    } else {
        light("#BCB9AF").alpha(0.70)
    };
    let paper = if t.dark { t.card } else { Color::WHITE };
    let selected = if t.dark { t.selected } else { light("#F7F3EB") };
    let scrim = if t.dark {
        Color::BLACK.alpha(0.35)
    } else {
        light("#393831").alpha(0.15)
    };
    let choices = matches(s, &edit.text);
    let selection = visible_selection(selection, choices.len());
    let show_recents = edit.text.is_empty() && s.filter == Filter::All && !choices.is_empty();
    let result_height = 30.0;
    let result_gap = 2.0;
    let list_padding = 6.0;
    let visible_rows = choices.len().clamp(1, 7) as f32;
    let list_height = 2.0 * list_padding
        + visible_rows * result_height
        + (visible_rows - 1.0) * result_gap
        + if show_recents { 21.0 + result_gap } else { 0.0 };
    let mut list = col().padding(list_padding).gap(result_gap);
    if show_recents {
        list = list.child(label("Recents", META, t.secondary).px(8.0).pt(3.0));
    }
    if choices.is_empty() {
        list = list.child(label("No results", LABEL, t.secondary).px(10.0).py(8.0));
    }
    list = list.children(choices.into_iter().enumerate().map(
        |(index, (name, shortcut, path, cmd))| {
            let active = index == selection;
            action(&name, t)
                .key(format!("command-{index}"))
                .w_full()
                .h(result_height)
                .px(8.0)
                .gap(8.0)
                .a11y_selected(active)
                .fill(if active { selected } else { Color::TRANSPARENT })
                .child(icon(path, if active { t.primary } else { t.secondary }).size(16.0, 16.0))
                .child(
                    label(name, LABEL, if active { t.ink } else { t.row_ink })
                        .min_w(0.0)
                        .truncate_fade(),
                )
                .child(space())
                .child(label(shortcut, META, t.secondary))
                .on_press(move |s: &mut State, tx: &mut Tx| run(s, cmd.clone(), tx))
        },
    ));
    let line = || hairline(Theme { rule, ..t });
    let filters = rune::row()
        .w_full()
        .scroll_x()
        .items_center()
        .gap(3.0)
        .px(12.0)
        .py(5.0)
        .label("Filter results")
        .role("tablist")
        .children(FILTERS.map(|filter| {
            let name = filter.label();
            let active = filter == s.filter;
            action(name, t)
                .role("tab")
                .a11y_selected(active)
                .focusable(false)
                .shrink_by(0.0)
                .px(8.0)
                .h(24.0)
                .fill(if active { t.ink } else { Color::TRANSPARENT })
                .child(label(name, META, if active { paper } else { t.secondary }))
                .on_press(move |s: &mut State, tx: &mut Tx| select_filter(s, tx, filter))
        }));
    let overlay = col()
        .key("palette-layer")
        .transition(rune::Transition::none())
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .items_center()
        .pt(64.0)
        .px(72.0)
        .pb(16.0)
        .fill(scrim);
    let overlay = if t.solid {
        overlay
    } else {
        overlay.backdrop_blur(4.0)
    };
    let panel = floating(t)
        .key("command-palette")
        .w_full()
        .max_w(700.0)
        .min_h(0.0)
        .shrink()
        .radius(12.0)
        .fill(paper.alpha(if t.solid { 1.0 } else { 0.95 }))
        .border(1.0, rule)
        .role("dialog")
        .label("Command palette")
        .modal(true, |s: &mut State| s.palette = None)
        .focus_return("Commands")
        .child(
            rune::row()
                .w_full()
                .items_center()
                .gap(8.0)
                .px(12.0)
                .h(40.0)
                .shrink_by(0.0)
                .child(icon(SEARCH, t.primary))
                .child(
                    text_input(edit, BODY)
                        .key("palette-query")
                        .autofocus()
                        .label("Find anything")
                        .single_line()
                        .grow(1.0)
                        .min_w(0.0)
                        .color(t.ink)
                        .placeholder("Find anything...", t.secondary)
                        .caret(t.ink, t.accent.alpha(0.24))
                        .on_edit_opt(|s: &mut State| s.palette.as_mut().map(|(edit, _)| edit))
                        .on_input_key(query_key)
                        .on_submit(|s: &mut State, tx| {
                            if let Some((edit, selection)) = &s.palette {
                                let choices = matches(s, &edit.text);
                                if let Some(entry) =
                                    choices.get(visible_selection(*selection, choices.len()))
                                {
                                    run(s, entry.3.clone(), tx);
                                }
                            }
                        })
                        .on_input_change(|s: &mut State, tx| {
                            tx.scroll_into_view("command-0");
                            if let Some((_, selection)) = &mut s.palette {
                                *selection = 0;
                            }
                        }),
                ),
        )
        .child(line())
        .child(filters.shrink_by(0.0))
        .child(line())
        .child(
            col()
                .w_full()
                .min_h(0.0)
                .max_h(list_height)
                .shrink()
                .scroll(rune::ScrollSpec::default())
                .child(list),
        )
        .child(line())
        .child(
            rune::row()
                .w_full()
                .justify_end()
                .shrink_by(0.0)
                .px(12.0)
                .py(5.0)
                .fill(selected.alpha(0.65))
                .child(
                    label(
                        "Tab Switch tabs   ·   ↑↓ Navigate   ·   ↵ Open   ·   Esc Close",
                        META,
                        t.secondary,
                    )
                    .min_w(0.0)
                    .truncate_fade(),
                ),
        );
    overlay.child(review_motion::reveal_without_exit(panel, t))
}

pub fn preview(s: &mut State) {
    crate::home::preview(s);
    s.palette = Some((TextEdit::default(), 0));
}

#[test]
fn command_palette_keeps_seven_results_and_shortcuts_visible_on_the_compact_window() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    let ([x, y, width, height], _) = rt.presented("command-palette").unwrap();
    assert!(x >= 60.0 && width <= 576.0 && y + height <= 500.0);
    let ([_, result_y, _, result_height], _) = rt.presented("command-6").unwrap();
    assert!(result_y + result_height < y + height);
}

#[test]
fn typed_search_targets_real_records_and_filters() {
    let mut state = State::default();
    crate::routines::preview(&mut state);
    state
        .snapshot
        .surfaces
        .push(json!({"surface_id":"guide","title":"Travel notes","surface":"chat"}));
    for (kind, query, name) in [
        (Filter::Routines, "weekly", "Weekly project brief"),
        (Filter::Settings, "perm", "Permissions"),
        (Filter::People, "jord", "jordan.lee@northwind.com"),
        (Filter::Results, "trav", "Travel notes"),
        (Filter::Pages, "hom", "Home"),
        (Filter::Actions, "new", "New chat"),
        (Filter::Chats, "hand", "Northwind handoff"),
    ] {
        state.filter = kind;
        let found = matches(&state, query);
        assert_eq!(found[0].0, name);
        assert!(found.iter().all(|entry| entry.3.filter() == kind));
    }
    assert_eq!(Filter::All.cycle(true), Filter::Results);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Env;

    #[test]
    fn a_live_update_can_shorten_results_without_stranding_return() {
        let mut rt = crate::app()
            .init(|| {
                let mut state = State::default();
                crate::routines::preview(&mut state);
                state.filter = Filter::Routines;
                state.palette = Some((TextEdit::default(), 2));
                state
            })
            .headless_runtime((720.0, 510.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        assert!(rt.find("command-2").is_some());
        rt.update(|state, _| {
            state.docs.get_mut("routines").unwrap()["routines"]
                .as_array_mut()
                .unwrap()
                .truncate(1);
        });
        rt.frame(0.0);
        assert!(rt.find("command-2").is_none());
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert!(rt.state.palette.is_none());
        assert_eq!(rt.state.doc("routine-detail")["id"], "daily");
        assert_eq!(rt.presented_focus_key(), Some("routine-back"));
        assert!(!rt.state.busy);
    }

    #[test]
    fn finding_a_recipient_reveals_its_collapsed_review_row() {
        let mut rt = crate::app()
            .init(|| {
                let mut state = State::default();
                crate::chat::preview_review(&mut state, "awaiting-approval");
                state.snapshot.pending_approvals[1] = json!({
                    "approval_id":"fixture-calendar","tool":"send_email",
                    "args":{"to":"morgan@example.com","subject":"Status","body":"Status is unchanged."}
                });
                state.filter = Filter::People;
                state.palette = Some((TextEdit::new("morgan"), 0));
                state
            })
            .headless_runtime((720.0, 510.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        assert!(rt.find("command-0").is_some());
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert!(rt.state.palette.is_none());
        assert_eq!(
            rt.presented_focus_key(),
            Some("review-row-fixture-calendar")
        );
        assert!(rt.find("review-disclosure-fixture-calendar").is_none());
        assert!(!rt.state.sending);
    }

    #[test]
    fn palette_enter_is_interruptible_and_typing_does_not_remount_it() {
        for reduced in [false, true] {
            let mut rt = crate::app()
                .init(|| {
                    let mut state = State::default();
                    crate::home::preview(&mut state);
                    state
                })
                .on_key_capture(crate::shortcut)
                .headless_runtime((1120.0, 780.0), Env::default());
            rt.set_system_reduced_motion(reduced);
            rt.frame(0.0);
            let open = KeyEvent {
                key: Key::Command('k'),
                mods: Mods {
                    cmd: true,
                    ..Default::default()
                },
            };

            rt.key(open.clone());
            rt.frame(1.0 / 60.0);
            let (_, opacity) = rt.presented("command-palette").unwrap();
            if reduced {
                assert!(opacity > 0.99);
            } else {
                assert!(opacity < 0.99, "opening should not snap");
            }
            assert_eq!(rt.presented_focus_key(), Some("palette-query"));

            rt.key(KeyEvent {
                key: Key::Text("c".into()),
                mods: Mods::default(),
            });
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.palette.as_ref().unwrap().0.text, "c");
            assert_eq!(rt.presented_focus_key(), Some("palette-query"));

            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.palette.is_none());
            assert!(rt.find("command-palette").is_none());
            rt.key(open);
            rt.frame(1.0 / 60.0);
            assert!(rt.state.palette.as_ref().unwrap().0.text.is_empty());
            assert!(rt.duplicate_keys().is_empty());
        }
    }
}

#[test]
fn empty_palette_does_not_activate_or_close_on_return() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s.palette = Some((TextEdit::new("no-such-bud-command-79f345a"), 50));
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    assert!(rt.find("command-0").is_none());
    for key in [Key::Down, Key::Up, Key::Enter] {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert!(rt.state.palette.is_some());
    }
    assert_eq!(rt.presented_focus_key(), Some("palette-query"));
    assert!(!rt.state.busy && !rt.state.sending);
}

#[test]
fn holding_command_k_does_not_toggle_the_palette_repeatedly() {
    let mut rt = crate::app()
        .init(|| {
            let mut state = State::default();
            crate::home::preview(&mut state);
            state
        })
        .on_key_capture(crate::shortcut)
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.frame(0.0);
    let mods = Mods {
        cmd: true,
        ..Mods::default()
    };
    let command = KeyEvent {
        key: Key::Command('k'),
        mods,
    };
    rt.key(command.clone());
    rt.frame(0.0);
    assert!(rt.state.palette.is_some());
    for _ in 0..3 {
        rt.repeat_key(command.clone());
        rt.frame(0.0);
        assert!(rt.state.palette.is_some());
    }
    rt.key(command.clone());
    rt.frame(0.0);
    assert!(rt.state.palette.is_none());
    rt.repeat_key(command);
    rt.frame(0.0);
    assert!(rt.state.palette.is_none());
}
