use chrono::{DateTime, Local};
use rune::tok::TextStyle;
use rune::{El, Span, TextEdit, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    actions::{ComponentAction, dispatch},
    cards, components,
    state::{Page, State, items, string},
    theme::{
        BODY, CARD_HEAD, CHECK, HERO, ICON_CALENDAR, ICON_CHECK_CIRCLE, ICON_CLOCK, ICON_COMMENT,
        ICON_MAIL, ICON_VIDEO, LABEL, META, ROW_TITLE, TABULAR, Theme, action, button, card,
        dither_backdrop, ghost_icon, icon, label,
    },
};

const MONTH: TextStyle = TextStyle::new(10.0, 600.0).tracking(0.6).lh(12.0);
const DAY: TextStyle = TextStyle::new(19.0, 500.0).lh(22.0).features("tnum");

#[derive(Clone, Copy)]
enum QueueKind {
    Mail,
    Calendar,
    Decision,
    Routine,
}

struct QueueItem {
    id: String,
    card_key: String,
    kind: QueueKind,
    text: String,
}

fn is_email_tool(tool: &str) -> bool {
    matches!(
        tool,
        "GMAIL_SEND_EMAIL"
            | "gmail_send_email"
            | "send_email"
            | "GMAIL_REPLY_TO_THREAD"
            | "GMAIL_CREATE_EMAIL_DRAFT"
            | "draft_reply"
    )
}

fn greeting_el(greeting: &str, t: Theme) -> El {
    let trimmed = greeting.trim();
    if let Some((prefix, name)) = trimmed.rsplit_once(' ')
        && !prefix.is_empty()
        && !name.is_empty()
    {
        let start = prefix.len() + 1;
        return label(trimmed, HERO, t.ink)
            .w_full()
            .wrap()
            .spans(vec![Span::new(start, trimmed.len()).color(t.secondary)]);
    }
    label(trimmed, HERO, t.ink).w_full().wrap()
}

fn queue_icon(kind: QueueKind, t: Theme) -> El {
    match kind {
        QueueKind::Mail => icon(ICON_MAIL, t.rose),
        QueueKind::Calendar => icon(ICON_CALENDAR, t.good),
        QueueKind::Decision => icon(ICON_CHECK_CIRCLE, t.primary),
        QueueKind::Routine => icon(ICON_CLOCK, t.secondary),
    }
}

fn collect_queue(s: &State, home: &Value) -> Vec<QueueItem> {
    let needs = items(&home["needs_you"]);
    let mut queue = Vec::new();

    for approval in &s.snapshot.pending_approvals {
        let aid = string(approval, "approval_id");
        if aid.is_empty() {
            continue;
        }
        let id = format!("approval:{aid}");
        let kind = if is_email_tool(string(approval, "tool")) {
            QueueKind::Mail
        } else {
            QueueKind::Decision
        };
        let fallback = approval["preview"]["subject"]
            .as_str()
            .or_else(|| approval["title"].as_str())
            .unwrap_or("Action ready for review");
        let text = field(approval, "queue_label")
            .or_else(|| {
                needs
                    .iter()
                    .find(|n| string(n, "id") == id)
                    .and_then(|n| field(n, "queue_label").or_else(|| field(n, "title")))
            })
            .unwrap_or(fallback)
            .to_owned();
        queue.push(QueueItem {
            id,
            card_key: format!("approval-{aid}"),
            kind,
            text,
        });
    }

    if let Some(event) = home.get("next_event").filter(|v| v.is_object()) {
        let title = field(event, "title").unwrap_or("Upcoming meeting");
        let text = field(event, "queue_label").map_or_else(
            || {
                DateTime::parse_from_rfc3339(string(event, "start_iso"))
                    .ok()
                    .map(|dt| dt.with_timezone(&Local))
                    .map_or_else(
                        || title.to_owned(),
                        |dt| format!("{title} starts at {}", dt.format("%-I:%M %p")),
                    )
            },
            str::to_owned,
        );
        queue.push(QueueItem {
            id: "event:next".to_owned(),
            card_key: "home-event".to_owned(),
            kind: QueueKind::Calendar,
            text,
        });
    }

    for item in needs {
        let id = string(item, "id");
        if id.is_empty() || queue.iter().any(|existing| existing.id == id) {
            continue;
        }
        let kind = match string(item, "kind") {
            "mail" => QueueKind::Mail,
            "calendar" => QueueKind::Calendar,
            "routine" => QueueKind::Routine,
            _ if id.starts_with("routine") => QueueKind::Routine,
            _ => QueueKind::Decision,
        };
        let text = field(item, "queue_label")
            .or_else(|| field(item, "title"))
            .unwrap_or("Item ready for review")
            .to_owned();
        queue.push(QueueItem {
            id: id.to_owned(),
            card_key: format!("review-{id}"),
            kind,
            text,
        });
    }

    queue
}

pub fn view(s: &State, t: Theme) -> El {
    let home = s.doc("home");
    let greeting = home["greeting"].as_str().unwrap_or("Welcome to Bud");
    let queue = collect_queue(s, home);
    let active_queue: Vec<&QueueItem> = queue
        .iter()
        .filter(|q| !s.snoozed.contains(&q.id) && !s.dismissed.contains(&q.id))
        .collect();
    let snoozed_queue: Vec<&QueueItem> = queue
        .iter()
        .filter(|q| s.snoozed.contains(&q.id) && !s.dismissed.contains(&q.id))
        .collect();

    let selected_id = s
        .home_selected
        .as_deref()
        .filter(|sel| active_queue.iter().any(|q| q.id == *sel))
        .or_else(|| active_queue.first().map(|q| q.id.as_str()));

    let mut left_col = col()
        .key("home-left")
        .grow(5.0)
        .min_w(240.0)
        .gap(26.0)
        .child(greeting_el(greeting, t));

    if active_queue.is_empty() {
        if home.get("needs_you").is_some() {
            left_col = left_col.child(label("You’re all caught up.", BODY, t.secondary));
        }
    } else {
        let mut list = col().key("home-queue").w_full().gap(4.0);
        for item in &active_queue {
            let active = Some(item.id.as_str()) == selected_id;
            let item_id = item.id.clone();
            let target_key = item.card_key.clone();
            list = list.child(
                action(&item.text, t)
                    .key(format!("queue-{}", item.id))
                    .w_full()
                    .min_h(38.0)
                    .px(12.0)
                    .py(8.0)
                    .gap(12.0)
                    .radius(8.0)
                    .fill(if active {
                        t.fill
                    } else {
                        rune::Color::TRANSPARENT
                    })
                    .hover_fill(if active { t.fill } else { t.fill.alpha(0.6) })
                    .a11y_selected(active)
                    .child(queue_icon(item.kind, t))
                    .child(
                        label(
                            &item.text,
                            if active { ROW_TITLE } else { BODY },
                            if active { t.ink } else { t.secondary },
                        )
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                    )
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        st.home_selected = Some(item_id.clone());
                        tx.scroll_key_to(&target_key, 20.0);
                        tx.animated();
                    }),
            );
        }
        left_col = left_col.child(list);
    }

    if !snoozed_queue.is_empty() {
        let count = snoozed_queue.len();
        let mut later = col().w_full().gap(6.0).px(12.0).child(
            action("Later", t)
                .key("home-later-toggle")
                .h(26.0)
                .px(6.0)
                .gap(7.0)
                .radius(6.0)
                .fill(rune::Color::TRANSPARENT)
                .child(icon(ICON_CLOCK, t.secondary).size(14.0, 14.0))
                .child(label(format!("Later · {count}"), LABEL, t.secondary))
                .on_press(|st: &mut State, tx: &mut Tx| {
                    st.show_snoozed = !st.show_snoozed;
                    tx.animated();
                }),
        );
        if s.show_snoozed {
            for item in &snoozed_queue {
                let item_id = item.id.clone();
                later = later.child(
                    row()
                        .key(format!("snoozed-{}", item.id))
                        .w_full()
                        .px(8.0)
                        .py(6.0)
                        .gap(8.0)
                        .radius(7.0)
                        .fill(t.fill.alpha(0.55))
                        .items_center()
                        .child(
                            label(&item.text, META, t.secondary)
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate_fade(),
                        )
                        .child(
                            button("Restore", t, false)
                                .key(format!("restore-{}", item.id))
                                .h(24.0)
                                .px(9.0)
                                .on_press(move |st: &mut State, tx: &mut Tx| {
                                    dispatch(
                                        st,
                                        tx,
                                        ComponentAction::RestoreItem {
                                            item_id: item_id.clone(),
                                        },
                                    );
                                }),
                        ),
                );
            }
        }
        left_col = left_col.child(later);
    }
    if let Some(last) = s.last_dismissed.clone() {
        left_col = left_col.child(
            row().px(12.0).child(
                action("Undo mark done", t)
                    .key("home-undo-dismiss")
                    .h(26.0)
                    .px(8.0)
                    .radius(t.radius.sm)
                    .fill(t.well)
                    .child(label("Undo last completed", META, t.secondary))
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::UndoDismiss {
                                item_id: last.clone(),
                            },
                        );
                    }),
            ),
        );
    }

    let mut right_col = col()
        .key("home-right")
        .grow(7.0)
        .min_w(320.0)
        .max_w(520.0)
        .gap(13.0);
    let mut rendered_cards = 0usize;

    let mut email_cards = Vec::new();
    let mut other_cards = Vec::new();
    for approval in &s.snapshot.pending_approvals {
        let aid = string(approval, "approval_id");
        let qid = format!("approval:{aid}");
        if s.snoozed.contains(&qid) || s.dismissed.contains(&qid) {
            continue;
        }
        if is_email_tool(string(approval, "tool")) {
            email_cards.push(cards::approval(s, approval, t));
        } else {
            other_cards.push(cards::approval(s, approval, t));
        }
    }

    for card_el in email_cards {
        right_col = right_col.child(card_el);
        rendered_cards += 1;
    }

    if let Some(event) = home.get("next_event").filter(|v| v.is_object())
        && !s.snoozed.contains("event:next")
        && !s.dismissed.contains("event:next")
    {
        right_col = right_col.child(calendar_card(event, t));
        rendered_cards += 1;
    }

    for card_el in other_cards {
        right_col = right_col.child(card_el);
        rendered_cards += 1;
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
    for surface in home_surfaces {
        right_col = right_col.child(components::render_surface(s, surface, t));
        rendered_cards += 1;
    }

    if rendered_cards == 0 {
        right_col = right_col.child(
            card(t)
                .key("home-ambient")
                .clip_rounded(14.0)
                .h(92.0)
                .child(dither_backdrop(t))
                .child(
                    col()
                        .padding(20.0)
                        .gap(4.0)
                        .child(label("Workspace ready", CARD_HEAD, t.ink))
                        .child(label(
                            "Start a chat from the sidebar anytime.",
                            META,
                            t.secondary,
                        )),
                ),
        );
    }

    crate::scroll(
        col().w_full().max_w(1060.0).px(32.0).pt(22.0).child(
            row()
                .w_full()
                .gap(36.0)
                .items_start()
                .child(left_col)
                .child(right_col),
        ),
    )
}

fn calendar_card(event: &Value, t: Theme) -> El {
    let start = DateTime::parse_from_rfc3339(string(event, "start_iso"))
        .ok()
        .map(|dt| dt.with_timezone(&Local));
    let mut stamp = col()
        .size(48.0, 48.0)
        .shrink_by(0.0)
        .center()
        .radius(10.0)
        .fill(t.well);
    if let Some(dt) = start {
        stamp = stamp
            .child(label(
                dt.format("%b").to_string().to_uppercase(),
                MONTH,
                t.rose,
            ))
            .child(label(dt.format("%-d").to_string(), DAY, t.ink));
    } else {
        stamp = stamp.child(icon(ICON_CALENDAR, t.rose));
    }
    let title = field(event, "title").unwrap_or("Untitled event");
    let when = field(event, "when_label").map_or_else(
        || {
            start.map_or_else(String::new, |dt| {
                dt.format("%a, %b %-d · %-I:%M %p").to_string()
            })
        },
        str::to_owned,
    );

    let mut meta = row().w_full().gap(12.0).flex_wrap().items_center();
    if !when.is_empty() {
        meta = meta.child(label(when, TABULAR, t.secondary));
    }
    if let Some(location) = field(event, "location") {
        meta = meta.child(
            row()
                .gap(5.0)
                .items_center()
                .child(icon(ICON_VIDEO, t.secondary))
                .child(label(location, META, t.secondary)),
        );
    }

    let mut out = card(t)
        .key("home-event")
        .w_full()
        .px(20.0)
        .py(16.0)
        .gap(12.0)
        .child(
            row().w_full().items_start().gap(14.0).child(stamp).child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(label(title, CARD_HEAD, t.ink).w_full().wrap().max_lines(2))
                    .child(meta),
            ),
        );

    if let Some(summary) = field(event, "summary") {
        out = out.child(label(summary, BODY, t.ink).w_full().wrap());
    }

    let prep_prompt = format!("Prepare a brief for {title}.");
    let comment_prompt = prep_prompt.clone();
    out.child(
        row()
            .w_full()
            .pt(2.0)
            .gap(4.0)
            .items_center()
            .child(
                button("Prep brief", t, false)
                    .key("event-prep")
                    .h(28.0)
                    .px(12.0)
                    .mr(4.0)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        st.draft = TextEdit::new(&prep_prompt);
                        st.navigate(Page::Chat);
                        tx.focus("draft", false);
                    }),
            )
            .child(
                ghost_icon("event-comment", "Comment", ICON_COMMENT, t).on_press(
                    move |st: &mut State, tx: &mut Tx| {
                        st.draft = TextEdit::new(&comment_prompt);
                        st.navigate(Page::Chat);
                        tx.focus("draft", false);
                    },
                ),
            )
            .child(
                ghost_icon("event-snooze", "Snooze", ICON_CLOCK, t).on_press(
                    |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::SnoozeItem {
                                item_id: "event:next".to_owned(),
                            },
                        );
                    },
                ),
            )
            .child(ghost_icon("event-done", "Mark done", CHECK, t).on_press(
                |st: &mut State, tx: &mut Tx| {
                    dispatch(
                        st,
                        tx,
                        ComponentAction::DismissItem {
                            item_id: "event:next".to_owned(),
                        },
                    );
                },
            )),
    )
}

fn field<'a>(object: &'a Value, name: &str) -> Option<&'a str> {
    object[name]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn init_home_preview(s: &mut State, mode: &str) {
    s.session = "preview".into();
    s.primary_session = s.session.clone();
    s.docs.insert(
        "settings",
        json!({
            "owner_name": "Alex",
            "default_model": "gpt-6-luna",
            "appearance": {"theme": "studio", "mode": mode}
        }),
    );
    s.docs.insert(
        "sessions",
        json!({
            "conversations": [
                {"session_id": "handoff-1", "title": "Northwind handoff"},
                {"session_id": "draft-2", "title": "Jordan Lee draft"},
                {"session_id": "brief-3", "title": "Weekly project brief"}
            ]
        }),
    );
    s.page = Page::Home;
    s.docs.insert(
        "home",
        json!({
            "greeting": "Good afternoon Alex",
            "now_iso": "2026-12-10T13:18:00-06:00",
            "routines_badge": 1,
            "next_event": {
                "title": "Northwind project sync",
                "queue_label": "Your Northwind sync starts today at 2:00 PM",
                "start_iso": "2026-12-10T14:00:00-06:00",
                "when_label": "Thu, Dec 10 · 2:00 – 2:30 PM",
                "location": "Google Meet",
                "summary": "Jordan asked to review the 4-milestone checklist and confirm Friday’s handoff timeline."
            },
            "needs_you": [
                {"id": "routine:weekly-brief", "kind": "routine", "title": "Weekly project brief finished running"},
                {"id": "routine:daily-digest", "kind": "routine", "title": "Daily inbox digest ready"}
            ]
        }),
    );
    s.snoozed.insert("routine:daily-digest".to_owned());
    s.snapshot.pending_approvals = vec![
        json!({
            "approval_id": "email-jordan",
            "tool": "send_email",
            "queue_label": "Jordan asked for the Northwind handoff date",
            "args": {},
            "preview": {
                "kind": "email",
                "source": "gmail",
                "sender_name": "Jordan Lee",
                "cc_label": "Cc, Bcc (1)",
                "subject": "Re: Northwind milestone check-in",
                "messages": [{"to": ["jordan.lee@northwind.com"]}],
                "proposed_body_text": "Hi Jordan,\n\nThe Northwind handoff is confirmed for Friday, December 11. I’ll share the updated 4-milestone checklist ahead of our 2:00 PM sync today.\n\nBest,\nAlex"
            }
        }),
        json!({
            "approval_id": "launch-decisions",
            "tool": "update_linear_issue",
            "title": "Two launch decisions",
            "queue_label": "Two launch decisions are blocking Thursday’s review",
            "grantable": true,
            "preview": {
                "rows": [
                    {"label": "Owner", "before": "Unassigned", "after": "Dana Kim"},
                    {"label": "Handoff date", "before": "TBD", "after": "Dec 11 · 4 milestones"},
                    {"label": "Status", "before": "Triage", "after": "Ready for review"}
                ]
            },
            "args": {
                "owner": {"before": "Unassigned", "after": "Dana Kim"},
                "handoff_date": {"before": "TBD", "after": "Dec 11 · 4 milestones"},
                "status": {"before": "Triage", "after": "Ready for review"}
            }
        }),
    ];
}

pub fn preview(s: &mut State) {
    init_home_preview(s, "light");
}

pub fn preview_dark(s: &mut State) {
    init_home_preview(s, "dark");
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Env;

    #[test]
    fn queue_selection_and_snooze_later_restore_work() {
        let mut state = State::default();
        preview(&mut state);
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((1120.0, 780.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("home-later-toggle").is_some());
        assert!(rt.find("home-event").is_some());

        rt.click("queue-event:next");
        rt.frame(0.0);
        assert_eq!(rt.state.home_selected.as_deref(), Some("event:next"));

        rt.click("event-snooze");
        rt.frame(0.0);
        assert!(rt.state.snoozed.contains("event:next"));
        assert!(rt.find("home-event").is_none());

        rt.click("home-later-toggle");
        rt.frame(0.0);
        assert!(rt.find("restore-event:next").is_some());

        rt.click("restore-event:next");
        rt.frame(0.0);
        assert!(!rt.state.snoozed.contains("event:next"));
        assert!(rt.find("home-event").is_some());
    }
}
