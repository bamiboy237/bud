use rune::{Color, El, Key, KeyEvent, Mods, TextEdit, Tx, col, text_input};
use serde_json::json;

use crate::{
    state::{Page, State},
    theme::{BODY, LABEL, META, Theme, action, floating, hairline, icon, label, space},
};

const SEARCH: &str = "M13.7 8.5a5.2 5.2 0 1 1-10.4 0 5.2 5.2 0 0 1 10.4 0Z M12.4 12.4l4.2 4.2";
const PLUS: &str = "M10 4v12 M4 10h12";
const SUN: &str = "M10 5.5a4.5 4.5 0 1 1 0 9 4.5 4.5 0 0 1 0-9Z M10 2v1 M10 17v1 M2 10h1 M17 10h1";

#[derive(Clone, Copy)]
enum Command {
    Open(Page),
    NewChat,
    PrimaryChat,
    Appearance(&'static str, &'static str),
}

type Entry = (&'static str, &'static str, &'static str, Command);

const COMMANDS: [Entry; 12] = [
    ("Home", "⌘1", crate::HOME, Command::Open(Page::Home)),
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
    ("New chat", "", PLUS, Command::NewChat),
    ("Primary chat", "", crate::CHAT, Command::PrimaryChat),
    (
        "Theme: Stone",
        "",
        SUN,
        Command::Appearance("theme", "stone"),
    ),
    (
        "Theme: Studio",
        "",
        SUN,
        Command::Appearance("theme", "studio"),
    ),
    (
        "Theme: Paper",
        "",
        SUN,
        Command::Appearance("theme", "paper"),
    ),
    (
        "Mode: System",
        "",
        SUN,
        Command::Appearance("mode", "system"),
    ),
    ("Mode: Light", "", SUN, Command::Appearance("mode", "light")),
    ("Mode: Dark", "", SUN, Command::Appearance("mode", "dark")),
];

fn matches(s: &State, query: &str) -> Vec<Entry> {
    let query = query.to_ascii_lowercase();
    let query: Vec<_> = query
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect();
    let mut entries: Vec<_> = COMMANDS
        .into_iter()
        .filter_map(|entry| {
            if matches!(entry.3, Command::PrimaryChat) && s.session == s.primary_session {
                return None;
            }
            if query.is_empty() {
                return Some((0, entry));
            }
            let name = entry.0.to_ascii_lowercase();
            let mut chars = name
                .chars()
                .filter(|ch| ch.is_ascii_alphanumeric())
                .enumerate();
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

fn run(s: &mut State, command: Command) {
    s.palette = None;
    match command {
        Command::Open(page) => {
            s.onboarding_open = false;
            s.navigate(page);
        }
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
        s.model_menu = None;
        if s.palette.take().is_none() {
            s.palette = Some((TextEdit::default(), 0));
            tx.focus("palette-query", false);
        }
        return true;
    }
    let Some((edit, selection)) = &s.palette else {
        return false;
    };
    if event.mods != Mods::default() {
        return false;
    }
    let choices = matches(s, &edit.text);
    match event.key {
        Key::Escape => s.palette = None,
        Key::Down | Key::Up if !choices.is_empty() => {
            let count = choices.len();
            let next = if event.key == Key::Down {
                (selection + 1) % count
            } else {
                (selection + count - 1) % count
            };
            if let Some((_, index)) = &mut s.palette {
                *index = next;
            }
        }
        Key::Enter => {
            if let Some(entry) = choices.get(*selection) {
                run(s, entry.3);
            }
        }
        Key::Down | Key::Up => {}
        _ => return false,
    }
    true
}

pub fn view(s: &State, t: Theme, edit: &TextEdit, selection: usize) -> El {
    let choices = matches(s, &edit.text);
    let mut list = col().padding(6.0).gap(1.0);
    if choices.is_empty() {
        list = list.child(
            label("No commands found", LABEL, t.secondary)
                .px(10.0)
                .py(8.0),
        );
    }
    list = list.children(choices.into_iter().enumerate().map(
        |(index, (name, shortcut, path, cmd))| {
            let active = index == selection;
            action(name, t)
                .w_full()
                .h(23.0)
                .px(9.0)
                .gap(9.0)
                .a11y_selected(active)
                .fill(if active { t.hover } else { Color::TRANSPARENT })
                .child(icon(path, t.rail_icon).size(14.0, 14.0))
                .child(label(name, LABEL, if active { t.ink } else { t.row_ink }))
                .child(space())
                .child(label(shortcut, META, t.muted))
                .on_press(move |s: &mut State| run(s, cmd))
        },
    ));
    let height = if s.session == s.primary_session {
        320.0
    } else {
        344.0
    };
    col()
        .key("palette-layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(Color::BLACK.alpha(0.42))
        .transition(rune::Transition::opacity())
        .child(
            col().h(height).child(
                floating(t)
                    .key("command-palette")
                    .w(422.0)
                    .role("dialog")
                    .label("Command palette")
                    .modal(true, |s: &mut State| s.palette = None)
                    .child(
                        rune::row()
                            .w_full()
                            .items_center()
                            .gap(9.0)
                            .px(14.0)
                            .h(44.0)
                            .child(icon(SEARCH, t.muted))
                            .child(
                                text_input(edit, BODY)
                                    .key("palette-query")
                                    .autofocus()
                                    .label("Search commands")
                                    .single_line()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .color(t.ink)
                                    .placeholder("Search commands…", t.muted)
                                    .caret(t.ink, t.accent.alpha(0.24))
                                    .on_edit_opt(|s: &mut State| {
                                        s.palette.as_mut().map(|(edit, _)| edit)
                                    })
                                    .on_input_change(|s: &mut State, _| {
                                        if let Some((_, selection)) = &mut s.palette {
                                            *selection = 0;
                                        }
                                    }),
                            )
                            .child(label("esc", META, t.muted)),
                    )
                    .child(hairline(t))
                    .child(list),
            ),
        )
}

pub fn preview(s: &mut State) {
    crate::home::preview(s);
    s.palette = Some((TextEdit::default(), 0));
}
