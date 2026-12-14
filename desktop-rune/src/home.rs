use chrono::{DateTime, Local};
use rune::tok::TextStyle;
use rune::{El, TextEdit, col, row};
use serde_json::{Value, json};

use crate::{
    chat,
    state::{Page, State, items, string},
    theme::{BODY, HERO, LABEL, META, Theme, button, card, content, icon, label, space},
};

const CALENDAR: &str = "M4 5h12v11H4z M4 8h12 M7 3v4 M13 3v4";
const MAIL: &str = "M3.5 5.5h13v9h-13z M4 6l6 4.5L16 6";
const DOCUMENT: &str = "M5 3.5h6l4 4v9H5z M11 3.5v4h4 M7.5 11h5 M7.5 13.5h5";
const CARD_TITLE: TextStyle = TextStyle::new(16.0, 550.0).lh(22.0);
const DAY: TextStyle = TextStyle::new(21.0, 550.0).tracking(-0.5).lh(22.0);

pub fn view(s: &State, t: Theme) -> El {
    let home = s.doc("home");
    let greeting = home["greeting"].as_str().unwrap_or("Welcome to Bud.");
    let mut body = content(592.0).pt(36.0).gap(11.0);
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

    if let Some(next) = home.get("next_event") {
        body = body.child(schedule(next, t));
    }
    let needs = items(&home["needs_you"]);
    let approvals = &s.snapshot.pending_approvals;
    if needs.is_empty() && approvals.is_empty() {
        if home.get("needs_you").is_some() {
            body = body.child(label("You’re all caught up.", BODY, t.secondary));
        }
    } else {
        body = body.children(approvals.iter().map(|approval| review(approval, t)));
        body = body.children(
            needs
                .iter()
                .filter(|item| {
                    s.session != s.primary_session
                        || !approvals.iter().any(|approval| {
                            string(item, "id").strip_prefix("approval:")
                                == approval["approval_id"].as_str()
                        })
                })
                .map(|item| {
                    review_card(
                        string(item, "id"),
                        string(item, "title"),
                        string(item, "subtitle"),
                        "",
                        DOCUMENT,
                        t,
                    )
                    .child(review_action(
                        string(item, "title"),
                        t,
                        |s: &mut State, _: &mut rune::Tx| {
                            s.open_chat(Some(s.primary_session.clone()));
                        },
                    ))
                }),
        );
    }

    let mut home_surfaces: Vec<&Value> = Vec::new();
    for item in items(&home["surfaces"])
        .iter()
        .chain(s.snapshot.surfaces.iter())
        .filter(|item| matches!(string(item, "surface"), "home" | "both"))
    {
        let sid = string(item, "surface_id");
        if sid.is_empty() {
            continue;
        }
        if let Some(pos) = home_surfaces
            .iter()
            .position(|prev| string(prev, "surface_id") == sid)
        {
            home_surfaces[pos] = item;
        } else {
            home_surfaces.push(item);
        }
    }
    body = body.children(
        home_surfaces
            .into_iter()
            .map(|surface| crate::components::render_surface(s, surface, t)),
    );

    if home.get("next_event").is_none() && needs.is_empty() && approvals.is_empty() {
        body = body.child(
            card(t)
                .key("home-ambient")
                .clip_rounded(12.0)
                .h(84.0)
                .child(crate::theme::dither_backdrop(t))
                .child(
                    rune::col()
                        .padding(16.0)
                        .gap(4.0)
                        .child(label("Workspace ready", LABEL, t.ink))
                        .child(label("Ask Bud anything below.", META, t.secondary)),
                ),
        );
    }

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

fn schedule(event: &Value, t: Theme) -> El {
    let start = DateTime::parse_from_rfc3339(string(event, "start_iso"))
        .ok()
        .map(|start| start.with_timezone(&Local));
    let mut stamp = col()
        .size(48.0, 48.0)
        .shrink_by(0.0)
        .center()
        .radius(7.0)
        .fill(t.well)
        .border(1.0, t.rule);
    if let Some(start) = start {
        stamp = stamp
            .child(label(start.format("%b").to_string(), META, t.secondary))
            .child(label(start.format("%-d").to_string(), DAY, t.ink));
    } else {
        stamp = stamp.child(icon(CALENDAR, t.secondary));
    }
    let title = field(event, "title").unwrap_or(if event.is_null() {
        "Nothing else scheduled today."
    } else {
        "Untitled event"
    });
    let mut detail = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(label(title, CARD_TITLE, t.ink).w_full().wrap().max_lines(2));
    if let Some(location) = field(event, "location") {
        detail = detail.child(label(location, META, t.secondary).w_full().truncate_fade());
    }
    let mut line = row()
        .w_full()
        .items_center()
        .gap(12.0)
        .child(stamp)
        .child(detail);
    if let Some(start) = start {
        line = line
            .child(label(start.format("%-I:%M %p").to_string(), LABEL, t.secondary).shrink_by(0.0));
    }
    card(t).padding(13.0).child(line)
}

fn field<'a>(object: &'a Value, name: &str) -> Option<&'a str> {
    object[name]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn review_text(approval: &Value) -> (&str, &str, &str, &str) {
    let tool = string(approval, "tool");
    let args = &approval["args"];
    let preview = &approval["preview"];
    let email = match tool {
        "GMAIL_SEND_EMAIL" | "gmail_send_email" | "send_email" => "Send email",
        "GMAIL_CREATE_EMAIL_DRAFT" | "draft_reply" => "Save email draft",
        "GMAIL_REPLY_TO_THREAD" => "Reply to email",
        _ => {
            return (
                field(args, "question")
                    .filter(|_| tool == "ask_user")
                    .unwrap_or("Action needs review"),
                "",
                "",
                DOCUMENT,
            );
        }
    };
    let title = field(args, "subject")
        .or_else(|| field(preview, "subject"))
        .unwrap_or(email);
    let source = match field(preview, "source") {
        Some("gmail") => "Gmail",
        Some("simulation") => "Simulated email",
        _ => "Email",
    };
    let body = field(preview, "proposed_body_text")
        .or_else(|| {
            (tool == "draft_reply")
                .then(|| field(args, "body"))
                .flatten()
        })
        .unwrap_or_default();
    (title, source, body, MAIL)
}

fn review(approval: &Value, t: Theme) -> El {
    let id = string(approval, "approval_id");
    let (title, source, body, glyph) = review_text(approval);
    let target = format!("approval-{id}");
    review_card(id, title, source, body, glyph, t).child(review_action(
        title,
        t,
        move |s: &mut State, tx: &mut rune::Tx| {
            s.navigate(Page::Chat);
            tx.scroll_key_to(&target, 20.0);
        },
    ))
}

fn review_card(id: &str, title: &str, source: &str, body: &str, glyph: &str, t: Theme) -> El {
    let mut detail = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(label(title, CARD_TITLE, t.ink).w_full().wrap().max_lines(2));
    if !source.is_empty() {
        detail = detail.child(label(source, META, t.secondary).w_full().truncate_fade());
    }
    let mut review = card(t).key(format!("review-{id}")).child(
        row()
            .w_full()
            .items_center()
            .gap(11.0)
            .px(14.0)
            .py(10.0)
            .child(
                col()
                    .size(32.0, 32.0)
                    .shrink_by(0.0)
                    .center()
                    .radius(7.0)
                    .fill(t.well)
                    .border(1.0, t.rule)
                    .child(icon(glyph, t.secondary)),
            )
            .child(detail),
    );
    if !body.is_empty() {
        review = review.child(
            col()
                .w_full()
                .px(15.0)
                .pt(12.0)
                .pb(4.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], t.rule)
                .child(label(body, BODY, t.prose).w_full().wrap().max_lines(4)),
        );
    }
    review
}

fn review_action(title: &str, t: Theme, open: impl Fn(&mut State, &mut rune::Tx) + 'static) -> El {
    row()
        .w_full()
        .px(15.0)
        .pt(6.0)
        .pb(12.0)
        .child(space())
        .child(
            button("Review", t, false)
                .label(format!("Review: {title}"))
                .on_press(open),
        )
}

pub fn preview(s: &mut State) {
    s.session = "preview".into();
    s.primary_session = s.session.clone();
    s.docs
        .insert("settings", json!({"default_model": "gpt-6-luna"}));
    s.page = Page::Home;
    let mut home_doc = json!({
        "greeting": "Good afternoon, King.",
        "now_iso": "2026-12-10T13:18:00-06:00",
        "next_event": {"title": "Northwind project sync", "start_iso": "2026-12-10T14:00:00-06:00", "location": "Google Meet"},
        "needs_you": [{"id":"approval:preview", "title":"Review an email to Priya Nair", "subtitle":"Northwind milestone check-in"}],
        "suggested": [
            {"title":"Read a project file","prompt":"Summarize the key files in my workspace."},
            {"title":"Set a timer","prompt":"Remind me in 15 minutes to check back in."}
        ]
    });
    if let Some(surface) = crate::components::gallery_surfaces().into_iter().next() {
        home_doc["surfaces"] = json!([surface]);
    }
    s.docs.insert("home", home_doc);
}
