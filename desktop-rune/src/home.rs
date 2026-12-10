use chrono::{DateTime, Local};
use rune::{El, TextEdit, col, row};
use serde_json::json;

use crate::{
    chat,
    state::{Page, State, items, string},
    theme::{
        BODY, HERO, LABEL, META, ROW_TITLE, Theme, button, card, content, dot, hairline, icon,
        label,
    },
};

const CALENDAR: &str = "M4 5h12v11H4z M4 8h12 M7 3v4 M13 3v4";
const ARROW: &str = "M4 10h12 M11 5l5 5-5 5";

pub fn view(s: &State, t: Theme) -> El {
    let home = s.doc("home");
    let greeting = home["greeting"].as_str().unwrap_or("Welcome to Bud.");
    let next = &home["next_event"];
    let mut body = content(592.0).pt(62.0).gap(16.0);
    let date = home["now_iso"]
        .as_str()
        .and_then(|iso| DateTime::parse_from_rfc3339(iso).ok())
        .map_or_else(
            || Local::now().format("%A, %B %-d").to_string(),
            |time| time.format("%A, %B %-d").to_string(),
        );
    body = body.child(
        col()
            .gap(6.0)
            .pb(7.0)
            .child(label(date, META, t.muted))
            .child(label(greeting, HERO, t.ink).w_full().wrap()),
    );

    let mut schedule =
        card(t)
            .padding(14.0)
            .gap(10.0)
            .child(label("Next on your calendar", LABEL, t.secondary));
    if next.is_null() {
        schedule = schedule.child(label("Nothing else scheduled today.", BODY, t.prose));
    } else {
        let time = DateTime::parse_from_rfc3339(string(next, "start_iso"))
            .ok()
            .map(|time| time.with_timezone(&Local).format("%-I:%M %p").to_string());
        let mut detail = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(label(string(next, "title"), ROW_TITLE, t.row_ink).wrap());
        let location = string(next, "location");
        if !location.is_empty() {
            detail = detail.child(label(location, META, t.muted).wrap());
        }
        schedule = schedule.child(
            row()
                .w_full()
                .items_center()
                .gap(11.0)
                .child(icon(CALENDAR, t.rail_icon))
                .child(detail)
                .child(label(time.unwrap_or_default(), META, t.muted)),
        );
    }
    body = body.child(schedule);

    let mut attention = card(t)
        .clip_rounded(10.0)
        .child(label("Needs you", LABEL, t.secondary).px(14.0).pt(14.0));
    let needs = items(&home["needs_you"]);
    if needs.is_empty() {
        attention = attention.child(
            label("You’re all caught up.", BODY, t.prose)
                .px(14.0)
                .pt(10.0)
                .pb(14.0),
        );
    } else {
        for (index, item) in needs.iter().enumerate() {
            if index > 0 {
                attention = attention.child(col().px(14.0).child(hairline(t)));
            }
            let title = string(item, "title");
            let mut detail = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(label(title, ROW_TITLE, t.row_ink).wrap());
            let subtitle = string(item, "subtitle");
            if !subtitle.is_empty() {
                detail = detail.child(label(subtitle, META, t.muted).wrap());
            }
            attention = attention.child(
                row()
                    .key(string(item, "id"))
                    .w_full()
                    .px(14.0)
                    .pt(10.0)
                    .pb(14.0)
                    .gap(11.0)
                    .items_center()
                    .role("button")
                    .label(title)
                    .focusable(true)
                    .focus_ring(1.0, -1.0, t.accent)
                    .cursor(rune::Cursor::Pointer)
                    .hover_fill(t.hover)
                    .press_fill(t.strong_rule)
                    .motion(rune::tok::motion::SNAPPY)
                    .child(dot(t.accent, 6.0).mx(5.0))
                    .child(detail)
                    .child(icon(ARROW, t.secondary))
                    .on_press(|s: &mut State| s.open_chat(Some(s.primary_session.clone()))),
            );
        }
    }
    body = body.child(attention);

    let suggestions = items(&home["suggested"]);
    let mut layout = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .child(crate::scroll(body));
    if !suggestions.is_empty() {
        layout = layout.child(
            content(592.0)
                .pb(10.0)
                .child(
                    row()
                        .w_full()
                        .gap(7.0)
                        .flex_wrap()
                        .children(suggestions.iter().map(|suggestion| {
                            let prompt = string(suggestion, "prompt").to_owned();
                            button(string(suggestion, "title"), t, false).on_press(
                                move |s: &mut State, tx: &mut rune::Tx| {
                                    s.draft = TextEdit::new(&prompt);
                                    tx.focus("draft", false);
                                },
                            )
                        })),
                ),
        );
    }
    layout.child(chat::composer(s, t))
}

pub fn preview(s: &mut State) {
    s.session = "preview".into();
    s.primary_session = s.session.clone();
    s.docs
        .insert("settings", json!({"default_model": "gpt-6-luna"}));
    s.page = Page::Home;
    s.docs.insert("home", json!({
        "greeting": "Good afternoon, King.",
        "now_iso": "2026-12-10T13:18:00-06:00",
        "next_event": {"title": "Northwind project sync", "start_iso": "2026-12-10T14:00:00-06:00", "location": "Google Meet"},
        "needs_you": [{"id":"approval:preview", "title":"Review an email to Priya Nair", "subtitle":"Northwind milestone check-in"}],
        "suggested": [
            {"title":"Read a project file","prompt":"Summarize the key files in my workspace."},
            {"title":"Set a timer","prompt":"Remind me in 15 minutes to check back in."}
        ]
    }));
}
