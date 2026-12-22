use std::time::Duration;

use chrono::{DateTime, Local};
use rune::tok::TextStyle;
use rune::{El, Key, Span, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    actions::{ComponentAction, dispatch},
    cards, components, review_motion,
    state::{Page, Snapshot, State, items, string},
    theme::{
        BODY, CARD_HEAD, LABEL, META, ROW_TITLE, Theme, WORKSPACE_COLUMN_GAP, WORKSPACE_TOP,
        action, button, card, catalog_ghost_icon, catalog_icon, label, workspace_frame,
    },
};

const GREETING: TextStyle = TextStyle::new(20.0, 500.0).tracking(-0.4).lh(26.0);
const HOME_WIDTH: f32 = QUEUE_WIDTH + WORKSPACE_COLUMN_GAP + DETAIL_WIDTH;
const QUEUE_WIDTH: f32 = 304.0;
const DETAIL_WIDTH: f32 = 448.0;
const HOME_DETAIL_TEXT: TextStyle = TextStyle::new(13.5, 400.0).lh(18.0);
const HOME_META: TextStyle = TextStyle::new(12.0, 400.0).lh(16.0).mono();

#[derive(Clone, Copy, PartialEq, Eq)]
enum QueueKind {
    Mail,
    Calendar,
    Decision,
    Routine,
    Surface,
    Setup,
}

struct QueueItem<'a> {
    data: &'a Value,
    id: String,
    card_key: String,
    kind: QueueKind,
    text: String,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum QueuePriority {
    NeedsDecision,
    StartsSoon,
    Blocked,
    Upcoming,
    Update,
}

fn has_attention_status(item: &Value) -> bool {
    matches!(
        string(item, "status"),
        "awaiting_input" | "awaiting_approval" | "needs_you" | "needs_review" | "interrupted"
    )
}

impl QueueItem<'_> {
    fn is_update(&self) -> bool {
        let needs_attention = has_attention_status(self.data);
        match self.kind {
            QueueKind::Routine => !needs_attention && !crate::routines::needs_review(self.data),
            QueueKind::Surface => !needs_attention,
            _ => false,
        }
    }

    fn priority(&self, now: DateTime<chrono::FixedOffset>) -> QueuePriority {
        if self.is_update() {
            return QueuePriority::Update;
        }
        match self.kind {
            QueueKind::Mail | QueueKind::Decision => QueuePriority::NeedsDecision,
            QueueKind::Setup | QueueKind::Routine | QueueKind::Surface => QueuePriority::Blocked,
            QueueKind::Calendar => {
                let start = DateTime::parse_from_rfc3339(string(self.data, "start_iso")).ok();
                let starts_soon = start.is_some_and(|start| {
                    let until = start - now;
                    until >= chrono::Duration::zero() && until <= chrono::Duration::hours(1)
                });
                if starts_soon {
                    QueuePriority::StartsSoon
                } else {
                    QueuePriority::Upcoming
                }
            }
        }
    }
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
    if let Some((prefix, name)) = trimmed.split_once(", ")
        && !prefix.is_empty()
        && !name.is_empty()
    {
        let start = prefix.len() + 2;
        return label(trimmed, GREETING, t.ink)
            .w_full()
            .wrap_anywhere()
            .spans(vec![Span::new(start, trimmed.len()).color(t.secondary)]);
    }
    label(trimmed, GREETING, t.ink).w_full().wrap_anywhere()
}

fn queue_glyph(item: &QueueItem<'_>) -> &'static str {
    match item.kind {
        QueueKind::Mail => "mail",
        QueueKind::Calendar => "calendar",
        QueueKind::Decision => match string(item.data, "tool") {
            "workspace_create" | "workspace_update" => "file-text",
            "create_event"
            | "move_event"
            | "delete_event"
            | "list_events"
            | "GOOGLECALENDAR_CREATE_EVENT"
            | "GOOGLECALENDAR_EVENTS_LIST" => "calendar",
            "ask_user" | "SLACK_SEND_MESSAGE" => "message-square",
            "open_app" | "enable_browser" => "lock",
            _ => "clock-3",
        },
        QueueKind::Setup => "key",
        QueueKind::Routine => "clock-3",
        QueueKind::Surface if item.is_update() => "file-text",
        QueueKind::Surface => "clock-3",
    }
}

fn queue_icon(item: &QueueItem<'_>, t: Theme) -> El {
    let color = match item.kind {
        QueueKind::Mail => t.rose,
        QueueKind::Calendar => t.good,
        _ => t.secondary,
    };
    catalog_icon(queue_glyph(item), t.icon.md, color)
}

fn approval_queue_fallback(approval: &Value) -> String {
    let tool = string(approval, "tool");
    let args = &approval["args"];
    // Reuse the card's exact-field validation. A queue row is not an
    // authorization surface; show only a safe name, never the proposed body,
    // arbitrary arguments, full paths, or an unrecognized tool name.
    if cards::reviewable(approval) {
        match tool {
            "workspace_create" | "workspace_update" => {
                let title = cards::clean_tool_title(tool);
                let name = field(args, "path")
                    .filter(|path| crate::schema::safe_rel_path(path))
                    .and_then(|path| path.rsplit('/').next())
                    .and_then(cards::source_name);
                return name.map_or_else(|| title.clone(), |name| format!("{title}: {name}"));
            }
            "create_event" | "move_event" | "delete_event" | "GOOGLECALENDAR_CREATE_EVENT" => {
                let title = match tool {
                    "move_event" => "Move calendar event",
                    "delete_event" => "Delete calendar event",
                    _ => "Create calendar event",
                };
                let name = field(args, "summary")
                    .or_else(|| field(args, "title"))
                    .and_then(cards::source_name);
                return name.map_or_else(|| title.into(), |name| format!("{title}: {name}"));
            }
            "SLACK_SEND_MESSAGE" => return "Send Slack message".into(),
            "open_app" => return "Open app".into(),
            "enable_browser" => return "Enable browser access".into(),
            "list_events" | "GOOGLECALENDAR_EVENTS_LIST" => return "Read calendar events".into(),
            mail if is_email_tool(mail) => {
                return approval["preview"]["subject"]
                    .as_str()
                    .or_else(|| approval["title"].as_str())
                    .and_then(cards::source_name)
                    .map_or_else(|| cards::clean_tool_title(mail), str::to_owned);
            }
            _ => {}
        }
    }
    "Action ready for review".into()
}

/// A small, local acknowledgement of an authoritative decision. It never owns
/// an approval control and cannot authorize, resend or replay an action.
pub(crate) struct Receipt {
    label: &'static str,
    summary: String,
    completion: Option<(String, String)>,
    visible_at: Option<f64>,
    expires_at: f64,
    single_lane: bool,
}

pub(crate) fn review_before_resolution(
    s: &State,
    event: &crate::api::Event,
    snapshot: Option<&Snapshot>,
) -> Option<(String, &'static str)> {
    if s.page != Page::Home || s.in_activity() || event.live {
        return None;
    }
    let id = string(&event.data, "approval_id");
    if id.is_empty()
        || !s
            .snapshot
            .pending_approvals
            .iter()
            .any(|p| string(p, "approval_id") == id)
        || snapshot?
            .pending_approvals
            .iter()
            .any(|p| string(p, "approval_id") == id)
    {
        return None;
    }
    let label = match event.kind.as_str() {
        "approval.granted" => "Approved",
        // Depending on the projected event batch, either event can first
        // carry the authoritative snapshot with the expired request removed.
        "approval.expired" => "Expired",
        "approval.denied" if event.data["expired"] == true => "Expired",
        "approval.denied"
            if event.data["reason"].is_null() && event.data["revision_message_id"].is_null() =>
        {
            "Declined"
        }
        "approval.resolved" if event.data["approved"] == true => "Approved",
        "approval.resolved" if event.data["approved"] == false => "Declined",
        _ => return None,
    };
    Some((format!("approval:{id}"), label))
}

fn visible_review(s: &State) -> (Option<String>, Vec<String>) {
    let ids: Vec<_> = collect_queue(s, s.doc("home"))
        .into_iter()
        .filter(|item| {
            item.kind != QueueKind::Routine
                && !s.snoozed.contains(&item.id)
                && !s.dismissed.contains(&item.id)
        })
        .map(|item| item.id)
        .collect();
    let selected = s
        .home_selected
        .as_ref()
        .filter(|id| ids.contains(id))
        .or_else(|| ids.first())
        .cloned();
    (selected, ids)
}

pub(crate) fn begin_resolution(
    s: &mut State,
    tx: &mut Tx,
    id: &str,
    label: &'static str,
    event: Option<&crate::api::Event>,
) -> bool {
    if s.page != Page::Home || s.in_activity() {
        return false;
    }
    let (selected, ids) = visible_review(s);
    if selected.as_deref() != Some(id) {
        return false;
    }
    let idx = ids
        .iter()
        .position(|candidate| candidate == id)
        .unwrap_or(0);
    let next = ids
        .get(idx + 1)
        .or_else(|| idx.checked_sub(1).and_then(|prev| ids.get(prev)))
        .cloned();
    let explicitly_selected = s.home_selected.as_deref() == Some(id);
    let queue = collect_queue(s, s.doc("home"));
    let single_lane = single_attention(s, &queue);
    let item = queue.iter().find(|item| item.id == id);
    let summary = item.map_or_else(String::new, |item| receipt_summary(item, event));
    let completion = (label == "Approved")
        .then(|| id.strip_prefix("approval:").zip(item))
        .flatten()
        .and_then(|(approval_id, item)| {
            let copy = match string(item.data, "tool").to_ascii_lowercase().as_str() {
                "send_email" | "gmail_send_email" | "gmail_reply_to_thread" => {
                    format!("Sent email{}", summary.strip_prefix("Email").unwrap_or(""))
                }
                "create_event" | "googlecalendar_create_event" => {
                    format!("Added to calendar: {summary}")
                }
                _ => return None,
            };
            Some((approval_id.to_owned(), copy))
        });
    if explicitly_selected {
        s.home_selected = next;
        s.save_ui_state();
    }
    // Never replace an already visible receipt with an unrelated background
    // resolution. All decisions still apply to the authoritative queue.
    if s.home_receipt.is_some() {
        return false;
    }
    let now = tx.clock();
    let collapse = 0.28;
    let visible_at = Some(now + collapse);
    let expires_at = now + collapse + 2.0;
    s.home_receipt = Some(Receipt {
        label,
        summary,
        completion,
        visible_at,
        expires_at,
        single_lane,
    });
    tx.animated();
    tx.wake_after(Duration::from_secs_f64(collapse));
    tx.wake_after(Duration::from_secs_f64(expires_at - now));
    true
}

fn receipt_summary(item: &QueueItem<'_>, event: Option<&crate::api::Event>) -> String {
    let tool = string(item.data, "tool").to_ascii_lowercase();
    let args = &item.data["args"];
    if is_email_tool(string(item.data, "tool")) || tool == "gmail_create_email_draft" {
        // A child/routine resolution notification carries only id + decision,
        // not the effective mail arguments. Never present its earlier draft's
        // address as the confirmed destination after a possible direct edit.
        let mut edited = None;
        if let Some(event) = event {
            if let Some(args) = event.data.get("args_override") {
                if !args.is_object() {
                    return "Email".into();
                }
                let mut effective = item.data.clone();
                effective["args"] = args.clone();
                if !cards::reviewable(&effective) {
                    return "Email".into();
                }
                edited = Some(effective);
            } else if event.kind == "approval.resolved" && event.data["approved"] == true {
                return "Email".into();
            }
        }
        let (to, subject, _, _, _) = cards::email_origin(edited.as_ref().unwrap_or(item.data));
        return match (to.is_empty(), subject.is_empty()) {
            (false, false) => format!("Email to {to}: {subject}"),
            (false, true) => format!("Email to {to}"),
            (true, false) => format!("Email: {subject}"),
            (true, true) => "Email".into(),
        };
    }
    if item.kind == QueueKind::Calendar || tool.contains("calendar") {
        let title = field(args, "summary")
            .or_else(|| field(args, "title"))
            .or_else(|| field(item.data, "title"))
            .unwrap_or("Calendar event");
        return title.to_owned();
    }
    if item.kind == QueueKind::Decision {
        let title = field(item.data, "title")
            .and_then(cards::source_name)
            .map_or_else(|| cards::clean_tool_title(&tool), str::to_owned);
        let filename = matches!(tool.as_str(), "workspace_create" | "workspace_update")
            .then(|| field(args, "path"))
            .flatten()
            .and_then(|path| path.rsplit('/').next())
            .and_then(cards::source_name);
        return filename.map_or_else(|| title.clone(), |file| format!("{title}: {file}"));
    }
    item.text.clone()
}

pub(crate) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = crate::motion_hold::poll(s, now, tx);
    let Some(receipt) = &mut s.home_receipt else {
        return changed;
    };
    if now >= receipt.expires_at {
        s.home_receipt = None;
        tx.animated();
        return true;
    }
    if receipt.visible_at.is_some_and(|deadline| now >= deadline) {
        receipt.visible_at = None;
        changed = true;
        tx.animated();
    }
    changed
}

fn review_receipt(receipt: &Receipt, snapshot: &Snapshot, t: Theme) -> El {
    let completed = receipt.completion.as_ref().filter(|(approval_id, _)| {
        snapshot
            .transcript
            .iter()
            .flat_map(|turn| &turn.approval_receipts)
            .any(|record| {
                string(record, "approval_id") == approval_id
                    && string(record, "decision") == "approved"
                    && string(record, "status") == "confirmed"
            })
    });
    let status = if let Some((_, text)) = completed {
        text.clone()
    } else if receipt.summary.is_empty() {
        format!("{}.", receipt.label)
    } else {
        format!("{}: {}", receipt.label, receipt.summary)
    };
    review_motion::home_receipt(
        label(&status, BODY, t.secondary)
            .key("home-resolution-receipt")
            .w_full()
            .wrap_anywhere()
            .role("status")
            .label(&status),
        t,
    )
}

fn disarm_review(s: &mut State, tx: &mut Tx) {
    if crate::motion_hold::disarm(s) {
        tx.cancel_pointer();
    }
}

fn back_to_queue(s: &mut State, tx: &mut Tx) {
    disarm_review(s, tx);
    s.home_receipt = None;
    let focus = s
        .home_selected
        .take()
        .filter(|id| {
            collect_queue(s, s.doc("home"))
                .iter()
                .any(|item| item.id == *id && !s.snoozed.contains(id) && !s.dismissed.contains(id))
        })
        .map_or_else(|| "home-queue-title".to_owned(), |id| format!("queue-{id}"));
    tx.focus(focus, true);
    s.save_ui_state();
    tx.animated();
}

fn review_heading(kind: QueueKind) -> &'static str {
    match kind {
        QueueKind::Mail => "Email draft",
        QueueKind::Calendar => "Calendar event",
        QueueKind::Decision => "Review request",
        QueueKind::Surface => "Result",
        QueueKind::Setup => "Setup",
        QueueKind::Routine => "Routine",
    }
}

fn event_key(event: &Value) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    let id = field(event, "event_id")
        .or_else(|| field(event, "id"))
        .unwrap_or_else(|| string(event, "title"));
    (id, string(event, "start_iso")).hash(&mut hash);
    format!("event:{:016x}", hash.finish())
}

pub fn snooze_menu(t: Theme) -> El {
    let mut menu = crate::theme::floating(t)
        .w(280.0)
        .padding(16.0)
        .gap(8.0)
        .role("dialog")
        .label("Snooze")
        .modal(true, |s: &mut State| s.snooze_target = None)
        .child(
            row()
                .w_full()
                .items_center()
                .child(label("Snooze", CARD_HEAD, t.ink).grow(1.0))
                .child(
                    catalog_ghost_icon("Cancel", "Cancel snooze", "x", t)
                        .press_on_return()
                        .on_press(|s: &mut State| s.snooze_target = None),
                ),
        );
    for (title, seconds) in [
        ("15 minutes", 900),
        ("1 hour", 3600),
        ("1 day", 86400),
        ("Until restored", 0),
    ] {
        menu = menu.child(
            action(title, t)
                .w_full()
                .h(32.0)
                .px(10.0)
                .press_on_return()
                .child(label(title, LABEL, t.ink))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if let Some(key) = s.snooze_target.take() {
                        begin_resolution(s, tx, &key, "Moved to Later", None);
                        if seconds > 0 {
                            s.snooze_until
                                .insert(key.clone(), chrono::Utc::now().timestamp() + seconds);
                        }
                        s.snoozed.insert(key);
                        s.save_ui_state();
                    }
                }),
        );
    }
    col()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(rune::Color::BLACK.alpha(0.28))
        .child(menu)
}
pub fn surface_key(session: &str, surface: &Value) -> String {
    format!(
        "surface:{}:{}:{}",
        field(surface, "session_id").unwrap_or(session),
        string(surface, "surface_id"),
        surface["revision"].as_u64().unwrap_or(1)
    )
}

fn collect_queue<'a>(s: &'a State, home: &'a Value) -> Vec<QueueItem<'a>> {
    let needs = items(&home["needs_you"]);
    let mut queue = Vec::new();

    for approval in &s.snapshot.pending_approvals {
        let aid = string(approval, "approval_id");
        if aid.trim().is_empty() {
            continue;
        }
        let id = format!("approval:{aid}");
        if queue.iter().any(|q: &QueueItem| q.id == id) {
            continue;
        }
        let kind = if is_email_tool(string(approval, "tool")) {
            QueueKind::Mail
        } else {
            QueueKind::Decision
        };
        let text = field(approval, "queue_label")
            .or_else(|| {
                needs
                    .iter()
                    .find(|n| string(n, "id") == id)
                    .and_then(|n| field(n, "queue_label").or_else(|| field(n, "title")))
            })
            .and_then(crate::cards::source_name)
            .map_or_else(|| approval_queue_fallback(approval), str::to_owned);
        queue.push(QueueItem {
            data: approval,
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
            data: event,
            id: event_key(event),
            card_key: "home-event".to_owned(),
            kind: QueueKind::Calendar,
            text,
        });
    }

    for item in &s.snapshot.pending_setup {
        let capability = string(item, "capability");
        if capability.trim().is_empty() {
            continue;
        }
        let id = format!("setup:{capability}");
        if queue.iter().any(|q| q.id == id) {
            continue;
        }
        queue.push(QueueItem {
            data: item,
            card_key: format!("review-{id}"),
            id,
            kind: QueueKind::Setup,
            text: field(item, "label").unwrap_or("Finish setup").to_owned(),
        });
    }
    for item in items(&s.doc("routines")["routines"]).iter().chain(needs) {
        if !needs.contains(item)
            && !crate::routines::needs_review(item)
            && !has_attention_status(item)
        {
            continue;
        }
        let id = field(item, "id")
            .map(str::to_owned)
            .unwrap_or_else(|| format!("routine:{}", string(item, "routine_id")));
        if id
            .strip_prefix("routine:")
            .is_none_or(|id| id.trim().is_empty())
            || queue.iter().any(|q| q.id == id)
        {
            continue;
        }
        queue.push(QueueItem {
            data: item,
            card_key: format!("review-{id}"),
            id,
            kind: QueueKind::Routine,
            text: field(item, "title").unwrap_or("Review routine").to_owned(),
        });
    }
    for (session, surface) in items(&home["surfaces"])
        .iter()
        .filter(|surface| {
            s.session != s.primary_session
                || !s
                    .snapshot
                    .surfaces
                    .iter()
                    .any(|active| active["surface_id"] == surface["surface_id"])
        })
        .map(|surface| (&s.primary_session, surface))
        .chain(
            s.snapshot
                .surfaces
                .iter()
                .map(|surface| (&s.session, surface)),
        )
    {
        let sid = string(surface, "surface_id");
        if sid.is_empty() || !matches!(string(surface, "surface"), "home" | "both") {
            continue;
        }
        let id = surface_key(session, surface);
        let next = QueueItem {
            data: surface,
            card_key: format!("review-{id}"),
            id,
            kind: QueueKind::Surface,
            text: field(surface, "title")
                .unwrap_or("Work in progress")
                .to_owned(),
        };
        if let Some(previous) = queue.iter_mut().find(|q| q.id == next.id) {
            if previous.data["seq"].as_u64() <= surface["seq"].as_u64() {
                *previous = next;
            }
        } else {
            queue.push(next);
        }
    }
    let now = field(home, "now_iso")
        .and_then(|iso| DateTime::parse_from_rfc3339(iso).ok())
        .unwrap_or_else(|| Local::now().fixed_offset());
    // Stable ordering keeps requests within the same tier in the server's sequence.
    queue.sort_by_key(|item| item.priority(now));
    queue
}

// With one actionable item the review itself is the queue. Keep the normal
// split lane whenever there is other work to navigate, including Later/Undo.
fn restorable_dismissal(s: &State, queue: &[QueueItem<'_>]) -> bool {
    s.last_dismissed
        .as_ref()
        .is_some_and(|id| s.dismissed.contains(id) && queue.iter().any(|item| &item.id == id))
}

fn single_attention(s: &State, queue: &[QueueItem<'_>]) -> bool {
    if restorable_dismissal(s, queue) {
        return false;
    }
    let mut visible = queue.iter().filter(|item| !s.dismissed.contains(&item.id));
    visible.next().is_some_and(|item| {
        item.kind != QueueKind::Routine && !item.is_update() && !s.snoozed.contains(&item.id)
    }) && visible.next().is_none()
}

pub fn view(s: &State, t: Theme, compact: bool) -> El {
    let home = s.doc("home");
    let salutation = match chrono::Timelike::hour(&Local::now()) {
        5..12 => "Good morning",
        12..18 => "Good afternoon",
        _ => "Good evening",
    };
    let owner = string(s.doc("settings"), "owner_name").trim();
    let owner = (!owner.is_empty()).then_some(owner);
    let greeting = field(home, "greeting")
        .map(str::to_owned)
        .unwrap_or_else(|| {
            owner.map_or_else(
                || salutation.to_owned(),
                |name| format!("{salutation}, {name}"),
            )
        });
    let queue = collect_queue(s, home);
    let active_queue: Vec<&QueueItem<'_>> = queue
        .iter()
        .filter(|q| !s.snoozed.contains(&q.id) && !s.dismissed.contains(&q.id))
        .collect();
    let snoozed_queue: Vec<&QueueItem<'_>> = queue
        .iter()
        .filter(|q| s.snoozed.contains(&q.id) && !s.dismissed.contains(&q.id))
        .collect();

    let selected_id = s
        .home_selected
        .as_deref()
        .filter(|sel| {
            active_queue
                .iter()
                .any(|q| q.id == *sel && q.kind != QueueKind::Routine)
        })
        .or_else(|| {
            active_queue
                .iter()
                .find(|q| q.kind != QueueKind::Routine && !q.is_update())
                .map(|q| q.id.as_str())
        });

    let selection = active_queue
        .iter()
        .copied()
        .find(|item| Some(item.id.as_str()) == selected_id && item.kind != QueueKind::Routine);
    let receipt = s.home_receipt.as_ref();
    let detail = compact
        && (receipt.is_some()
            || selection.is_some_and(|item| s.home_selected.as_deref() == Some(item.id.as_str())));
    // When there is only one request, showing the same title in a dead queue
    // and in the actual card adds no navigation. A genuinely empty queue
    // uses the same centered lane, so its last receipt settles in place.
    // Multiple items, Later and Undo still occupy the normal wide grid.
    let wide_single = !compact
        && if let Some(receipt) = receipt {
            receipt.single_lane
                && active_queue.is_empty()
                && snoozed_queue.is_empty()
                && !restorable_dismissal(s, &queue)
        } else {
            single_attention(s, &queue)
        };
    let wide_empty = !compact
        && receipt.is_none()
        && active_queue.is_empty()
        && snoozed_queue.is_empty()
        && !restorable_dismissal(s, &queue);
    let split = !compact && !wide_single && !wide_empty;
    let home_failed = s.settings_errors.contains_key("home");
    let advancing = receipt.is_some();
    let attention_count = active_queue.iter().filter(|item| !item.is_update()).count();
    let mut left_col = col().key("home-left").min_w(0.0).gap(12.0);
    if attention_count > 0 {
        left_col = left_col.child(
            row()
                .key("home-queue-title")
                .focusable(true)
                .tab_index(-1)
                .label("Up next")
                .min_h(20.0)
                .w_full()
                .gap(8.0)
                .items_center()
                .child(label("Up next", HOME_META, t.ink)),
        );
    }

    if active_queue.is_empty() {
        let loaded = !home.is_null();
        let empty_text = if loaded && home_failed {
            "No items in the last update."
        } else if loaded && !snoozed_queue.is_empty() {
            "Nothing due now."
        } else if loaded {
            "You’re caught up."
        } else if home_failed || s.error.is_some() {
            "Home unavailable."
        } else {
            "Loading…"
        };
        left_col = left_col.child(
            row()
                .key("home-empty")
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    label(empty_text, BODY, t.secondary)
                        .key("home-queue-title")
                        .label(empty_text)
                        .focusable(true)
                        .tab_index(-1),
                )
                .child(if !loaded && (home_failed || s.error.is_some()) {
                    catalog_ghost_icon("home-retry", "Retry loading Home", "rotate-ccw", t)
                        .press_on_return()
                        .on_press(|s: &mut State| {
                            s.settings_errors.remove("home");
                            s.error = None;
                            s.load("home");
                        })
                } else {
                    rune::el()
                }),
        );
    } else {
        let mut list = col().key("home-queue").w_full().gap(4.0);
        let mut updates = false;
        for item in &active_queue {
            if item.is_update() && !updates {
                updates = true;
                let mut title = label("Updates", HOME_META, t.secondary)
                    .key("home-updates-title")
                    .pt(8.0)
                    .pb(2.0);
                if attention_count == 0 {
                    title = title
                        .key("home-queue-title")
                        .label("Updates")
                        .focusable(true)
                        .tab_index(-1);
                }
                list = list.child(title);
            }
            let active = split && Some(item.id.as_str()) == selected_id;
            let item_id = item.id.clone();
            let target_key = item.card_key.clone();
            let kind = item.kind;
            let queued =
                action(&item.text, t)
                    .key(format!("queue-{}", item.id))
                    .w_full()
                    .min_h(36.0)
                    .px(8.0)
                    .py(5.0)
                    .gap(8.0)
                    .radius(8.0)
                    .fill(if active {
                        t.selected.alpha(0.85)
                    } else {
                        rune::Color::TRANSPARENT
                    })
                    .hover_fill(t.selected.alpha(if active { 0.85 } else { 0.45 }))
                    .a11y_selected(active)
                    .focus_ring(1.0, -1.0, t.interaction.focus_ring)
                    .press_on_return()
                    .child(queue_icon(item, t))
                    .child(
                        label(
                            &item.text,
                            HOME_DETAIL_TEXT,
                            if active { t.ink } else { t.row_ink },
                        )
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere(),
                    )
                    .children((compact || kind == QueueKind::Routine).then(|| {
                        catalog_icon("chevron-right", t.icon.sm, t.secondary).a11y_hidden()
                    }))
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        if kind == QueueKind::Routine {
                            crate::routines::open(st, item_id.trim_start_matches("routine:"));
                            tx.focus("routine-back", true);
                            tx.animated();
                            return;
                        }
                        if st.home_selected.as_deref() != Some(item_id.as_str()) {
                            disarm_review(st, tx);
                        }
                        st.home_receipt = None;
                        st.home_selected = Some(item_id.clone());
                        st.save_ui_state();
                        if compact {
                            tx.focus("review-back", true);
                        } else {
                            tx.scroll_key_to(&target_key, 12.0);
                        }
                        tx.animated();
                    });
            list = list.child(crate::review_motion::home_row(queued, t));
        }
        left_col = left_col.child(list);
    }

    if !snoozed_queue.is_empty() {
        let count = snoozed_queue.len();
        let mut later = col().key("home-later").w_full().gap(4.0).child(
            action("Later", t)
                .key("home-later-toggle")
                .label(format!(
                    "Later, {count} {}",
                    if count == 1 { "item" } else { "items" }
                ))
                .expanded(s.show_snoozed)
                .press_on_return()
                .h(28.0)
                .px(8.0)
                .gap(6.0)
                .radius(6.0)
                .fill(rune::Color::TRANSPARENT)
                .child(label("Later", LABEL, t.secondary))
                .child(label(count.to_string(), META, t.muted))
                .child(catalog_icon(
                    if s.show_snoozed {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    t.icon.sm,
                    t.secondary,
                ))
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
                        .items_center()
                        .child(
                            label(&item.text, META, t.secondary)
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate_fade()
                                .help(&item.text),
                        )
                        .child(
                            catalog_ghost_icon(
                                format!("restore-{}", item.id),
                                format!("Restore {}", item.text),
                                "undo-2",
                                t,
                            )
                            .press_on_return()
                            .on_press(
                                move |st: &mut State, tx: &mut Tx| {
                                    dispatch(
                                        st,
                                        tx,
                                        ComponentAction::RestoreItem {
                                            item_id: item_id.clone(),
                                        },
                                    );
                                    if !compact
                                        && st.home_receipt.is_none()
                                        && single_attention(st, &collect_queue(st, st.doc("home")))
                                    {
                                        tx.focus("home-queue-title", true);
                                    } else {
                                        tx.focus(format!("queue-{item_id}"), true);
                                    }
                                },
                            ),
                        ),
                );
            }
        }
        left_col = left_col.child(later);
    }
    if let Some(last) = s
        .last_dismissed
        .as_ref()
        .filter(|id| s.dismissed.contains(*id) && queue.iter().any(|item| &item.id == *id))
    {
        let last = last.clone();
        left_col = left_col.child(
            row().key("home-undo").px(6.0).child(
                action("Undo mark done", t)
                    .key("home-undo-dismiss")
                    .h(26.0)
                    .px(8.0)
                    .radius(t.radius.sm)
                    .fill(t.well)
                    .child(label("Undo", META, t.secondary))
                    .help("Restore last item")
                    .press_on_return()
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::UndoDismiss {
                                item_id: last.clone(),
                            },
                        );
                        if !compact
                            && st.home_receipt.is_none()
                            && single_attention(st, &collect_queue(st, st.doc("home")))
                        {
                            tx.focus("home-queue-title", true);
                        } else {
                            tx.focus(format!("queue-{last}"), true);
                        }
                    }),
            ),
        );
    }

    let mut stack = col()
        .key("home-right")
        .min_w(0.0)
        .max_w(DETAIL_WIDTH)
        .gap(12.0);
    if detail {
        let heading = if advancing {
            "Review"
        } else {
            selection.map_or("Review", |item| review_heading(item.kind))
        };
        let mut detail_header = row()
            .key("home-queue-title")
            .focusable(true)
            .tab_index(-1)
            .label(heading)
            .w_full()
            .min_h(20.0)
            .gap(8.0)
            .items_center()
            .child(
                catalog_ghost_icon("review-back", "Back to queue", "chevron-left", t)
                    .focus_ring(1.0, -1.0, t.interaction.focus_ring)
                    .press_on_return()
                    .on_press(back_to_queue),
            );
        // The draft already presents its mail icon, recipients and subject.
        if advancing || !selection.is_some_and(|item| item.kind == QueueKind::Mail) {
            detail_header = detail_header.child(label(heading, HOME_META, t.ink));
        }
        stack = stack
            .child(detail_header)
            .on_key_preview(|s: &mut State, event, tx| {
                if event.key != Key::Escape || s.snooze_target.is_some() {
                    return false;
                }
                back_to_queue(s, tx);
                true
            });
    }
    if split {
        stack = stack.child(
            rune::el()
                .key("home-review-alignment")
                .h(20.0)
                .shrink_by(0.0)
                .a11y_hidden(),
        );
    }
    if (detail || split || wide_single)
        && let Some(receipt) = receipt
        && (receipt.visible_at.is_none() || t.reduced_motion)
    {
        stack = stack.child(review_receipt(receipt, &s.snapshot, t));
    }
    if let Some(item) = selection.filter(|_| (split || detail || wide_single) && !advancing) {
        let panel = match item.kind {
            QueueKind::Calendar => calendar_card(item.data, t),
            QueueKind::Surface => {
                let key = item.id.clone();
                let restore = key.clone();
                let panel = if key != surface_key(&s.session, item.data) {
                    let session = s.primary_session.clone();
                    let selected = key.clone();
                    card(t)
                        .padding(10.0)
                        .gap(6.0)
                        .child(label(&item.text, CARD_HEAD, t.ink).wrap_anywhere())
                        .child(
                            button("Open result", t, false)
                                .disabled(s.busy || s.sending)
                                .press_on_return()
                                .on_press(move |s: &mut State| {
                                    s.show_home_result(session.clone(), selected.clone())
                                }),
                        )
                } else {
                    components::render_surface(s, item.data, t)
                };
                col().w_full().gap(4.0).child(panel).child(
                    row()
                        .w_full()
                        .justify_end()
                        .gap(4.0)
                        .child(
                            catalog_ghost_icon(format!("snooze-{key}"), "Snooze", "clock-3", t)
                                .press_on_return()
                                .on_press(move |s: &mut State, tx: &mut Tx| {
                                    dispatch(
                                        s,
                                        tx,
                                        ComponentAction::SnoozeItem {
                                            item_id: key.clone(),
                                        },
                                    )
                                }),
                        )
                        .child(
                            catalog_ghost_icon(format!("done-{restore}"), "Mark done", "check", t)
                                .press_on_return()
                                .on_press(move |s: &mut State, tx: &mut Tx| {
                                    dispatch(
                                        s,
                                        tx,
                                        ComponentAction::DismissItem {
                                            item_id: restore.clone(),
                                        },
                                    )
                                }),
                        ),
                )
            }
            QueueKind::Setup => components::permission_card(s, item.data, t),
            QueueKind::Routine => unreachable!("routine opens its own detail"),
            _ => cards::approval(s, item.data, t),
        };
        let review = col().key(format!("focus-{}", item.id)).w_full();
        let review = if compact || wide_single {
            review.items_center()
        } else {
            review
        };
        stack = stack.child(crate::review_motion::home_review(
            review.child(panel.key(item.card_key.clone())),
            t,
        ));
    }
    let pane = |body: El| {
        col()
            .grow(1.0)
            .min_h(0.0)
            .min_w(0.0)
            .scroll(rune::ScrollSpec::default())
            .child(body.w_full().pb(24.0))
    };
    let mut greeting = greeting_el(&greeting, t).key("home-greeting");
    if home_failed && !home.is_null() {
        greeting = col().w_full().gap(8.0).child(greeting).child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    label("Home couldn’t refresh.", BODY, t.secondary)
                        .grow(1.0)
                        .wrap_anywhere(),
                )
                .child(
                    catalog_ghost_icon("home-refresh-retry", "Retry loading Home", "rotate-ccw", t)
                        .press_on_return()
                        .on_press(|s: &mut State| {
                            s.settings_errors.remove("home");
                            s.load("home");
                        }),
                ),
        );
    }
    let content = if wide_single {
        pane(
            col()
                .w_full()
                .gap(20.0)
                .child(
                    col()
                        .key("home-queue-title")
                        .focusable(true)
                        .tab_index(-1)
                        .label("Home")
                        .w_full()
                        .child(greeting),
                )
                .child(stack),
        )
        .w_full()
        .max_w(DETAIL_WIDTH)
    } else if !split {
        let panel = if detail {
            stack
        } else {
            col()
                .w_full()
                .max_w(560.0)
                .gap(20.0)
                .child(greeting)
                .child(left_col)
        };
        pane(if compact {
            review_motion::reveal_without_exit(panel, t)
        } else {
            panel
        })
        .w_full()
        .max_w(if detail || wide_empty {
            DETAIL_WIDTH
        } else {
            560.0
        })
    } else {
        col()
            .w_full()
            .max_w(HOME_WIDTH)
            .grow(1.0)
            .min_h(0.0)
            .gap(20.0)
            .child(greeting)
            .child(
                row()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .gap(WORKSPACE_COLUMN_GAP)
                    .child(
                        pane(left_col)
                            .key("home-queue-pane")
                            .w(QUEUE_WIDTH)
                            .grow(0.0)
                            .min_w(QUEUE_WIDTH)
                            .shrink_by(0.0),
                    )
                    .child(
                        pane(stack)
                            .key("home-review-pane")
                            .w(0.0)
                            .grow(1.0)
                            .max_w(DETAIL_WIDTH),
                    ),
            )
    };
    workspace_frame()
        .grow(1.0)
        .min_h(0.0)
        .pt(WORKSPACE_TOP)
        .items_center()
        .child(content)
}

fn calendar_card(event: &Value, t: Theme) -> El {
    let snooze = event_key(event);
    let dismiss = snooze.clone();
    let start = DateTime::parse_from_rfc3339(string(event, "start_iso"))
        .ok()
        .map(|dt| dt.with_timezone(&Local));
    // The full date is in the accessible time range below; do not repeat it
    // in a decorative date tile.
    let stamp = row()
        .size(30.0, 30.0)
        .shrink_by(0.0)
        .center()
        .radius(7.0)
        .fill(t.well)
        .child(catalog_icon("calendar", t.icon.md, t.secondary));
    let title = field(event, "title").unwrap_or("Untitled event");
    let when = field(event, "when_label").map_or_else(
        || {
            start.map_or_else(String::new, |dt| {
                dt.format("%a, %b %-d at %-I:%M %p").to_string()
            })
        },
        str::to_owned,
    );

    let mut meta = row().w_full().gap(6.0).flex_wrap().items_center();
    if !when.is_empty() {
        meta = meta.child(label(when, HOME_META, t.secondary));
    }
    if let Some(location) = field(event, "location") {
        meta = meta.child(
            label(location, META, t.secondary)
                .min_w(0.0)
                .wrap_anywhere(),
        );
    }

    let mut out = card(t)
        .key("home-event")
        .w_full()
        .padding(8.0)
        .gap(6.0)
        .child(
            row().w_full().items_start().gap(8.0).child(stamp).child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(
                        label(title, ROW_TITLE, t.ink)
                            .w_full()
                            .wrap_anywhere()
                            .max_lines(2)
                            .help(title),
                    )
                    .child(meta),
            ),
        );

    if let Some(summary) = field(event, "summary") {
        out = out.child(
            label(summary, HOME_DETAIL_TEXT, t.ink)
                .w_full()
                .wrap_anywhere(),
        );
    }

    let prep_prompt = format!("Prepare a brief for {title}.");
    let comment_prompt = format!("About {title}: ");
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
                    .px(9.0)
                    .press_on_return()
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::AddToDraft {
                                prompt: prep_prompt.clone(),
                            },
                        );
                    }),
            )
            .child(
                catalog_ghost_icon("event-comment", "Comment", "message-square", t)
                    .press_on_return()
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::AddToDraft {
                                prompt: comment_prompt.clone(),
                            },
                        );
                    }),
            )
            .child(
                catalog_ghost_icon("event-snooze", "Snooze", "clock-3", t)
                    .press_on_return()
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::SnoozeItem {
                                item_id: snooze.clone(),
                            },
                        );
                    }),
            )
            .child(
                catalog_ghost_icon("event-done", "Mark done", "check", t)
                    .press_on_return()
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::DismissItem {
                                item_id: dismiss.clone(),
                            },
                        );
                    }),
            ),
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
            "appearance": {"theme": "studio", "mode": mode}
        }),
    );
    s.page = Page::Home;
    s.docs.insert(
        "home",
        json!({
            "greeting": "Good afternoon, Alex",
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
            "args": {"to":"jordan.lee@northwind.com","cc":["team@northwind.com"],"subject":"Re: Northwind milestone check-in","body":"Hi Jordan,\n\nThe Northwind handoff is confirmed for Friday, December 11. I’ll share the updated 4-milestone checklist ahead of our 2:00 PM sync today.\n\nBest,\nAlex"},
            "preview": {
                "kind": "email",
                "source": "gmail",
                "sender_name": "Jordan Lee",
                "cc_label": "Cc, Bcc (1)",
                "subject": "Re: Northwind milestone check-in",
                "messages": [{"sender":"Jordan Lee","body_text":"Can you confirm the handoff date before our sync?"}],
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
    use rune::{Env, TextEdit};

    #[test]
    fn compact_queue_opens_the_selected_review_and_back_restores_queue() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s
            })
            .headless_runtime((720.0, 510.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("home-queue").is_some());
        assert!(rt.find("approval-launch-decisions").is_none());
        rt.click("queue-approval:launch-decisions");
        assert!(rt.find("review-back").is_some());
        assert!(rt.find("approval-launch-decisions").is_some());
        assert!(rt.find("home-queue").is_none());
        rt.click("review-back");
        assert!(rt.find("queue-approval:launch-decisions").is_some());
        assert!(rt.find("approval-launch-decisions").is_none());
        assert!(!rt.state.sending);
    }

    #[test]
    fn long_queue_text_wraps_and_resolved_review_never_keeps_stale_controls() {
        let mut rt = crate::app()
            .init(|| {
                let mut state = State::default();
                preview(&mut state);
                state.snapshot.pending_approvals[0]["queue_label"] =
                    json!("Long project review and release notes ".repeat(4));
                state
            })
            .headless_runtime((720.0, 510.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        let queue_key = "queue-approval:email-jordan";
        let ([x, _, width, height], _) = rt.presented(queue_key).unwrap();
        let ([workspace_x, _, workspace_width, _], _) = rt.presented("workspace").unwrap();
        assert!(x >= workspace_x && x + width <= workspace_x + workspace_width);
        assert!(height > 30.0, "long queue copy should wrap");
        rt.update(|_, tx| tx.focus(queue_key, true));
        rt.frame(0.0);
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.0);
        assert!(rt.find("approval-email-jordan").is_some());
        assert_eq!(rt.presented_focus_key(), Some("review-back"));
        rt.update(|state, _| {
            state.snapshot.pending_approvals.remove(0);
        });
        rt.frame(0.0);
        assert!(rt.find("home-queue").is_some());
        assert!(rt.find("approval-email-jordan").is_none());
        assert!(rt.find("review-back").is_none());
        assert!(!rt.state.sending);
    }

    #[test]
    fn short_wide_home_keeps_only_the_selected_card_in_view() {
        let mut state = State::default();
        preview(&mut state);
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((1120.0, 510.0), Env::default());
        rt.frame(0.0);
        let last = "approval-launch-decisions";
        assert!(rt.find(last).is_none());
        assert!(rt.find("approval-email-jordan").is_some());
        assert!(rt.find("home-event").is_none());
        rt.click("queue-approval:launch-decisions");
        rt.settle_all();
        rt.frame(0.1);
        let ([_, y, _, h], _) = rt.presented(last).unwrap();
        assert!(y >= 8.0 && y + h <= 502.0, "last card spans {y}..{}", y + h);
        assert!(rt.find("approval-email-jordan").is_none());
        assert!(rt.presented("home-left").unwrap().0[1] >= 8.0);
        assert!(rt.find("Review routine").is_none());
        rt.click("queue-routine:weekly-brief");
        assert!(rt.state.page == Page::Routines);
        assert_eq!(rt.state.doc("routine-detail")["id"], "weekly-brief");
    }

    #[test]
    fn calendar_and_approval_followups_open_chat_without_sending() {
        let mut state = State::default();
        preview(&mut state);
        state.draft = TextEdit::new("Keep my draft");
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((1440.0, 1024.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("draft").is_none());
        let id = event_key(&rt.state.doc("home")["next_event"]);
        rt.click(&format!("queue-{id}"));
        rt.click("event-comment");
        assert!(rt.state.page == Page::Chat);
        assert!(
            rt.state
                .draft
                .text
                .starts_with("Keep my draft\nAbout Northwind project sync")
        );
        rt.click("Home");
        rt.click("queue-approval:email-jordan");
        rt.click("email-comment-email-jordan");
        assert!(rt.state.page == Page::Chat);
        assert!(rt.find("revise-email-jordan").is_some());
        rt.click("Home");
        rt.click("queue-approval:launch-decisions");
        rt.click("approval-comment-launch-decisions");
        assert!(rt.state.page == Page::Chat);
        assert!(rt.find("revise-launch-decisions").is_some());
        assert_eq!(rt.state.snapshot.pending_approvals.len(), 2);
        assert!(!rt.state.sending);
    }

    #[test]
    fn server_surface_actions_follow_the_revision_and_preserve_drafts() {
        let mut state = State::default();
        preview(&mut state);
        state.snapshot.pending_approvals.clear();
        state.draft = TextEdit::new("Notes");
        let event = json!({"surface_id":"sync","surface":"both","schema_version":2,"revision":1,"status":"completed","title":"Meeting","root":{"kind":"event_list","items":[{"date_month":"Dec","date_day":"17","time_range":"10:00","title":"Team review"}]}});
        state.docs.insert("home", json!({"surfaces":[event]}));
        state.snapshot.surfaces.push(event);
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((1120.0, 780.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.click("queue-surface:preview:sync:1");
        rt.click("snooze-surface:preview:sync:1");
        rt.click("Until restored");
        assert!(rt.find("Prep brief").is_none());
        rt.update(|s, _| s.snapshot.surfaces[0]["revision"] = json!(2));
        rt.frame(0.1);
        rt.click("queue-surface:preview:sync:2");
        rt.click("Prep brief");
        assert!(rt.state.page == Page::Chat);
        assert!(
            rt.state
                .draft
                .text
                .starts_with("Notes\nPrepare a brief for Team review")
        );
    }
    #[test]
    fn later_disclosure_and_restore_are_keyboard_reachable_at_both_widths() {
        for (width, height) in [(720.0, 510.0), (1120.0, 780.0)] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview(&mut s);
                    s
                })
                .headless_runtime((width, height), Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            let item_id = rt.state.snoozed.iter().next().unwrap().clone();
            let restore = format!("restore-{item_id}");
            assert!(rt.find(&restore).is_none());
            assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
                node.label()
                    .is_some_and(|label| label.starts_with("Later, "))
            }));
            rt.update(|_, tx| tx.focus("home-later-toggle", true));
            rt.frame(0.0);
            rt.key(rune::KeyEvent {
                key: rune::Key::Enter,
                mods: Default::default(),
            });
            rt.frame(0.0);
            assert!(rt.state.show_snoozed);
            assert!(rt.find(&restore).is_some());
            rt.update(|_, tx| tx.focus(&restore, true));
            rt.frame(0.0);
            rt.key(rune::KeyEvent {
                key: rune::Key::Enter,
                mods: Default::default(),
            });
            rt.frame(0.0);
            assert!(!rt.state.snoozed.contains(&item_id));
            let queue = format!("queue-{item_id}");
            assert!(rt.find(&queue).is_some());
            assert_eq!(rt.presented_focus_key(), Some(queue.as_str()));
        }
    }

    #[test]
    fn queue_selection_and_snooze_later_restore_work() {
        let mut state = State::default();
        preview(&mut state);
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((1120.0, 780.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("home-later-toggle").is_some());
        assert!(rt.find("home-event").is_none());

        let id = event_key(&rt.state.doc("home")["next_event"]);
        rt.click(&format!("queue-{id}"));
        rt.frame(0.0);
        assert_eq!(rt.state.home_selected.as_deref(), Some(id.as_str()));

        rt.click("event-snooze");
        rt.click("1 hour");
        assert!(rt.state.snooze_until.contains_key(&id));
        rt.frame(0.0);
        assert!(rt.state.snoozed.contains(&id));
        assert!(rt.find("home-event").is_none());

        rt.click("home-later-toggle");
        rt.frame(0.0);
        assert!(rt.find(&format!("restore-{id}")).is_some());

        rt.click(&format!("restore-{id}"));
        rt.frame(0.0);
        assert!(!rt.state.snoozed.contains(&id));
        assert!(!rt.state.snooze_until.contains_key(&id));
        rt.click(&format!("queue-{id}"));
        rt.click("event-done");
        assert!(rt.find("home-event").is_none());
        rt.state.docs.get_mut("home").unwrap()["next_event"]["start_iso"] =
            json!("2027-01-10T14:00:00-06:00");
        rt.invalidate();
        rt.frame(0.2);
        let new_id = event_key(&rt.state.doc("home")["next_event"]);
        rt.click(&format!("queue-{new_id}"));
        assert!(rt.find("home-event").is_some());
    }
}

#[test]
fn unloaded_home_with_an_error_offers_retry_instead_of_a_spinner() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s.docs.remove("home");
            s.snapshot.pending_approvals.clear();
            s.error = Some("Connection interrupted".into());
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.frame(0.0);
    assert!(rt.find("home-retry").is_some());
    rt.update(|s, _| {
        s.docs.insert("home", json!({}));
        s.error = None;
    });
    rt.frame(0.0);
    assert!(rt.find("home-retry").is_none());
    assert!(rt.find("home-empty").is_some());
    assert!(rt.find("home-review-pane").is_none());
    rt.click("Chat");
    assert!(rt.state.page == Page::Chat);
}

#[test]
fn selected_home_review_survives_resizing_between_compact_and_wide() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    rt.click("queue-approval:launch-decisions");
    assert!(rt.find("approval-launch-decisions").is_some());
    assert!(rt.find("home-queue").is_none());
    rt.set_viewport((1120.0, 780.0), 1.0);
    rt.frame(0.0);
    assert!(rt.find("home-queue").is_some());
    assert!(rt.find("approval-launch-decisions").is_some());
    rt.set_viewport((720.0, 510.0), 1.0);
    rt.frame(0.0);
    assert!(rt.find("approval-launch-decisions").is_some());
    assert!(rt.find("review-back").is_some());
    assert_eq!(
        rt.state.home_selected.as_deref(),
        Some("approval:launch-decisions")
    );
    assert!(!rt.state.busy && !rt.state.sending);
}

#[cfg(test)]
mod queue_priority_tests {
    use super::*;

    #[test]
    fn actual_decisions_and_sooner_calendar_are_ahead_of_passive_updates() {
        let mut state = State::default();
        state.primary_session = "main".to_owned();
        state.session = "main".to_owned();
        state.snapshot.pending_approvals = vec![
            json!({"approval_id":"other","tool":"approve_change","title":"Review plan"}),
            json!({"approval_id":"mail","tool":"send_email","title":"Review draft"}),
        ];
        state.snapshot.pending_setup =
            vec![json!({"capability":"browser","label":"Set up access"})];
        state.snapshot.surfaces = vec![
            json!({"surface_id":"waiting","surface":"home","status":"awaiting_input"}),
            json!({"surface_id":"report","surface":"home","status":"completed"}),
        ];
        state.docs.insert(
            "routines",
            json!({"routines":[
                {"routine_id":"uncertain","title":"Check delivery","pause_reason":"uncertain"}
            ]}),
        );
        let home = json!({
            "now_iso":"2026-12-18T13:00:00-06:00",
            "next_event":{"title":"Meeting","start_iso":"2026-12-18T20:00:00Z"},
            "needs_you":[{"id":"routine:done","title":"Finished digest"}]
        });
        let queue = collect_queue(&state, &home);
        assert_eq!(queue[0].id, "approval:other");
        assert_eq!(
            queue[1].id, "approval:mail",
            "mail does not jump the decision queue"
        );
        assert!(queue[2].kind == QueueKind::Calendar);
        assert_eq!(queue[3].id, "setup:browser");
        assert_eq!(queue[4].id, "routine:uncertain");
        assert_eq!(queue[5].id, "surface:main:waiting:1");
        assert!(queue[..6].iter().all(|item| !item.is_update()));
        assert_eq!(queue[6].id, "routine:done");
        assert_eq!(queue[7].id, "surface:main:report:1");
        assert!(queue[6..].iter().all(QueueItem::is_update));
    }

    #[test]
    fn ordinary_past_and_malformed_calendar_starts_never_get_urgent_rank() {
        let mut state = State::default();
        state.snapshot.pending_setup =
            vec![json!({"capability":"browser","label":"Set up access"})];
        for start in [
            "2026-12-18T20:00:01Z",
            "2026-12-18T18:59:59Z",
            "unspecified",
        ] {
            let home = json!({
                "now_iso":"2026-12-18T13:00:00-06:00",
                "next_event":{"title":"Meeting","start_iso":start}
            });
            let queue = collect_queue(&state, &home);
            assert_eq!(queue[0].id, "setup:browser");
            assert!(queue[1].kind == QueueKind::Calendar && !queue[1].is_update());
        }
    }
}

#[test]
fn confirmed_review_advances_only_after_the_receipt_beat() {
    for reduced in [false, true] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s
            })
            .headless_runtime((1120.0, 780.0), rune::Env::default());
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.0);
        let current = "approval-email-jordan";
        let next = "approval-launch-decisions";
        let next_row = "queue-approval:launch-decisions";
        let original_y = rt.presented(next_row).unwrap().0[1];
        let original = rt.presented("focus-approval:email-jordan").unwrap().0;
        assert!(rt.find(current).is_some());
        assert!(rt.find(next).is_none());
        rt.update(|s, tx| {
            let snapshot = Snapshot {
                pending_approvals: s.snapshot.pending_approvals.clone(),
                ..Snapshot::default()
            };
            assert!(!s.apply_live_event(
                crate::api::Event {
                    kind: "approval.granted".into(),
                    data: json!({"approval_id":"email-jordan"}),
                    seq: 1,
                    live: false,
                },
                Some(snapshot),
                tx
            ));
        });
        rt.frame(0.0);
        assert!(rt.find(current).is_some());
        assert!(rt.find("home-resolution-receipt").is_none());
        rt.update(|s, tx| {
            let snapshot = Snapshot {
                pending_approvals: s.snapshot.pending_approvals[1..].to_vec(),
                ..Snapshot::default()
            };
            assert!(s.apply_live_event(
                crate::api::Event {
                    kind: "approval.granted".into(),
                    data: json!({"approval_id":"email-jordan"}),
                    seq: 2,
                    live: false,
                },
                Some(snapshot),
                tx
            ));
        });
        rt.frame(0.0);
        assert!(
            rt.find(current).is_none(),
            "removed review no longer owns buttons"
        );
        assert_eq!(rt.find("home-resolution-receipt").is_some(), reduced);
        assert!(rt.find(next).is_none());
        if !reduced {
            let first_y = rt.presented(next_row).unwrap().0[1];
            assert!((first_y - original_y).abs() < 1.0);
        }
        for _ in 0..25 {
            rt.frame(0.016);
        }
        let receipt = rt.presented("home-resolution-receipt").unwrap().0;
        assert!((original[0] - receipt[0]).abs() < 1.0);
        assert!((original[1] - receipt[1]).abs() < 1.0);
        assert!(rt.find(next).is_none());
        let after_y = rt.presented(next_row).unwrap().0[1];
        assert!(after_y < original_y - 20.0, "next queue row reflows");
        assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
            node.label().is_some_and(|text| {
                text.starts_with("Approved: Email to jordan.lee") && !text.contains("Sent")
            })
        }));
        rt.update(|s, _| {
            s.snapshot.transcript.push(
                serde_json::from_value(json!({
                    "role":"assistant", "text":"", "approval_receipts":[
                        {"approval_id":"different", "decision":"approved", "status":"confirmed"},
                        {"approval_id":"email-jordan", "decision":"approved", "status":"unknown"}
                    ]
                }))
                .unwrap(),
            );
        });
        rt.frame(0.016);
        assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
            node.label()
                .is_some_and(|text| text.starts_with("Approved: Email to jordan.lee"))
        }));
        rt.update(|s, _| {
            s.snapshot.transcript.last_mut().unwrap().approval_receipts[1]["status"] =
                json!("confirmed");
        });
        rt.frame(0.016);
        assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
            node.label()
                .is_some_and(|text| text.starts_with("Sent email to jordan.lee"))
        }));
        for _ in 0..100 {
            rt.frame(0.016);
        }
        assert!(rt.find("home-resolution-receipt").is_some());
        assert!(rt.find(next).is_none());
        for _ in 0..55 {
            rt.frame(0.016);
            assert!(
                rt.presented("focus-approval:launch-decisions")
                    .is_none_or(|(rect, _)| { rect[1] >= original[1] - 1.0 })
            );
        }
        assert!(rt.find("home-resolution-receipt").is_none());
        let incoming = rt.presented("focus-approval:launch-decisions").unwrap().0;
        assert!((original[0] - incoming[0]).abs() < 1.0);
        assert!((original[1] - incoming[1]).abs() < 1.0);
    }
}

#[test]
fn compact_decline_releases_last_card_and_shows_empty_without_replaying() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s.snapshot.pending_approvals.truncate(1);
            s.docs
                .insert("home", json!({"greeting":"Good afternoon, Alex"}));
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    rt.click("queue-approval:email-jordan");
    assert!(rt.find("email-deny-email-jordan").is_some());
    rt.click("email-deny-email-jordan");
    assert!(rt.state.error.is_some());
    assert!(rt.find("approval-email-jordan").is_some());
    assert!(rt.find("home-resolution-receipt").is_none());
    rt.update(|s, tx| {
        let approval = || crate::api::Event {
            kind: "approval.resolved".into(),
            data: json!({"approval_id":"email-jordan","approved":false}),
            seq: 3,
            live: false,
        };
        assert!(s.apply_live_event(approval(), Some(Snapshot::default()), tx));
        assert!(!s.apply_live_event(approval(), Some(Snapshot::default()), tx));
    });
    rt.frame(0.0);
    assert!(rt.find("home-empty-chat").is_none());
    assert!(rt.find("email-deny-email-jordan").is_none());
    assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
        node.label()
            .is_some_and(|text| text.starts_with("Declined: Email to "))
    }));
    for _ in 0..160 {
        rt.frame(0.016);
    }
    assert!(rt.find("home-empty").is_some());
    assert!(rt.find("home-empty-chat").is_none());
}

#[test]
fn rapid_distinct_decisions_keep_only_one_receipt_and_do_not_leave_history() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s.docs
                .insert("home", json!({"greeting":"Good afternoon, Alex"}));
            s
        })
        .headless_runtime((1120.0, 780.0), rune::Env::default());
    rt.frame(0.0);
    for (id, kind, seq) in [
        ("email-jordan", "approval.granted", 1),
        ("launch-decisions", "approval.denied", 2),
    ] {
        rt.update(move |s, tx| {
            let snapshot = Snapshot {
                pending_approvals: s.snapshot.pending_approvals[1..].to_vec(),
                ..Snapshot::default()
            };
            assert_eq!(
                s.apply_live_event(
                    crate::api::Event {
                        kind: kind.into(),
                        data: json!({"approval_id":id}),
                        seq,
                        live: false,
                    },
                    Some(snapshot),
                    tx
                ),
                seq == 1
            );
        });
        rt.frame(0.016);
    }
    for _ in 0..25 {
        rt.frame(0.016);
    }
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|node| node.key.as_deref() == Some("home-resolution-receipt"))
            .count(),
        1
    );
    assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
        node.label()
            .is_some_and(|text| text.starts_with("Approved: Email to "))
    }));
    for _ in 0..145 {
        rt.frame(0.016);
    }
    assert!(rt.find("home-resolution-receipt").is_none());
    assert!(rt.find("home-empty").is_some());
    assert!(rt.find("home-empty-chat").is_none());
}

#[cfg(test)]
#[test]
fn wide_automatic_review_receipt_survives_a_narrow_resize() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s
        })
        .headless_runtime((1120.0, 780.0), rune::Env::default());
    rt.frame(0.0);
    assert!(rt.state.home_selected.is_none());
    assert!(rt.find("approval-email-jordan").is_some());
    rt.update(|s, tx| {
        let remaining = Snapshot {
            pending_approvals: s.snapshot.pending_approvals[1..].to_vec(),
            ..Snapshot::default()
        };
        assert!(s.apply_live_event(
            crate::api::Event {
                kind: "approval.granted".into(),
                data: json!({"approval_id": "email-jordan"}),
                seq: 1,
                live: false,
            },
            Some(remaining),
            tx
        ));
    });
    for _ in 0..25 {
        rt.frame(0.016);
    }
    assert!(rt.find("home-resolution-receipt").is_some());
    rt.set_viewport((720.0, 510.0), 1.0);
    rt.frame(0.016);
    assert!(rt.find("home-resolution-receipt").is_some());
    assert!(rt.find("review-back").is_some());
    assert!(rt.find("approval-email-jordan").is_none());
    for _ in 0..140 {
        rt.frame(0.016);
    }
    assert!(rt.find("home-resolution-receipt").is_none());
    assert!(rt.find("queue-approval:launch-decisions").is_some());
}

#[cfg(test)]
#[test]
fn an_expiration_is_explained_without_preserving_any_review_actions() {
    for (kind, data) in [
        ("approval.expired", json!({"approval_id":"email-jordan"})),
        (
            "approval.denied",
            json!({"approval_id":"email-jordan", "expired":true}),
        ),
    ] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s
            })
            .headless_runtime((720.0, 510.0), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.click("queue-approval:email-jordan");
        assert!(rt.find("approval-email-jordan").is_some());
        rt.update(|s, tx| {
            let remaining = Snapshot {
                pending_approvals: s.snapshot.pending_approvals[1..].to_vec(),
                ..Snapshot::default()
            };
            assert!(s.apply_live_event(
                crate::api::Event {
                    kind: kind.into(),
                    data,
                    seq: 1,
                    live: false,
                },
                Some(remaining),
                tx
            ));
        });
        rt.frame(0.0);
        assert!(rt.find("approval-email-jordan").is_none());
        assert!(rt.find("email-deny-email-jordan").is_none());
        assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
            node.label()
                .is_some_and(|label| label.starts_with("Expired: Email to "))
        }));
        for _ in 0..160 {
            rt.frame(0.016);
        }
        assert!(rt.find("approval-launch-decisions").is_some());
        assert!(rt.find("home-resolution-receipt").is_none());
    }
}

#[test]
fn changing_home_review_or_returning_to_queue_discards_high_risk_confirmation() {
    for size in [(720.0, 510.0), (1120.0, 780.0)] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s.snapshot.pending_approvals[0]["review"] =
                    json!({"risk":"high", "concern":"exfiltration"});
                s
            })
            .headless_runtime(size, rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        let email = "queue-approval:email-jordan";
        let other = "queue-approval:launch-decisions";
        rt.click(email);
        rt.click("email-send-email-jordan");
        assert!(rt.find("email-send-email-jordan-confirm").is_some());
        if size.0 < 840.0 {
            rt.key(rune::KeyEvent {
                key: Key::Escape,
                mods: Default::default(),
            });
            rt.frame(0.0);
            assert!(rt.find(email).is_some());
            assert_eq!(rt.presented_focus_key(), Some(email));
        } else {
            rt.click(other);
            rt.frame(0.0);
            assert!(rt.find("approval-launch-decisions").is_some());
        }
        assert!(!rt.state.flags.iter().any(|key| key.starts_with("confirm:")));
        rt.click(email);
        assert!(rt.find("email-send-email-jordan").is_some());
        assert!(rt.find("email-send-email-jordan-confirm").is_none());
        assert_eq!(rt.state.snapshot.pending_approvals.len(), 2);
        assert!(!rt.state.busy);
    }
}

#[test]
fn home_calendar_comment_keyboard_opens_the_primary_chat_and_retains_draft() {
    for size in [(720.0, 510.0), (1120.0, 780.0)] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s.draft = rune::TextEdit::new("Existing draft");
                s
            })
            .headless_runtime(size, rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        let id = event_key(&rt.state.doc("home")["next_event"]);
        rt.click(&format!("queue-{id}"));
        rt.update(|_, tx| tx.focus("event-comment", true));
        rt.frame(0.0);
        rt.key(rune::KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.0);
        assert!(rt.state.page == Page::Chat);
        assert_eq!(rt.state.session, rt.state.primary_session);
        assert!(
            rt.state
                .draft
                .text
                .starts_with("Existing draft\nAbout Northwind")
        );
        assert!(!rt.state.sending);
    }
}

#[test]
fn compact_review_and_queue_share_workspace_centerline() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    let ([base_x, _, base_w, _], _) = rt.presented("workspace").unwrap();
    let center = base_x + base_w / 2.0;
    let ([queue_x, _, queue_w, _], _) = rt.presented("home-queue").unwrap();
    assert!((queue_x + queue_w / 2.0 - center).abs() < 1.0);
    rt.click("queue-approval:email-jordan");
    let ([review_x, _, review_w, _], _) = rt.presented("approval-email-jordan").unwrap();
    assert!((review_x + review_w / 2.0 - center).abs() < 1.0);
}

#[test]
fn undo_is_visible_only_while_the_marked_done_item_is_still_restorable() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s
        })
        .headless_runtime((1120.0, 780.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    let id = event_key(&rt.state.doc("home")["next_event"]);
    rt.click(&format!("queue-{id}"));
    rt.click("event-done");
    assert!(rt.find("home-undo-dismiss").is_some());
    rt.update(|_, tx| tx.focus("home-undo-dismiss", true));
    rt.frame(0.0);
    rt.key(rune::KeyEvent {
        key: Key::Enter,
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert_eq!(
        rt.presented_focus_key(),
        Some(format!("queue-{id}").as_str())
    );
    assert!(rt.find("home-undo-dismiss").is_none());
    rt.click(&format!("queue-{id}"));
    rt.click("event-done");
    assert!(rt.find("home-undo-dismiss").is_some());
    rt.update(|s, _| {
        s.docs.get_mut("home").unwrap()["next_event"]["start_iso"] =
            json!("2027-01-10T14:00:00-06:00");
    });
    rt.frame(0.0);
    assert!(rt.find("home-undo-dismiss").is_none());
}

/// Exercise the native queue and compact detail under every approved palette,
/// including multilingual and long labels. Optionally capture real CPU-rendered
/// proof for local design QA without adding any production demo chrome.
#[test]
fn home_presentation_matrix_preserves_lane_and_keyboard_controls() {
    for theme in ["studio", "paper", "stone"] {
        for mode in ["light", "dark"] {
            for size in [(720.0, 510.0), (1120.0, 780.0)] {
                let mut rt = crate::app()
                    .init(move || {
                        let mut s = State::default();
                        preview(&mut s);
                        s.docs.get_mut("settings").unwrap()["appearance"] =
                            json!({"theme":theme,"mode":mode});
                        s.docs.get_mut("home").unwrap()["greeting"] =
                            json!("Good afternoon, Aleksandra Wiśniewska-Kowalczyk");
                        s.snapshot.pending_approvals[0]["queue_label"] =
                            json!("Quarterly release notes · 東京研究チーム · Northwind readiness, deadlines and ownership");
                        s
                    })
                    .headless_runtime(size, rune::Env::default());
                rt.set_system_reduced_motion(true);
                rt.frame(0.0);
                let ([wx, _, ww, _], _) = rt.presented("workspace").unwrap();
                let ([qx, _, qw, _], _) = rt.presented("home-queue").unwrap();
                assert!(qx >= wx && qx + qw <= wx + ww);
                if size.0 < 840.0 {
                    assert!((qx + qw / 2.0 - (wx + ww / 2.0)).abs() < 1.0);
                }
                rt.click("queue-approval:launch-decisions");
                assert!(rt.find("approval-launch-decisions").is_some());
                let ([rx, _, rw, _], _) = rt.presented("approval-launch-decisions").unwrap();
                assert!(rx >= wx && rx + rw <= wx + ww);
                if size.0 < 840.0 {
                    assert!((rx + rw / 2.0 - (wx + ww / 2.0)).abs() < 1.0);
                }
                if let Some(dir) = std::env::var_os("BUD_HOME_ROUTINES_QA_IMAGES") {
                    let path = std::path::PathBuf::from(dir)
                        .join(format!("home-review-{theme}-{mode}-{}.png", size.0));
                    let physical = (size.0 as u32, size.1 as u32);
                    let pixels = crate::cpu_frame(&mut rt, physical).unwrap();
                    rune::render::write_png(&path, physical.0, physical.1, &pixels).unwrap();
                }
            }
        }
    }
}

#[test]
fn pending_home_queue_uses_verified_tool_identity_without_leaking_arguments() {
    let mut s = State::default();
    s.snapshot.pending_approvals = vec![
        json!({"approval_id":"create","tool":"workspace_create","args":{"path":"private/report.md","content":"sensitive body"}}),
        json!({"approval_id":"update","tool":"workspace_update","args":{"path":"folder/draft.md","content":"private text","expected_revision":"abc"}}),
        json!({"approval_id":"malformed","tool":"workspace_create","args":{"path":"../private/account.txt","content":"secret"}}),
        json!({"approval_id":"unknown","tool":"arbitrary_secret_command","title":"secret title","args":{"password":"secret"}}),
        json!({"approval_id":"calendar","tool":"create_event","args":{"title":"Review meeting","start":"2026-12-22T12:00:00-06:00","end":"2026-12-22T13:00:00-06:00","attendees":[]}}),
        json!({"approval_id":"permission","tool":"enable_browser","args":{}}),
    ];
    let queue = collect_queue(&s, s.doc("home"));
    for (id, glyph, title) in [
        ("create", "file-text", "Create workspace file: report.md"),
        ("update", "file-text", "Replace workspace file: draft.md"),
        ("malformed", "file-text", "Action ready for review"),
        ("unknown", "clock-3", "Action ready for review"),
        (
            "calendar",
            "calendar",
            "Create calendar event: Review meeting",
        ),
        ("permission", "lock", "Enable browser access"),
    ] {
        let row = queue
            .iter()
            .find(|q| q.id == format!("approval:{id}"))
            .unwrap();
        assert_eq!(queue_glyph(row), glyph);
        assert_eq!(row.text, title);
        assert!(crate::icon_motion::lookup(glyph).is_some());
        assert!(!row.text.contains("private/"));
        assert!(!row.text.contains("secret"));
        assert!(row.priority(Local::now().fixed_offset()) == QueuePriority::NeedsDecision);
    }
}

#[test]
fn compact_home_focus_ring_stays_inside_the_scroll_clip() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s.snapshot.pending_approvals = vec![json!({
                "approval_id":"file","tool":"workspace_create",
                "args":{"path":"report.md","content":"Draft for approval."}
            })];
            s.docs.get_mut("home").unwrap()["next_event"] = Value::Null;
            s.docs.get_mut("home").unwrap()["needs_you"] = json!([]);
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    let dir = std::env::var_os("BUD_HOME_ROUTINES_QA_IMAGES").map(std::path::PathBuf::from);
    if let Some(dir) = &dir {
        let pixels = crate::cpu_frame(&mut rt, (720, 510)).unwrap();
        rune::render::write_png(&dir.join("pending-workspace-file.png"), 720, 510, &pixels)
            .unwrap();
    }
    rt.click("queue-approval:file");
    rt.settle_all();
    rt.frame(0.0);
    let (rect, _) = rt.presented("review-back").unwrap();
    assert_eq!(rt.presented_focus_key(), Some("review-back"));
    let t = Theme::new(&rt.state.doc("settings")["appearance"], false);
    let c = t.interaction.focus_ring;
    let border = if rt.srgb_blend() {
        c.premul_srgb(1.0)
    } else {
        c.premul(1.0)
    };
    let matching_ring = rt
        .instances
        .iter()
        .find(|i| {
            i.border
                .iter()
                .zip(border)
                .all(|(got, want)| (got - want).abs() < 0.02)
                && (i.params[0] - 1.0).abs() < 0.1
                && i.rect
                    .iter()
                    .zip(rect)
                    .all(|(got, want)| (got - want).abs() < 0.5)
        })
        .expect("inset focus outline on the compact review back button");
    let clip = matching_ring.clip;
    let ring = matching_ring.rect;
    assert!(
        ring[0] >= clip[0] - 0.5
            && ring[0] + ring[2] <= clip[2] + 0.5
            && ring[1] >= clip[1] - 0.5
            && ring[1] + ring[3] <= clip[3] + 0.5,
        "ring {ring:?} must stay inside clip {clip:?}"
    );
    if let Some(dir) = &dir {
        let pixels = crate::cpu_frame(&mut rt, (720, 510)).unwrap();
        rune::render::write_png(
            &dir.join("pending-workspace-file-review.png"),
            720,
            510,
            &pixels,
        )
        .unwrap();
    }
    rt.key(rune::KeyEvent {
        key: Key::Enter,
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert_eq!(rt.presented_focus_key(), Some("queue-approval:file"));
    assert!(!rt.state.sending);
    assert_eq!(rt.state.snapshot.pending_approvals.len(), 1);
}
#[cfg(test)]
#[test]
fn approved_email_receipt_never_repeats_a_destination_superseded_by_direct_edit() {
    for (kind, args_override, expected) in [
        (
            "approval.granted",
            Some(
                json!({"to":["edited@example.test"],"subject":"Updated subject","body":"Owner's exact message."}),
            ),
            "Sent email to edited@example.test: Updated subject",
        ),
        ("approval.resolved", None, "Sent email"),
        (
            "approval.granted",
            Some(json!({"subject":"Malformed override"})),
            "Sent email",
        ),
    ] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s
            })
            .headless_runtime((1120., 780.), rune::Env::default());
        rt.frame(0.0);
        let mut data = json!({"approval_id":"email-jordan","approved":true});
        if let Some(args) = args_override {
            data["args_override"] = args;
        }
        rt.update(move |s,tx| {
            let snapshot=Snapshot{
                pending_approvals:s.snapshot.pending_approvals[1..].to_vec(),
                transcript:serde_json::from_value(json!([
                    {"role":"assistant","text":"Delivered.","approval_receipts":[
                        {"approval_id":"email-jordan","decision":"approved","status":"confirmed","label":"Sent email"}
                    ]}
                ])).unwrap(),
                ..Snapshot::default()
            };
            assert!(s.apply_live_event(crate::api::Event{kind:kind.into(),data,seq:1,live:false},Some(snapshot),tx));
        });
        for _ in 0..25 {
            rt.frame(0.016);
        }
        let receipt = rt
            .elements()
            .into_iter()
            .find(|node| node.key.as_deref() == Some("home-resolution-receipt"))
            .unwrap();
        assert_eq!(
            receipt.text.as_deref(),
            Some(expected),
            "{kind} must report only authoritative final destination"
        );
    }
}

#[test]
fn lone_wide_review_is_the_queue_and_receipt_stays_in_its_lane() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s.snapshot.pending_approvals = vec![json!({
                "approval_id":"file",
                "tool":"workspace_create",
                "args":{"path":"report.md","content":"Draft for approval."}
            })];
            s.docs
                .insert("home", json!({"greeting":"Good afternoon, Alex"}));
            s
        })
        .headless_runtime((1120.0, 780.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    let ([wx, _, ww, _], _) = rt.presented("workspace").unwrap();
    let ([x, y, w, _], _) = rt.presented("approval-file").unwrap();
    assert!((x + w / 2.0 - (wx + ww / 2.0)).abs() < 1.0);
    assert!(rt.find("queue-approval:file").is_none());
    assert!(rt.find("review-back").is_none());
    if let Some(dir) = std::env::var_os("BUD_HOME_ROUTINES_QA_IMAGES") {
        let path = std::path::PathBuf::from(dir).join("home-single-wide.png");
        let pixels = crate::cpu_frame(&mut rt, (1120, 780)).unwrap();
        rune::render::write_png(&path, 1120, 780, &pixels).unwrap();
    }
    rt.update(|s, tx| {
        assert!(s.apply_live_event(
            crate::api::Event {
                kind: "approval.resolved".into(),
                data: json!({"approval_id":"file","approved":false}),
                seq: 1,
                live: false,
            },
            Some(Snapshot::default()),
            tx,
        ));
    });
    rt.frame(0.0);
    let ([rx, ry, rw, _], _) = rt.presented("home-resolution-receipt").unwrap();
    assert!((rx + rw / 2.0 - (wx + ww / 2.0)).abs() < 1.0);
    assert!(
        (ry - y).abs() < 1.0,
        "single receipt moved from {y} to {ry}"
    );
    assert!(rt.find("approval-file").is_none());
    for _ in 0..150 {
        rt.frame(0.016);
    }
    assert!(rt.find("home-empty").is_some());
    let ([ex, _, ew, _], _) = rt.presented("home-empty").unwrap();
    assert!((ex + ew / 2.0 - (wx + ww / 2.0)).abs() < 1.0);
    assert!((ex - x).abs() < 1.0, "empty lane shifted from {x} to {ex}");
    if let Some(dir) = std::env::var_os("BUD_HOME_ROUTINES_QA_IMAGES") {
        let path = std::path::PathBuf::from(dir).join("home-single-empty-wide.png");
        let pixels = crate::cpu_frame(&mut rt, (1120, 780)).unwrap();
        rune::render::write_png(&path, 1120, 780, &pixels).unwrap();
    }
}

#[test]
fn single_review_keeps_queue_when_other_work_arrives_or_is_snoozed() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s.snapshot.pending_approvals.truncate(1);
            s.docs.insert("home", json!({}));
            s
        })
        .headless_runtime((1120.0, 780.0), rune::Env::default());
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    assert!(rt.find("queue-approval:email-jordan").is_none());
    rt.set_viewport((720.0, 510.0), 1.0);
    rt.frame(0.0);
    assert!(rt.find("queue-approval:email-jordan").is_some());
    assert!(rt.find("approval-email-jordan").is_none());
    rt.set_viewport((1120.0, 780.0), 1.0);
    rt.frame(0.0);
    rt.update(|s, _| {
        s.docs.insert(
            "home",
            json!({"needs_you":[{"id":"routine:daily-digest","title":"Daily inbox digest ready"}]}),
        );
    });
    rt.frame(0.0);
    assert!(rt.find("home-later-toggle").is_some());
    assert!(rt.find("queue-approval:email-jordan").is_some());
    assert!(rt.find("approval-email-jordan").is_some());
    rt.update(|s, _| {
        s.snapshot
            .pending_approvals
            .push(json!({"approval_id":"other","tool":"enable_browser","args":{}}));
    });
    rt.frame(0.0);
    assert!(rt.find("queue-approval:other").is_some());
    assert!(rt.find("approval-other").is_none());
}

#[test]
fn delayed_home_and_routines_load_failures_stay_on_their_own_pages() {
    use std::io::{BufRead, BufReader, Write};
    use std::time::{Duration, Instant};
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let _guard = tokio.enter();
    let app = crate::app();
    let handle = app.handle();
    let api = crate::api::Api::approval_fixture(listener.local_addr().unwrap());
    let mut rt = app
        .init(move || {
            let mut s = State::with_handle(handle);
            crate::routines::preview(&mut s);
            s.page = Page::Home;
            s.api = Some(api);
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.frame(0.0);
    rt.state.load("home");
    rt.state.load("routines");
    rt.click("Chat");
    let deadline = Instant::now() + Duration::from_secs(3);
    for _ in 0..2 {
        let mut connection = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("no refresh GET: {e}"),
            }
        };
        connection
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::new(&connection);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(
            line.starts_with("GET /home ") || line.starts_with("GET /routines "),
            "unexpected request: {line}"
        );
        while line != "\r\n" {
            line.clear();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        }
        connection.write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
    }
    while !rt.state.settings_errors.contains_key("home")
        || !rt.state.settings_errors.contains_key("routines")
    {
        assert!(Instant::now() < deadline, "refresh failure did not arrive");
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(rt.state.page == Page::Chat);
    assert!(rt.state.error.is_none());
    assert!(rt.find("home-refresh-retry").is_none());
    rt.update(|s, _| {
        s.api = None;
        s.page = Page::Home;
    });
    rt.frame(0.0);
    assert!(rt.find("home-refresh-retry").is_some());
    assert!(!rt.state.doc("home").is_null());
    rt.update(|s, _| s.page = Page::Routines);
    rt.frame(0.0);
    assert!(rt.find("routines-refresh-retry").is_some());
    assert!(!rt.state.doc("routines").is_null());
    rt.update(|s, _| {
        s.docs.remove("routines");
    });
    rt.frame(0.0);
    assert!(rt.find("Retry").is_some());
}

#[test]
fn malformed_queue_items_never_offer_unaddressable_or_duplicate_review_controls() {
    let mut state = State::default();
    state.snapshot.pending_setup = vec![
        json!({"capability": ""}),
        json!({"capability":"mail", "label":"Connect mail"}),
        json!({"capability":"mail", "label":"Connect mail"}),
    ];
    state.snapshot.pending_approvals = vec![
        json!({"approval_id":"  "}),
        json!({"approval_id":"file", "tool":"workspace_create"}),
        json!({"approval_id":"file", "tool":"workspace_create"}),
    ];
    let home = json!({"needs_you":[{"id":"routine:", "title":"Unknown"},{"id":"routine:  ", "title":"Unknown"},{"id":"routine:actual", "title":"Review routine"}]});
    let queue = collect_queue(&state, &home);
    assert_eq!(
        queue.iter().map(|q| q.id.as_str()).collect::<Vec<_>>(),
        vec!["approval:file", "setup:mail", "routine:actual"]
    );
}

#[test]
fn home_uses_the_full_name_the_owner_chose() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            preview(&mut s);
            s.docs.get_mut("settings").unwrap()["owner_name"] = json!("  Guy Robert  ");
            s.docs.insert("home", json!({}));
            s
        })
        .headless_runtime((720.0, 510.0), rune::Env::default());
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|el| {
        el.text
            .as_deref()
            .is_some_and(|text| text.ends_with(", Guy Robert"))
    }));
}
