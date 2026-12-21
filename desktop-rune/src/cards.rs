use std::hash::{DefaultHasher, Hash, Hasher};

use rune::{
    El, TextEdit, Tx, auto_grow, col, row, text_input,
    tok::{TextStyle, motion},
};
use serde_json::Value;

use crate::{
    actions::{ComponentAction, dispatch},
    questions,
    state::{Activity, Page, State, items, string},
    theme::{
        CARD_HEAD, CHEVRON, EMAIL_BODY, ICON_CHECK_CIRCLE, ICON_CLOCK, ICON_CLOSE, ICON_COMMENT,
        ICON_MAIL, LABEL, META, ROW_TITLE, Theme, action, button, card, ghost_icon, hairline, icon,
        input, label, paragraph, space, toggle,
    },
};

pub(crate) fn clean_tool_title(tool: &str) -> String {
    match tool {
        "GMAIL_SEND_EMAIL" | "gmail_send_email" | "send_email" => "Send email".into(),
        "GMAIL_REPLY_TO_THREAD" => "Reply".into(),
        "GMAIL_CREATE_EMAIL_DRAFT" | "draft_reply" => "Save email draft".into(),
        "workspace_create" => "Create workspace file".into(),
        "workspace_update" => "Replace workspace file".into(),
        "SLACK_SEND_MESSAGE" => "Send Slack message".into(),
        _ => {
            let clean = tool.replace('_', " ").to_lowercase();
            let mut chars = clean.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => "Action".into(),
            }
        }
    }
}

pub(crate) fn source_name(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()
        && value.len() <= 180
        && !value.chars().any(char::is_control)
        && !value.contains(['{', '}', '`', '|', ';', '$', '\\'])
        && !value.starts_with(['[', '>', '#'])
        && !matches!(
            value.split_whitespace().next(),
            Some("sh" | "bash" | "zsh" | "sudo" | "curl" | "python" | "python3")
        ))
    .then_some(value)
}

struct Evidence {
    kind: &'static str,
    title: String,
    excerpt: Option<String>,
    path: Option<String>,
    url: Option<String>,
}

fn evidence_excerpt(text: &str) -> Option<String> {
    let mut text = text
        .split_whitespace()
        .take(26)
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = text.chars();
    let short: String = chars.by_ref().take(140).collect();
    if chars.next().is_some() {
        text = format!("{short}…");
    }
    source_name(&text).map(str::to_owned)
}

fn activity_source(call: &Activity) -> Option<Evidence> {
    let (outcome, result) = call.result.as_ref()?;
    if !matches!(outcome.as_str(), "success" | "ok") {
        return None;
    }
    let data: Value = serde_json::from_str(result).unwrap_or_default();
    if data["ok"] == false || data["successful"] == false || !data["error"].is_null() {
        return None;
    }
    match call.title.as_str() {
        "read_file" | "read_document" => {
            let path = call.args["path"].as_str()?;
            let name = source_name(path.rsplit('/').next()?)?;
            Some(Evidence {
                kind: "file",
                title: name.to_owned(),
                excerpt: data["excerpt"]
                    .as_str()
                    .or_else(|| {
                        data["markdown"].as_str().and_then(|text| {
                            text.lines()
                                .find(|line| line.len() >= 24 && source_name(line).is_some())
                        })
                    })
                    .and_then(evidence_excerpt),
                path: crate::schema::safe_rel_path(path).then(|| path.to_owned()),
                url: None,
            })
        }
        "read_thread" | "GMAIL_FETCH_MESSAGE_BY_THREAD_ID" | "GMAIL_FETCH_MESSAGE_BY_ID" => {
            let result = data;
            let title = call.args["subject"]
                .as_str()
                .or_else(|| result["subject"].as_str())
                .and_then(source_name)
                .unwrap_or("Email thread");
            let url = result["web_url"]
                .as_str()
                .or_else(|| result["url"].as_str())
                .filter(|url| {
                    reqwest::Url::parse(url).is_ok_and(|parsed| {
                        parsed.scheme() == "https"
                            && parsed.host_str() == Some("mail.google.com")
                            && parsed.username().is_empty()
                            && parsed.password().is_none()
                    })
                })
                .map(str::to_owned);
            let excerpt = result["snippet"]
                .as_str()
                .or_else(|| result["excerpt"].as_str())
                .and_then(evidence_excerpt);
            Some(Evidence {
                kind: "email",
                title: title.to_owned(),
                excerpt,
                path: None,
                url,
            })
        }
        "list_events" | "GOOGLECALENDAR_EVENTS_LIST" => {
            let instant = |keys: [&str; 2]| {
                keys.iter().find_map(|key| {
                    chrono::DateTime::parse_from_rfc3339(call.args[*key].as_str()?).ok()
                })
            };
            let excerpt = instant(["start", "time_min"])
                .zip(instant(["end", "time_max"]))
                .map(|(start, end)| {
                    format!(
                        "Checked events from {} to {}.",
                        start.format("%b %-d, %-I:%M %p"),
                        end.format("%b %-d, %-I:%M %p %:z")
                    )
                });
            Some(Evidence {
                kind: "calendar",
                title: "Calendar".to_owned(),
                excerpt,
                path: None,
                url: None,
            })
        }
        _ => None,
    }
}

fn file_search_summary(call: &Activity) -> Option<String> {
    if !matches!(
        call.title.as_str(),
        "search_files" | "find_files" | "list_directory"
    ) {
        return None;
    }
    let (outcome, result) = call.result.as_ref()?;
    if !matches!(outcome.as_str(), "success" | "ok") {
        return None;
    }
    let scope = ["path", "directory"]
        .into_iter()
        .find_map(|key| call.args[key].as_str().and_then(source_name));
    let mut title = scope.map_or_else(
        || "Searched files".to_owned(),
        |scope| format!("Search · {scope}"),
    );
    if let Some(count) = serde_json::from_str::<Value>(result)
        .ok()
        .and_then(|value| value["count"].as_u64())
    {
        title.push_str(&format!(" · {count} found"));
    }
    Some(title)
}

fn source_title(sources: &[Evidence]) -> String {
    let files = sources
        .iter()
        .filter(|source| source.kind == "file")
        .count();
    let emails = sources
        .iter()
        .filter(|source| source.kind == "email")
        .count();
    let calendar = sources.iter().any(|source| source.kind == "calendar");
    let mut groups = Vec::new();
    if files > 0 {
        groups.push(format!(
            "Checked {files} file{}",
            if files == 1 { "" } else { "s" }
        ));
    }
    if emails > 0 {
        groups.push(format!(
            "Read {emails} email{}",
            if emails == 1 { "" } else { "s" }
        ));
    }
    if calendar {
        groups.push("Checked Calendar".into());
    }
    groups.join(" · ")
}

pub fn active_step(tool: &str) -> &'static str {
    match tool {
        "read_file" | "read_document" => "Reading a file…",
        "search_files" | "find_files" | "list_directory" => "Looking through files…",
        "read_thread" | "GMAIL_FETCH_MESSAGE_BY_THREAD_ID" | "GMAIL_FETCH_MESSAGE_BY_ID" => {
            "Reading email…"
        }
        "list_events" | "GOOGLECALENDAR_EVENTS_LIST" => "Checking availability…",
        "workspace_create" | "workspace_update" => "Updating a workspace file…",
        _ => "Working…",
    }
}

pub fn activity(s: &State, calls: &[Activity], t: Theme) -> Option<El> {
    let seq = calls.first()?.seq;
    let sources = calls.iter().filter_map(activity_source).collect::<Vec<_>>();
    let search = calls.iter().rev().find_map(file_search_summary);
    if sources.is_empty() && search.is_none() {
        return None;
    }
    let title = search.unwrap_or_else(|| source_title(&sources));
    if sources.is_empty() {
        return Some(label(title, META, t.secondary).key(format!("activity-{seq}")));
    }
    let open = s.disclosed.contains(&seq);
    let heading = action(&title, t)
        .key("activity-trigger")
        .h(28.0)
        .px(4.0)
        .gap(6.0)
        .expanded(open)
        .child(icon(ICON_CHECK_CIRCLE, t.good).size(t.icon.sm, t.icon.sm))
        .child(label(title, META, t.secondary).min_w(0.0).truncate_fade())
        .child(
            icon(CHEVRON, t.secondary)
                .size(11.0, 11.0)
                .rotate(if open { std::f32::consts::PI } else { 0.0 })
                .rotate_motion(motion::SNAPPY),
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            dispatch(s, tx, ComponentAction::ToggleActivity { seq })
        });
    let mut out = col()
        .key(format!("activity-{seq}"))
        .w_full()
        .items_start()
        .gap(4.0)
        .child(heading);
    if open {
        out = out.child(crate::review_motion::reveal(
            col()
                .key("activity-details")
                .role("list")
                .label("Sources")
                .w_full()
                .items_start()
                .gap(2.0)
                .children(
                    sources
                        .into_iter()
                        .enumerate()
                        .map(|(i, source)| evidence_row(s, t, seq, i, source)),
                ),
            t,
        ));
    }
    Some(out)
}

fn evidence_row(s: &State, t: Theme, seq: u64, i: usize, source: Evidence) -> El {
    let Evidence {
        kind,
        title,
        excerpt,
        path,
        url,
    } = source;
    let row_id = format!("activity-source-{seq}-{i}");
    let flag = format!("source-details-{}-{seq}-{i}", s.session);
    let open = s.flags.contains(&flag);
    let has_details = excerpt.is_some() || path.is_some() || url.is_some();
    let (glyph, tone) = match kind {
        "email" => (ICON_MAIL, t.rose),
        "calendar" => (crate::theme::ICON_CALENDAR, t.good),
        _ => (crate::theme::ICON_FILE, t.warn),
    };
    let line = || {
        row()
            .items_center()
            .gap(5.0)
            .min_w(0.0)
            .child(icon(glyph, tone).size(14.0, 14.0))
            .child(
                label(&title, META, t.ink)
                    .min_w(0.0)
                    .wrap_anywhere()
                    .selectable(!has_details),
            )
    };
    let chip = if has_details {
        action(&title, t)
            .key(format!("evidence-chip-{seq}-{i}"))
            .expanded(open)
            .px(7.0)
            .min_h(26.0)
            .gap(4.0)
            .fill(t.well)
            .child(line())
            .child(icon(CHEVRON, t.secondary).size(10.0, 10.0))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                dispatch(s, tx, ComponentAction::ToggleFlag { key: flag.clone() })
            })
    } else {
        line().min_h(26.0).px(4.0)
    };
    let mut block = col()
        .key(row_id)
        .role("listitem")
        .label(title)
        .min_w(0.0)
        .items_start()
        .gap(4.0)
        .child(chip);
    if open {
        let mut popover = card(t)
            .key(format!("evidence-popover-{seq}-{i}"))
            .max_w(338.0)
            .padding(8.0)
            .gap(4.0)
            .role("group")
            .label("Source details");
        if let Some(excerpt) = excerpt {
            popover = popover.child(
                label(excerpt, META, t.secondary)
                    .wrap_anywhere()
                    .selectable(true),
            );
        }
        if let Some(path) = path {
            popover = popover.child(
                crate::theme::inline("Open original", t)
                    .key(format!("open-source-{seq}-{i}"))
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        dispatch(
                            s,
                            tx,
                            ComponentAction::OpenWorkspaceFile { path: path.clone() },
                        )
                    }),
            );
        }
        if let Some(url) = url {
            popover = popover.child(
                crate::theme::inline("Open original", t)
                    .key(format!("open-source-{seq}-{i}"))
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        if tx.open_url_redacted(&url).is_err() {
                            s.error = Some("Couldn’t open the original message.".into());
                        }
                    }),
            );
        }
        block = block.child(crate::review_motion::reveal(popover, t));
    }
    block
}

pub fn approval(s: &State, item: &Value, t: Theme) -> El {
    if !s.snapshot.pending_approvals.contains(item) {
        return label("This decision is no longer pending.", META, t.secondary);
    }
    let tool = string(item, "tool");
    if is_mail(tool) {
        return email_draft(s, item, t);
    }
    if !full_preview(item)
        && !heightened_confirmation(item)
        && let Some(view) = crate::decisions::approval(s, item, t)
    {
        return view;
    }
    if !heightened_confirmation(item)
        && let Some(view) = crate::computer_flow::mac_access(s, item, t)
    {
        return view;
    }
    if tool == "ask_user" {
        let view = questions::view(s, item, t);
        return if full_preview(item) {
            review_details(col().w_full().gap(8.0), item, t).child(view)
        } else {
            view
        };
    }
    generic_approval(s, item, t)
}

fn pending_review_context(item: &Value) -> Option<String> {
    if !reviewable(item) {
        return None;
    }
    let args = &item["args"];
    let tool = string(item, "tool");
    if is_mail(tool) {
        return [
            "to",
            "recipient",
            "recipient_email",
            "recipient_email_address",
        ]
        .into_iter()
        .map(|key| addresses(&args[key]))
        .find_map(|recipient| source_name(&recipient).map(str::to_owned));
    }
    let (start, end) = match tool {
        "create_event" | "move_event" => ("start", "end"),
        "GOOGLECALENDAR_CREATE_EVENT" => ("start_datetime", "end_datetime"),
        _ => return None,
    };
    let start = chrono::DateTime::parse_from_rfc3339(string(args, start)).ok()?;
    let end = chrono::DateTime::parse_from_rfc3339(string(args, end)).ok()?;
    if start >= end {
        return None;
    }
    if start.date_naive() == end.date_naive() && start.offset() == end.offset() {
        Some(format!(
            "{}–{}",
            start.format("%a, %b %-d · %-I:%M %p"),
            end.format("%-I:%M %p")
        ))
    } else {
        Some(format!(
            "{}–{}",
            start.format("%b %-d, %-I:%M %p %:z"),
            end.format("%b %-d, %-I:%M %p %:z")
        ))
    }
}

/// A single visual shell, never a single permission: each row still reviews its own request.
pub fn review_queue(s: &State, approvals: &[&Value], t: Theme) -> El {
    let mut queue = card(t)
        .key("approval-queue")
        .w_full()
        .max_w(400.0)
        .padding(8.0)
        .gap(4.0)
        .child(label("Review actions", CARD_HEAD, t.ink).w_full());
    for (index, item) in approvals.iter().enumerate() {
        let id = string(item, "approval_id");
        let tool = string(item, "tool");
        let title = item["title"]
            .as_str()
            .and_then(source_name)
            .filter(|_| reviewable(item))
            .map_or_else(
                || {
                    if reviewable(item) {
                        clean_tool_title(tool)
                    } else {
                        "Review request".into()
                    }
                },
                str::to_owned,
            );
        let flag = format!("review-row:{}:{id}", s.session);
        let revising = s.flags.contains(&format!("revise-open-{id}"));
        let open = revising || ((index == 0) ^ s.flags.contains(&flag));
        let context = if open {
            None
        } else {
            pending_review_context(item)
        };
        let accessible = context
            .as_ref()
            .map_or_else(|| title.clone(), |context| format!("{title} · {context}"));
        let toggle = action(&accessible, t)
            .key(format!("review-row-{id}"))
            .disabled(revising)
            .w_full()
            .min_h(28.0)
            .px(4.0)
            .gap(6.0)
            .items_center()
            .expanded(open)
            .child(
                icon(
                    match tool {
                        mail if is_mail(mail) => ICON_MAIL,
                        "create_event"
                        | "move_event"
                        | "delete_event"
                        | "GOOGLECALENDAR_CREATE_EVENT" => crate::theme::ICON_CALENDAR,
                        "workspace_create" | "workspace_update" => crate::theme::ICON_FILE,
                        _ => ICON_CLOCK,
                    },
                    t.secondary,
                )
                .size(14.0, 14.0),
            )
            .child(
                label(title, LABEL, t.ink)
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap_anywhere(),
            )
            .child(if let Some(context) = context {
                label(context, META, t.secondary)
                    .min_w(0.0)
                    .max_w(185.0)
                    .truncate_fade()
            } else {
                rune::el()
            })
            .child(icon(CHEVRON, t.secondary).size(11.0, 11.0))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                dispatch(s, tx, ComponentAction::ToggleFlag { key: flag.clone() })
            });
        queue = queue.child(toggle);
        if open {
            let details = if is_mail(tool) && s.snapshot.pending_approvals.contains(item) {
                email_draft_inner(s, item, t, true)
            } else {
                approval(s, item, t)
            };
            queue = queue.child(crate::review_motion::reveal_without_exit(
                col().key(format!("review-disclosure-{id}")).w_full().child(
                    details
                        .key(format!("review-{id}"))
                        .border(0.0, t.rule)
                        .radius(0.0)
                        .fill(t.card),
                ),
                t,
            ));
        }
    }
    queue
}

pub fn is_mail(tool: &str) -> bool {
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

fn heightened_confirmation(item: &Value) -> bool {
    let review = &item["review"];
    matches!(review["risk"].as_str(), Some("high" | "critical"))
        || matches!(
            review["concern"].as_str(),
            Some(
                "unrequested"
                    | "wrong_target"
                    | "destructive"
                    | "exfiltration"
                    | "injected"
                    | "standing_change"
            )
        )
        || matches!(
            review["sensitive"].as_str(),
            Some("payment" | "deletes" | "credentials" | "opaque")
        )
        || review["error"].is_string()
        || item["tool"] == "delete_event"
}

fn full_preview(item: &Value) -> bool {
    item["require_full_preview"] == true || item["review"]["require_full_preview"] == true
}

fn outgoing_body(args: &Value) -> Option<&str> {
    ["body", "content", "reply"]
        .iter()
        .find_map(|key| args[*key].as_str())
}

type ReviewField = (&'static str, String);

fn exact_fields(item: &Value) -> Option<Vec<ReviewField>> {
    let tool = string(item, "tool");
    let args = item["args"].as_object()?;
    let (required, optional): (&[&str], &[&str]) = match tool {
        "workspace_create" => (&["path", "content"], &[]),
        "workspace_update" => (&["path", "content", "expected_revision"], &[]),
        "send_email" | "gmail_send_email" => (&["body"], &["to", "subject", "cc", "bcc"]),
        "GMAIL_SEND_EMAIL" | "GMAIL_CREATE_EMAIL_DRAFT" => (
            &["body"],
            &[
                "to",
                "recipient",
                "recipient_email",
                "recipient_email_address",
                "subject",
                "cc",
                "bcc",
                "is_html",
                "user_id",
            ],
        ),
        "draft_reply" | "GMAIL_REPLY_TO_THREAD" => (
            &["thread_id"],
            &[
                "to",
                "recipient",
                "recipient_email",
                "recipient_email_address",
                "subject",
                "body",
                "content",
                "reply",
                "cc",
                "bcc",
                "is_html",
                "user_id",
            ],
        ),
        "SLACK_SEND_MESSAGE" => (&["channel", "text"], &["thread_ts"]),
        "open_app" => (&["app"], &["mac"]),
        "enable_browser" => (&[], &[]),
        "create_event" => (&["title", "start", "end", "attendees"], &["timezone"]),
        "list_events" => (&["start", "end"], &["timezone"]),
        "move_event" => (&["event_id", "start", "end"], &["timezone"]),
        "delete_event" => (&["event_id"], &[]),
        "GOOGLECALENDAR_CREATE_EVENT" => (
            &[
                "summary",
                "start_datetime",
                "end_datetime",
                "calendar_id",
                "timezone",
                "attendees",
                "send_updates",
                "create_meeting_room",
                "exclude_organizer",
            ],
            &["location", "description"],
        ),
        "GOOGLECALENDAR_EVENTS_LIST" => (
            &["calendar_id"],
            &[
                "time_min",
                "time_max",
                "max_results",
                "single_events",
                "timezone",
            ],
        ),
        _ => return None,
    };
    if required.iter().any(|key| !args.contains_key(*key))
        || args
            .keys()
            .any(|key| !required.contains(&key.as_str()) && !optional.contains(&key.as_str()))
    {
        return None;
    }
    if tool.starts_with("workspace_")
        && !args["path"]
            .as_str()
            .is_some_and(crate::schema::safe_rel_path)
    {
        return None;
    }
    if is_mail(tool) {
        let actual_body = ["body", "content", "reply"]
            .iter()
            .filter(|key| args.contains_key(**key))
            .count();
        let destinations = [
            "to",
            "recipient",
            "recipient_email",
            "recipient_email_address",
        ]
        .iter()
        .filter(|key| args.contains_key(**key))
        .count();
        if actual_body != 1
            || destinations > 1
            || (destinations == 0 && !args.contains_key("thread_id"))
        {
            return None;
        }
    }
    args.iter()
        .map(|(key, value)| {
            let label = match key.as_str() {
                "path" => "Workspace file",
                "content" if !is_mail(tool) => "Exact file content",
                "expected_revision" => "Required file revision",
                "body" | "content" | "reply" | "text" => "Exact message",
                "to" | "recipient" | "recipient_email" | "recipient_email_address" => "To",
                "cc" => "Cc",
                "bcc" => "Bcc",
                "subject" => "Subject",
                "is_html" => "HTML formatting",
                "user_id" => "Account",
                "channel" => "Channel",
                "thread_id" | "thread_ts" => "Thread",
                "app" => "App",
                "mac" => "Mac",
                "title" | "summary" => "Event",
                "start" | "start_datetime" | "time_min" => "From",
                "end" | "end_datetime" | "time_max" => "Until",
                "timezone" => "Time zone",
                "event_id" => "Event ID",
                "calendar_id" => "Calendar",
                "attendees" => "Guests",
                "send_updates" => "Notify guests",
                "create_meeting_room" => "Create meeting room",
                "exclude_organizer" => "Exclude organizer",
                "location" => "Location",
                "description" => "Description",
                "max_results" => "Maximum results",
                "single_events" => "Show individual events",
                _ => return None,
            };
            let text = match (key.as_str(), value) {
                (
                    "is_html" | "create_meeting_room" | "exclude_organizer" | "single_events",
                    Value::Bool(value),
                ) => if *value { "Yes" } else { "No" }.to_owned(),
                ("max_results", Value::Number(value)) if value.as_u64().is_some() => {
                    value.to_string()
                }
                ("to" | "cc" | "bcc" | "attendees", Value::Array(values)) => {
                    let people = values
                        .iter()
                        .map(Value::as_str)
                        .collect::<Option<Vec<_>>>()?;
                    if people.iter().any(|value| source_name(value).is_none())
                        || (key == "to" && people.is_empty())
                    {
                        return None;
                    }
                    if people.is_empty() {
                        "None".to_owned()
                    } else {
                        people.join(", ")
                    }
                }
                (
                    "body" | "content" | "reply" | "text" | "description" | "subject" | "title"
                    | "summary",
                    Value::String(value),
                ) => value.clone(),
                (
                    "start" | "end" | "start_datetime" | "end_datetime" | "time_min" | "time_max",
                    Value::String(value),
                ) => chrono::DateTime::parse_from_rfc3339(value)
                    .ok()?
                    .format("%a, %b %-d, %Y · %-I:%M:%S%.f %p %:z")
                    .to_string(),
                (key, Value::String(value))
                    if !matches!(
                        key,
                        "is_html"
                            | "create_meeting_room"
                            | "exclude_organizer"
                            | "single_events"
                            | "max_results"
                            | "attendees"
                    ) =>
                {
                    source_name(value)?.to_owned()
                }
                _ => return None,
            };
            Some((label, text))
        })
        .collect()
}

pub(crate) fn reviewable(item: &Value) -> bool {
    exact_fields(item).is_some()
}

pub(crate) fn review_details(mut body: El, item: &Value, t: Theme) -> El {
    let id = string(item, "approval_id");
    if let Some(fields) = exact_fields(item) {
        for key in ["reason", "details"] {
            if let Some(text) = item["review"][key].as_str().and_then(source_name) {
                body = body.child(
                    label(text, META, t.secondary)
                        .key(format!("review-{key}-{id}"))
                        .w_full()
                        .wrap_anywhere()
                        .selectable(true),
                );
            }
        }
        if full_preview(item) {
            body = body.child(exact_review(id, fields, t));
        } else if is_mail(string(item, "tool")) {
            body = body.children(
                fields
                    .into_iter()
                    .filter(|(name, _)| matches!(*name, "Account" | "Thread" | "HTML formatting"))
                    .map(|(name, value)| {
                        paragraph(format!("{name}: {value}"), t.secondary).selectable(true)
                    }),
            );
        }
    } else if item["tool"] != "ask_user" {
        body = body.child(
            label("Bud can’t show the exact details of this request. Ask Bud to revise it before approving.", META, t.warn)
                .key(format!("review-missing-{id}"))
                .w_full()
                .wrap_anywhere(),
        );
    }
    body
}

fn exact_review(id: &str, fields: Vec<ReviewField>, t: Theme) -> El {
    col()
        .key(format!("full-preview-{id}"))
        .w_full()
        .gap(8.0)
        .children(fields.into_iter().map(|(name, value)| {
            col()
                .w_full()
                .gap(2.0)
                .child(label(name, META, t.secondary))
                .child(paragraph(value, t.prose).wrap_anywhere().selectable(true))
        }))
}

pub(crate) fn can_approve(s: &State, item: &Value) -> bool {
    let id = string(item, "approval_id");
    if s.busy
        || s.approval_in_flight.is_some()
        || !s.snapshot.pending_approvals.contains(item)
        || !reviewable(item)
        || !s.field(&format!("revise-{id}")).is_empty()
    {
        return false;
    }
    if is_mail(string(item, "tool")) {
        let (to, subject, body, _, _) = email_origin(item);
        for (field, original) in [("to", to), ("subject", subject), ("body", body)] {
            if s.fields
                .get(&format!("draft-{id}-{field}"))
                .is_some_and(|v| v.text != original)
            {
                return false;
            }
        }
    }
    true
}

pub(crate) fn approve_reviewed(
    s: &mut State,
    tx: &mut Tx,
    session: &str,
    item: &Value,
    remember: bool,
) {
    // A queued press may outlive the rendered snapshot or a local edit.
    if s.session != session || !can_approve(s, item) {
        return;
    }
    let id = string(item, "approval_id");
    if remember && (item["grantable"] != true || !s.flags.contains(&format!("remember-{id}"))) {
        return;
    }
    dispatch(
        s,
        tx,
        ComponentAction::ApproveAction {
            session: session.to_owned(),
            approval_id: id.to_owned(),
            remember,
        },
    );
}

fn addresses(value: &Value) -> String {
    value.as_str().map_or_else(
        || {
            items(value)
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        },
        str::to_owned,
    )
}

pub(crate) fn email_origin(item: &Value) -> (String, String, String, String, Option<String>) {
    let preview = &item["preview"];
    let args = &item["args"];
    let to = [
        "to",
        "recipient",
        "recipient_email",
        "recipient_email_address",
    ]
    .into_iter()
    .map(|k| addresses(&args[k]))
    .find(|v| !v.is_empty())
    .unwrap_or_else(|| {
        if matches!(
            string(item, "tool"),
            "draft_reply" | "GMAIL_REPLY_TO_THREAD"
        ) {
            items(&preview["messages"])
                .last()
                .map_or("", |m| string(m, "sender"))
                .to_owned()
        } else {
            String::new()
        }
    });
    let subject = args["subject"]
        .as_str()
        .or_else(|| preview["subject"].as_str())
        .unwrap_or("")
        .to_owned();
    let body = outgoing_body(args)
        .or_else(|| preview["proposed_body_text"].as_str())
        .unwrap_or("")
        .to_owned();
    let header_label = if let Some(lbl) = preview["header_label"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lbl.to_owned()
    } else if let Some(sender) = preview["sender_name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        format!("Mail · {sender}")
    } else {
        match preview["source"].as_str() {
            Some("simulation") => "Mail · Simulated".to_owned(),
            _ => "Mail".to_owned(),
        }
    };
    let copies = ["cc", "bcc"]
        .iter()
        .map(|key| addresses(&args[*key]))
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>();
    let cc_label = (!copies.is_empty()).then(|| {
        format!(
            "Cc, Bcc ({})",
            copies.iter().map(|v| v.split(',').count()).sum::<usize>()
        )
    });
    (to, subject, body, header_label, cc_label)
}

fn is_positive_status(val: &str) -> bool {
    let lower = val.trim().to_ascii_lowercase();
    lower.contains("ready")
        || lower.contains("approved")
        || lower.contains("done")
        || lower.contains("complete")
        || lower.contains("in progress")
}

fn inline_draft_field(
    s: &State,
    key: String,
    fallback: &str,
    hint: &str,
    style: TextStyle,
    t: Theme,
    single_line: bool,
) -> El {
    let default_edit = TextEdit::new(fallback);
    let edit_ref = s.fields.get(&key).unwrap_or(&default_edit);
    let seed = fallback.to_owned();
    let mut field = text_input(edit_ref, style)
        .key(key.clone())
        .disabled(s.busy)
        .label(hint.to_owned())
        .placeholder(hint, t.muted)
        .color(t.ink)
        .caret(t.ink, t.accent.alpha(0.24))
        .focus_ring(1.0, 0.0, t.accent)
        .on_edit(move |st: &mut State| {
            st.fields
                .entry(key.clone())
                .or_insert_with(|| TextEdit::new(&seed))
        });
    if single_line {
        field = field.single_line().min_h(22.0).min_w(110.0);
        return field;
    }
    auto_grow(field.w_full(), 2, 12).min_w(0.0)
}

pub fn previous_draft(s: &State, item: &Value, t: Theme) -> El {
    let (to, subject, body, _, _) = email_origin(item);
    let key = format!("previous-mail-{}", string(item, "approval_id"));
    let open = s.flags.contains(&key);
    let mut panel = col().w_full().max_w(512.0).items_start().gap(8.0).child(
        action("Earlier draft", t)
            .key(key.clone())
            .min_h(34.0)
            .px(12.0)
            .gap(8.0)
            .radius(10.0)
            .expanded(open)
            .fill(t.fill.alpha(0.85))
            .hover_fill(t.fill)
            .child(icon(ICON_MAIL, t.rose))
            .child(label("Earlier draft", LABEL, t.ink))
            .child(label("·", META, t.secondary))
            .child(label(subject, META, t.secondary).min_w(0.0).truncate_fade())
            .child(icon(CHEVRON, t.secondary).rotate(if open {
                0.0
            } else {
                -std::f32::consts::FRAC_PI_2
            }))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                dispatch(s, tx, ComponentAction::ToggleFlag { key: key.clone() })
            }),
    );
    if open {
        panel = panel.child(
            card(t)
                .padding(16.0)
                .gap(10.0)
                .key("previous-mail-content")
                .child(paragraph(to, t.secondary).wrap_anywhere().selectable(true))
                .child(paragraph(body, t.prose).wrap_anywhere().selectable(true)),
        );
    }
    panel
}
fn toggle_note(s: &mut State, tx: &mut Tx, flag: &str, input: &str) {
    if s.page == Page::Home {
        s.navigate(Page::Chat);
        s.flags.insert(flag.to_owned());
    } else if !s.flags.remove(flag) {
        s.flags.insert(flag.to_owned());
    }
    if s.flags.contains(flag) {
        tx.focus(input.to_owned(), false);
        tx.scroll_into_view(input.to_owned());
    }
}

fn directly_approve(
    s: &State,
    item: &Value,
    key: String,
    title: &str,
    send_icon: bool,
    remember: bool,
    t: Theme,
) -> El {
    let session = s.session.clone();
    let item = item.clone();
    let enabled = can_approve(s, &item);
    // Rune binds a pointer release to the original element path. A revision must
    // replace that path, not update the old click handler beneath the pointer.
    let mut revision = DefaultHasher::new();
    (&session, item.to_string(), remember).hash(&mut revision);
    let control = if send_icon {
        crate::theme::primary_send(key.clone(), title, t, enabled)
    } else {
        button(title, t, enabled)
            .help(title)
            .key(&key)
            .h(28.0)
            .press_on_return()
            .disabled(!enabled)
    };
    row()
        .key(format!("{key}-revision-{:x}", revision.finish()))
        .child(control.on_press(move |s: &mut State, tx: &mut Tx| {
            if !tx.key_repeat() {
                approve_reviewed(s, tx, &session, &item, remember);
            }
        }))
}

fn confirmed_action(
    s: &State,
    item: &Value,
    key: String,
    title: &str,
    hold_title: &str,
    remember: bool,
    t: Theme,
) -> El {
    let session = s.session.clone();
    let item = item.clone();
    let enabled = can_approve(s, &item);
    let mut revision = DefaultHasher::new();
    item.to_string().hash(&mut revision);
    let flag = format!(
        "confirm:{}:{}:{:x}:{remember}",
        s.session,
        string(&item, "approval_id"),
        revision.finish()
    );
    let cancel_key = format!("{key}-cancel");
    if s.flags.contains(&flag) {
        let cancel = flag.clone();
        let finish = flag.clone();
        let confirm = format!("{key}-confirm");
        return row()
            .items_center()
            .gap(4.0)
            .child(
                button(title, t, true)
                    .h(28.0)
                    .key(confirm)
                    .press_on_return()
                    .disabled(!enabled)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        if !tx.key_repeat() {
                            s.flags.remove(&finish);
                            approve_reviewed(s, tx, &session, &item, remember);
                        }
                    }),
            )
            .child(button("Cancel", t, false).h(28.0).key(cancel_key).on_press(
                move |s: &mut State, tx: &mut Tx| {
                    s.flags.remove(&cancel);
                    tx.focus(&key, true);
                },
            ));
    }
    let arm = flag.clone();
    let arm_with_key = flag.clone();
    let cancel_with_key = cancel_key.clone();
    let guard = crate::motion_hold::Guard::new(s, &key, &flag, &item);
    crate::motion_hold::control(s, t, title, hold_title, &guard)
        .on_long_press(move |s: &mut State, _, tx: &mut Tx| {
            if crate::motion_hold::complete(s, &guard) {
                s.flags.remove(&flag);
                approve_reviewed(s, tx, &session, &item, remember);
            }
        })
        .long_press_delay(crate::motion_hold::DURATION)
        .on_key(move |s: &mut State, key, tx: &mut Tx| {
            if key.key == rune::Key::Enter
                || matches!(&key.key, rune::Key::Text(text) if text == " ")
            {
                if !s.busy && enabled && !tx.key_repeat() {
                    s.approval_hold.clear();
                    tx.cancel_pointer();
                    s.flags.insert(arm_with_key.clone());
                    tx.focus(&cancel_with_key, true);
                }
                true
            } else {
                false
            }
        })
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.approval_hold.clear();
            s.flags.insert(arm.clone());
            tx.focus(&cancel_key, true);
        })
}

pub fn email_draft(s: &State, item: &Value, t: Theme) -> El {
    email_draft_inner(s, item, t, false)
}

fn email_draft_inner(s: &State, item: &Value, t: Theme, embedded: bool) -> El {
    let home = s.page == Page::Home;
    let id = string(item, "approval_id");
    let (orig_to, orig_subject, orig_body, header_label, cc_label) = email_origin(item);
    let (k_to, k_sub, k_body) = (
        format!("draft-{id}-to"),
        format!("draft-{id}-subject"),
        format!("draft-{id}-body"),
    );
    let rev_open_key = format!("revise-open-{id}");
    let rev_input_key = format!("revise-{id}");
    let rev_open = s.flags.contains(&rev_open_key);
    let cur_to = s
        .fields
        .get(&k_to)
        .map_or(orig_to.as_str(), |e| e.text.as_str());
    let cur_sub = s
        .fields
        .get(&k_sub)
        .map_or(orig_subject.as_str(), |e| e.text.as_str());
    let cur_body = s
        .fields
        .get(&k_body)
        .map_or(orig_body.as_str(), |e| e.text.as_str());
    let edited = cur_to != orig_to || cur_sub != orig_subject || cur_body != orig_body;

    let mut to_line = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(label("To", META, t.secondary).w(48.0).shrink_by(0.0))
        .child(
            row()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .items_center()
                .px(9.0)
                .py(2.0)
                .radius(t.radius.pill)
                .fill(t.well)
                .clip_x()
                .child(
                    inline_draft_field(
                        s,
                        k_to.clone(),
                        &orig_to,
                        "recipient@example.com",
                        META,
                        t,
                        true,
                    )
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .label("To")
                    .help(cur_to.to_owned()),
                ),
        );
    let copy_key = format!("copies-{id}");
    // Long addresses in single-line editors can hide the destination domain.
    // Show the full, wrapping address in the same disclosure as Cc and Bcc.
    let long_to = cur_to.chars().count() > 36;
    let show_copies = full_preview(item) || s.flags.contains(&copy_key);
    let disclosure = if long_to {
        Some("Recipients")
    } else {
        cc_label.as_deref()
    };
    if !full_preview(item)
        && let Some(title) = disclosure
    {
        to_line = to_line.child(
            crate::theme::inline(title, t)
                .shrink_by(0.0)
                .expanded(show_copies)
                .press_on_return()
                .on_press(move |st: &mut State, tx: &mut Tx| {
                    dispatch(
                        st,
                        tx,
                        ComponentAction::ToggleFlag {
                            key: copy_key.clone(),
                        },
                    )
                }),
        );
    }

    let mut recipients = col().w_full().gap(6.0).child(to_line);
    if show_copies {
        if long_to {
            recipients = recipients.child(
                row()
                    .key(format!("envelope-to-full-{id}"))
                    .w_full()
                    .gap(8.0)
                    .child(label("To", META, t.secondary).w(48.0).shrink_by(0.0))
                    .child(
                        label(cur_to, META, t.ink)
                            .grow(1.0)
                            .min_w(0.0)
                            .wrap_anywhere()
                            .selectable(true),
                    ),
            );
        }
        for (name, key) in [("Cc", "cc"), ("Bcc", "bcc")] {
            let value = addresses(&item["args"][key]);
            if !value.is_empty() {
                recipients = recipients.child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(label(name, META, t.secondary).w(48.0))
                        .child(
                            label(value, META, t.ink)
                                .grow(1.0)
                                .min_w(0.0)
                                .wrap_anywhere(),
                        ),
                );
            }
        }
    }
    let envelope = col()
        .w_full()
        .gap(4.0)
        .pb(if home { 6.0 } else { 8.0 })
        .border_sides([0.0, 0.0, 1.0, 0.0], t.rule)
        .child(recipients)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(label("Subject", META, t.secondary).w(48.0).shrink_by(0.0))
                .child(
                    inline_draft_field(
                        s,
                        k_sub.clone(),
                        &orig_subject,
                        "Subject",
                        ROW_TITLE,
                        t,
                        true,
                    )
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .clip_x()
                    .help(cur_sub.to_owned()),
                ),
        );

    let mut body_col = col()
        .w_full()
        .px(if home { 8.0 } else { 10.0 })
        .py(if home { 6.0 } else { 8.0 })
        .gap(6.0)
        .child(envelope)
        .child(inline_draft_field(
            s,
            k_body.clone(),
            &orig_body,
            "Write your message…",
            if embedded || home {
                TextStyle::new(14.0, 400.0).lh(18.0)
            } else {
                EMAIL_BODY
            },
            t,
            false,
        ));

    if !edited {
        body_col = review_details(body_col, item, t);
    }
    if rev_open {
        let rev_txt = s.field(&rev_input_key).to_owned();
        let (s_rev, id_rev, r_key, r_open) = (
            s.session.clone(),
            id.to_owned(),
            rev_input_key.clone(),
            rev_open_key.clone(),
        );
        body_col = body_col.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    input(s, rev_input_key.clone(), "Comment on this draft…", t)
                        .grow(1.0)
                        .single_line(),
                )
                .child(
                    button("Send note", t, !rev_txt.is_empty())
                        .key(format!("email-note-{id}"))
                        .disabled(edited || s.busy || rev_txt.is_empty())
                        .on_press(move |st: &mut State, tx: &mut Tx| {
                            dispatch(
                                st,
                                tx,
                                ComponentAction::ReviseAction {
                                    session: s_rev.clone(),
                                    approval_id: id_rev.clone(),
                                    text: rev_txt.clone(),
                                    clear_keys: vec![r_key.clone(), r_open.clone()],
                                },
                            );
                        }),
                ),
        );
    }

    let (session_deny, id_deny) = (s.session.clone(), id.to_owned());
    let ro = rev_open_key;

    let footer = if edited {
        let mut revise_text = format!(
            "Revise this email and show it for review. Do not send it.\nTo: {cur_to}\nSubject: {cur_sub}\n\n{cur_body}"
        );
        let note = s.field(&rev_input_key);
        if !note.is_empty() {
            revise_text.push_str(&format!("\n\nNote: {note}"));
        }
        let (session_rev, id_rev) = (s.session.clone(), id.to_owned());
        let (rt, rs, rb) = (k_to, k_sub, k_body);
        row()
            .w_full()
            .pt(2.0)
            .gap(6.0)
            .items_center()
            .child(
                button("Review edits", t, true)
                    .key(format!("email-revise-{id}"))
                    .disabled(s.busy)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::ReviseAction {
                                session: session_rev.clone(),
                                approval_id: id_rev.clone(),
                                text: revise_text.clone(),
                                clear_keys: vec![],
                            },
                        );
                    }),
            )
            .child(
                ghost_icon(
                    format!("email-reset-{id}"),
                    "Reset draft edits",
                    crate::theme::ICON_UNDO,
                    t,
                )
                .press_on_return()
                .disabled(s.busy)
                .on_press(move |st: &mut State, tx: &mut Tx| {
                    dispatch(
                        st,
                        tx,
                        ComponentAction::ResetDraft {
                            keys: vec![rt.clone(), rs.clone(), rb.clone()],
                        },
                    );
                }),
            )
            .child(
                ghost_icon(format!("email-deny-{id}"), "Decline", ICON_CLOSE, t)
                    .disabled(s.busy)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::DeclineAction {
                                session: session_deny.clone(),
                                approval_id: id_deny.clone(),
                            },
                        );
                    }),
            )
    } else {
        let menu_key = format!("email-options-{id}");
        let expanded = s.flags.contains(&menu_key);
        let chat = s.page == Page::Chat;
        let send_key = format!("email-send-{id}");
        let title = if matches!(
            string(item, "tool"),
            "draft_reply" | "GMAIL_CREATE_EMAIL_DRAFT"
        ) {
            "Save draft"
        } else {
            "Send email"
        };
        let send = if heightened_confirmation(item) {
            confirmed_action(
                s,
                item,
                send_key,
                title,
                if title == "Send email" {
                    "Hold to send"
                } else {
                    "Hold to save"
                },
                false,
                t,
            )
        } else {
            directly_approve(s, item, send_key, title, title == "Send email", false, t)
        };
        let defer_id = id.to_owned();
        let mut controls = row().w_full().flex_wrap().pt(2.0).gap(4.0).items_center();
        if chat {
            let key = k_body.clone();
            controls = controls
                .child(
                    ghost_icon(
                        format!("email-edit-{id}"),
                        "Edit draft",
                        crate::theme::ICON_EDIT,
                        t,
                    )
                    .press_on_return()
                    .on_press(move |_: &mut State, tx: &mut Tx| tx.focus(key.clone(), false)),
                )
                .child(
                    ghost_icon(
                        format!("email-more-{id}"),
                        "More actions",
                        crate::theme::ICON_MORE,
                        t,
                    )
                    .expanded(expanded)
                    .press_on_return()
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        dispatch(
                            s,
                            tx,
                            ComponentAction::ToggleFlag {
                                key: menu_key.clone(),
                            },
                        )
                    }),
                );
        }
        if !chat || expanded || rev_open {
            let input_key = rev_input_key.clone();
            let options = row()
                .key(format!("email-secondary-{id}"))
                .gap(4.0)
                .child(
                    ghost_icon(format!("email-comment-{id}"), "Comment", ICON_COMMENT, t).on_press(
                        move |st: &mut State, tx: &mut Tx| {
                            toggle_note(st, tx, &ro, &input_key);
                        },
                    ),
                )
                .child(
                    ghost_icon(format!("email-deny-{id}"), "Decline", ICON_CLOSE, t)
                        .press_on_return()
                        .disabled(s.busy)
                        .on_press(move |st: &mut State, tx: &mut Tx| {
                            dispatch(
                                st,
                                tx,
                                ComponentAction::DeclineAction {
                                    session: session_deny.clone(),
                                    approval_id: id_deny.clone(),
                                },
                            );
                        }),
                );
            controls = controls
                .child(crate::review_motion::reveal_without_exit(options, t).shrink_by(0.0));
        }
        controls
            .child(space())
            .child(
                ghost_icon(format!("email-defer-{id}"), "Move to Later", ICON_CLOCK, t)
                    .press_on_return()
                    .disabled(s.busy)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        dispatch(
                            s,
                            tx,
                            ComponentAction::SnoozeItem {
                                item_id: format!("approval:{defer_id}"),
                            },
                        );
                    }),
            )
            .child(send)
    };
    body_col = body_col.child(footer);

    let original_key = format!("original-{id}");
    let expanded = s.flags.contains(&original_key);
    let mut header = row()
        .w_full()
        .px(10.0)
        .py(if embedded { 2.0 } else { 6.0 })
        .items_center()
        .gap(6.0);
    if embedded {
        header = header.child(space());
    } else {
        header = header
            .fill(t.tint_header)
            .child(icon(ICON_MAIL, t.rose))
            .child(
                label(header_label, LABEL, t.secondary)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate_fade(),
            );
    }
    let messages = items(&item["preview"]["messages"]);
    if !messages.is_empty() {
        header = header.child(
            crate::theme::inline(
                if expanded {
                    "Hide original"
                } else {
                    "Original"
                },
                t,
            )
            .key(format!("email-original-{id}"))
            .expanded(expanded)
            .press_on_return()
            .on_press(move |st: &mut State, tx: &mut Tx| {
                dispatch(
                    st,
                    tx,
                    ComponentAction::ToggleFlag {
                        key: original_key.clone(),
                    },
                )
            }),
        );
    }
    let mut panel = card(t)
        .key(format!("approval-{id}"))
        .w_full()
        .clip_rounded(t.radius.card);
    if !embedded || !messages.is_empty() {
        panel = panel.child(header);
    }
    if expanded {
        panel = panel.child(
            col()
                .key(format!("thread-{id}"))
                .w_full()
                .px(20.0)
                .py(8.0)
                .gap(10.0)
                .children(messages.iter().map(|msg| {
                    let sender = string(msg, "sender");
                    let text = msg["body_text"]
                        .as_str()
                        .or_else(|| msg["body"].as_str())
                        .unwrap_or("Message unavailable");
                    col()
                        .w_full()
                        .gap(6.0)
                        .child(label(sender, LABEL, t.secondary).w_full().wrap_anywhere())
                        .child(
                            label(text, crate::theme::BODY, t.prose)
                                .w_full()
                                .wrap_anywhere()
                                .selectable(true),
                        )
                        .child(hairline(t))
                })),
        );
    }
    panel.child(body_col)
}

fn generic_approval(s: &State, item: &Value, t: Theme) -> El {
    let home = s.page == Page::Home;
    let id = string(item, "approval_id");
    let tool = string(item, "tool");
    let heading = item["title"]
        .as_str()
        .and_then(source_name)
        .filter(|_| reviewable(item) || matches!(tool, "move_event" | "update_linear_issue"))
        .map_or_else(
            || {
                if reviewable(item) {
                    clean_tool_title(tool)
                } else {
                    "Review request".into()
                }
            },
            str::to_owned,
        );
    let require_preview = full_preview(item);
    let grantable = item["grantable"] == true;
    let rem_key = format!("remember-{id}");
    let rev_open_key = format!("revise-open-{id}");
    let rev_input_key = format!("revise-{id}");
    let remember = grantable && s.flags.contains(&rem_key);
    let rev_open = s.flags.contains(&rev_open_key);

    let mut body = col()
        .w_full()
        .px(if home { 8.0 } else { 10.0 })
        .py(if home { 6.0 } else { 8.0 })
        .gap(6.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(icon(
                    ICON_CHECK_CIRCLE,
                    if require_preview { t.warn } else { t.secondary },
                ))
                .child(
                    label(&heading, if home { ROW_TITLE } else { CARD_HEAD }, t.ink)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere(),
                ),
        );

    if let Some(ref_str) = item["reference"]
        .as_str()
        .and_then(source_name)
        .filter(|_| reviewable(item) || matches!(tool, "move_event" | "update_linear_issue"))
    {
        body = body.child(label(ref_str, META, t.secondary).wrap_anywhere());
    }

    let mut has_diff = false;
    let preview_rows = items(&item["preview"]["rows"]);
    if require_preview {
        body = body.child(hairline(t));
    } else if matches!(tool, "move_event" | "update_linear_issue") && !preview_rows.is_empty() {
        let mut grid = col().w_full().gap(if home { 6.0 } else { 9.0 });
        for entry in preview_rows {
            let (Some(lbl), Some(before), Some(after)) = (
                source_name(string(entry, "label")),
                source_name(string(entry, "before")),
                source_name(string(entry, "after")),
            ) else {
                continue;
            };
            has_diff = true;
            let after_col = if is_positive_status(after) {
                t.good
            } else {
                t.ink
            };
            grid = grid.child(
                row()
                    .w_full()
                    .gap(10.0)
                    .items_start()
                    .child(
                        label(lbl, META, t.secondary)
                            .w(84.0)
                            .shrink_by(0.0)
                            .truncate_fade(),
                    )
                    .child(if before.len() + after.len() > 28 {
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                label(format!("{before} →"), LABEL, t.secondary)
                                    .w_full()
                                    .wrap_anywhere(),
                            )
                            .child(label(after, LABEL, after_col).w_full().wrap_anywhere())
                    } else {
                        row()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(6.0)
                            .items_center()
                            .child(label(before, LABEL, t.secondary).shrink_by(0.0))
                            .child(label("→", META, t.muted).shrink_by(0.0))
                            .child(
                                label(after, LABEL, after_col)
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .wrap_anywhere(),
                            )
                    }),
            );
        }
        body = body.child(grid);
    }

    if !require_preview && let Some(fields) = exact_fields(item) {
        body = body.child(exact_review(id, fields, t));
    }
    body = review_details(body, item, t);

    if rev_open {
        let rev_txt = s.field(&rev_input_key).to_owned();
        let (s_rev, id_rev, r_key, r_open) = (
            s.session.clone(),
            id.to_owned(),
            rev_input_key.clone(),
            rev_open_key.clone(),
        );
        let mut drawer = col().w_full().gap(10.0).pt(4.0).child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    input(
                        s,
                        rev_input_key.clone(),
                        "Comment or tell Bud what to adjust…",
                        t,
                    )
                    .grow(1.0)
                    .single_line(),
                )
                .child(
                    button("Send note", t, !rev_txt.is_empty())
                        .disabled(s.busy || rev_txt.is_empty())
                        .on_press(move |st: &mut State, tx: &mut Tx| {
                            dispatch(
                                st,
                                tx,
                                ComponentAction::ReviseAction {
                                    session: s_rev.clone(),
                                    approval_id: id_rev.clone(),
                                    text: rev_txt.clone(),
                                    clear_keys: vec![r_key.clone(), r_open.clone()],
                                },
                            );
                        }),
                ),
        );
        if grantable {
            let rk = rem_key.clone();
            drawer = drawer.child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(
                        label(format!("Always allow {heading}"), META, t.secondary)
                            .grow(1.0)
                            .min_w(0.0),
                    )
                    .child(
                        toggle("Always allow", remember, t)
                            .key(format!("always-allow-{id}"))
                            .disabled(!reviewable(item))
                            .on_press(move |st: &mut State, tx: &mut Tx| {
                                dispatch(st, tx, ComponentAction::ToggleFlag { key: rk.clone() });
                            }),
                    ),
            );
        }
        body = body.child(drawer);
    }

    let (s_deny, id_deny) = (s.session.clone(), id.to_owned());
    let id_snooze = id.to_owned();
    let ro = rev_open_key;
    let primary_lbl = if remember {
        "Always allow"
    } else if has_diff {
        "Apply changes"
    } else {
        "Approve"
    };
    let key = format!("approval-ok-{id}");
    let approve = if remember
        || heightened_confirmation(item)
        || (require_preview && !tool.starts_with("workspace_"))
    {
        confirmed_action(s, item, key, primary_lbl, "Hold to approve", remember, t)
    } else {
        directly_approve(s, item, key, primary_lbl, false, remember, t)
    };
    body = body.child(
        row()
            .w_full()
            .pt(2.0)
            .gap(4.0)
            .items_center()
            .child(approve)
            .child(
                ghost_icon(format!("approval-comment-{id}"), "Comment", ICON_COMMENT, t).on_press(
                    move |st: &mut State, tx: &mut Tx| {
                        toggle_note(st, tx, &ro, &rev_input_key);
                    },
                ),
            )
            .child(
                ghost_icon(
                    format!("approval-snooze-{id}"),
                    "Move to Later",
                    ICON_CLOCK,
                    t,
                )
                .press_on_return()
                .on_press(move |st: &mut State, tx: &mut Tx| {
                    dispatch(
                        st,
                        tx,
                        ComponentAction::SnoozeItem {
                            item_id: format!("approval:{id_snooze}"),
                        },
                    );
                }),
            )
            .child(
                ghost_icon(format!("approval-deny-{id}"), "Decline", ICON_CLOSE, t)
                    .press_on_return()
                    .disabled(s.busy)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::DeclineAction {
                                session: s_deny.clone(),
                                approval_id: id_deny.clone(),
                            },
                        );
                    }),
            ),
    );
    card(t)
        .key(format!("approval-{id}"))
        .w_full()
        .clip_rounded(t.radius.card)
        .max_w(400.0)
        .child(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Page;
    use rune::Env;
    use serde_json::json;

    #[test]
    fn outgoing_html_and_exact_request_take_precedence_over_preview() {
        let mut s = State::default();
        crate::home::preview(&mut s);
        s.page = Page::Chat;
        let html = r#"<a href="https://example.org/document">Document</a>"#;
        let item = json!({
            "approval_id":"html1", "tool":"GMAIL_SEND_EMAIL",
            "args":{"recipient_email":"review@example.org","subject":"Document","body":html,"is_html":true},
            "preview":{"proposed_body_text":"Document"},
            "review":{"require_full_preview":true,"details":"Verified destination","reason":"Review the message."}
        });
        assert_eq!(email_origin(&item).2, html);
        s.snapshot.pending_approvals = vec![item.clone()];
        assert!(can_approve(&s, &item));
        let mut rt = crate::app()
            .init(move || s)
            .headless_runtime((900.0, 900.0), Env::default());
        rt.frame(0.0);
        for key in [
            "full-preview-html1",
            "review-details-html1",
            "review-reason-html1",
        ] {
            assert!(rt.find(key).is_some(), "{key}");
        }
    }

    #[test]
    fn ordinary_email_posts_once_on_click_enter_or_space() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;
        use std::time::{Duration, Instant};
        for activation in [
            None,
            Some(rune::Key::Enter),
            Some(rune::Key::Text(" ".into())),
        ] {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            listener.set_nonblocking(true).unwrap();
            let tokio = tokio::runtime::Runtime::new().unwrap();
            let _guard = tokio.enter();
            let app = crate::app();
            let handle = app.handle();
            let api = crate::api::Api::approval_fixture(listener.local_addr().unwrap());
            let mut rt = app
                .init(move || {
                    let mut s = State::with_handle(handle);
                    crate::home::preview(&mut s);
                    s.page = Page::Chat;
                    s.api = Some(api);
                    s.snapshot.pending_approvals = vec![json!({
                        "approval_id":"mail-proof", "tool":"send_email",
                        "require_full_preview":true,
                        "args":{"to":["example@example.test"],"subject":"Draft","body":"Original draft."}
                    })];
                    s
                })
                .headless_runtime((900.0, 680.0), Env::default());
            rt.frame(0.0);
            let path = format!(
                "POST /sessions/{}/approvals/mail-proof HTTP/1.1",
                rt.state.session
            );
            let key = "email-send-mail-proof";
            let ([x, y, w, h], _) = rt.presented(key).unwrap();
            let (x, y) = (x + w / 2.0, y + h / 2.0);
            rt.pointer_down(x, y);
            rt.frame(0.0);
            rt.update(|s, _| {
                s.snapshot.pending_approvals[0]["args"]["body"] = json!("Revised draft.")
            });
            rt.frame(0.0);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            assert!(
                !rt.state.busy,
                "revised draft did not receive the old click"
            );
            if let Some(ref activation) = activation {
                rt.window_focus(true);
                rt.update(|_, tx| tx.focus(key, true));
                rt.frame(0.0);
                assert_eq!(rt.presented_focus_key(), Some(key));
                for _ in 0..2 {
                    rt.key(rune::KeyEvent {
                        key: activation.clone(),
                        mods: Default::default(),
                    });
                }
                rt.frame(0.0);
            } else {
                rt.click(key);
                rt.click(key);
            }
            assert!(rt.find("email-send-mail-proof-confirm").is_none());
            assert!(rt.state.busy);
            let deadline = Instant::now() + Duration::from_secs(3);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("No approval POST: {error}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), path);
            let mut len = 0;
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = value.trim().parse().unwrap();
                }
            }
            let mut payload = vec![0; len];
            reader.read_exact(&mut payload).unwrap();
            let payload: Value = serde_json::from_slice(&payload).unwrap();
            assert_eq!(payload["approved"], true);
            assert_eq!(payload["remember"], false);
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 16\r\nConnection: close\r\n\r\n{\"applied\":true}").unwrap();
        }
    }

    #[test]
    fn deleting_an_event_does_not_inherit_ordinary_send_behavior() {
        let mut s = State::default();
        crate::home::preview(&mut s);
        s.page = Page::Chat;
        s.snapshot.pending_approvals = vec![json!({
            "approval_id":"event-delete", "tool":"delete_event", "args":{"event_id":"local-example"}
        })];
        let mut rt = crate::app()
            .init(move || s)
            .headless_runtime((900.0, 680.0), Env::default());
        rt.frame(0.0);
        let key = "approval-ok-event-delete";
        let ([x, y, w, h], _) = rt.presented(key).unwrap();
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        rt.pointer_down(x, y);
        rt.frame(0.2);
        rt.update(|s, _| {
            s.snapshot.pending_approvals[0]["args"]["event_id"] = json!("revised-event")
        });
        rt.frame(0.6);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(rt.find("approval-ok-event-delete-confirm").is_none());
        assert!(!rt.state.busy);
        rt.click(key);
        assert!(rt.find("approval-ok-event-delete-confirm").is_some());
        rt.click("approval-ok-event-delete-cancel");
        assert!(rt.find("approval-ok-event-delete-confirm").is_none());
        assert_eq!(rt.state.snapshot.pending_approvals.len(), 1);
    }

    #[test]
    fn high_risk_confirmation_is_bound_to_reviewed_content_and_can_be_cancelled() {
        let mut s = State::default();
        crate::home::preview(&mut s);
        s.page = Page::Chat;
        s.snapshot.pending_approvals = vec![json!({
            "approval_id":"mail-proof", "tool":"send_email",
            "review":{"risk":"high","concern":"exfiltration"},
            "args":{"to":["example@example.test"],"subject":"Draft","body":"Original draft."}
        })];
        let mut rt = crate::app()
            .init(move || s)
            .headless_runtime((720.0, 510.0), Env::default());
        rt.frame(0.0);
        let ([x, y, w, h], _) = rt.presented("email-send-mail-proof").unwrap();
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        rt.pointer_down(x, y);
        rt.frame(0.7);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(rt.find("email-send-mail-proof-confirm").is_none());
        rt.window_focus(true);
        rt.update(|_, tx| tx.focus("email-send-mail-proof", true));
        rt.frame(0.0);
        assert_eq!(rt.presented_focus_key(), Some("email-send-mail-proof"));
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.0);
        assert!(rt.find("email-send-mail-proof-confirm").is_some());
        assert_eq!(rt.state.snapshot.pending_approvals.len(), 1);
        rt.click("email-send-mail-proof-cancel");
        assert!(rt.find("email-send-mail-proof-confirm").is_none());
        rt.click("email-send-mail-proof");
        assert!(rt.find("email-send-mail-proof-confirm").is_some());
        rt.update(|s, _| {
            s.snapshot.pending_approvals[0]["args"]["body"] = json!("Revised draft.");
        });
        rt.frame(0.0);
        assert!(rt.find("email-send-mail-proof").is_some());
        assert!(rt.find("email-send-mail-proof-confirm").is_none());
    }

    #[test]
    fn evidence_links_accept_only_safe_originals() {
        let mut call = Activity {
            seq: 1,
            id: "read".into(),
            title: "GMAIL_FETCH_MESSAGE_BY_ID".into(),
            args: json!({}),
            result: Some((
                "ok".into(),
                json!({
                    "subject":"Status", "snippet":"The review is ready.",
                    "web_url":"https://mail.google.com.evil.example/mail/status"
                })
                .to_string(),
            )),
        };
        let source = activity_source(&call).unwrap();
        assert_eq!(source.excerpt.as_deref(), Some("The review is ready."));
        assert!(source.url.is_none());
        call.result = Some((
            "ok".into(),
            json!({"web_url":"https://mail.google.com/mail/u/0/#inbox/status"}).to_string(),
        ));
        assert!(activity_source(&call).unwrap().url.is_some());
        call.title = "read_file".into();
        call.args = json!({"path":"../outside.txt"});
        assert!(activity_source(&call).unwrap().path.is_none());
    }

    #[test]
    fn missing_changed_or_edited_mail_cannot_be_approved() {
        let mut s = State::default();
        let mut item = json!({
            "approval_id":"a", "tool":"send_email", "require_full_preview":true,
            "args":{"to":["review@example.org"]}, "preview":{"proposed_body_text":"Display only"}
        });
        s.snapshot.pending_approvals = vec![item.clone()];
        assert!(!can_approve(&s, &item));
        item["args"]["body"] = json!("Exact body");
        assert!(!can_approve(&s, &item));
        s.snapshot.pending_approvals = vec![item.clone()];
        assert!(can_approve(&s, &item));
        for field in ["draft-a-to", "draft-a-subject", "draft-a-body", "revise-a"] {
            s.fields.insert(field.to_owned(), TextEdit::new("Changed"));
            assert!(!can_approve(&s, &item), "{field}");
            s.fields.remove(field);
        }
        s.snapshot.pending_approvals.clear();
        assert!(!can_approve(&s, &item));
    }

    #[test]
    fn full_preview_is_not_replaced_by_a_summary_or_a_diff() {
        let mut s = State::default();
        crate::home::preview(&mut s);
        s.page = Page::Chat;
        s.snapshot.pending_approvals = vec![json!({
            "approval_id":"post1", "tool":"SLACK_SEND_MESSAGE", "require_full_preview":true,
            "args":{"channel":"general","text":"Entire message"},
            "preview":{"rows":[{"label":"Summary","before":"A","after":"B"}]},
            "review":{"details":"Workspace: Example"}
        })];
        let mut rt = crate::app()
            .init(move || s)
            .headless_runtime((900.0, 680.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("full-preview-post1").is_some());
        assert!(rt.find("review-details-post1").is_some());
        assert!(rt.find("approval-ok-post1").is_some());
    }

    #[test]
    fn opaque_execution_request_cannot_be_approved() {
        let mut s = State::default();
        crate::home::preview(&mut s);
        s.page = Page::Chat;
        let item = json!({"approval_id":"opaque","tool":"run_shell","require_full_preview":true,
            "title":"Run token_opaque", "args":{"command":"printf token_opaque","argv":["--token_opaque"]},
            "review":{"details":"token_opaque"}});
        s.snapshot.pending_approvals = vec![item.clone()];
        assert!(!can_approve(&s, &item));
        let mut rt = crate::app()
            .init(move || s)
            .headless_runtime((900.0, 680.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("review-missing-opaque").is_some());
        assert!(rt.find("approval-deny-opaque").is_some());
        assert!(rt.find("full-preview-opaque").is_none());
        assert!(!rt.accessibility_tree().nodes.iter().any(|(_, node)| {
            node.label()
                .is_some_and(|text| text.contains("token_opaque"))
        }));
    }

    #[test]
    fn email_draft_edit_switches_primary_action_and_reset_restores_send() {
        let mut state = State::default();
        crate::home::preview(&mut state);
        state.page = Page::Chat;
        state.snapshot.pending_approvals = vec![json!({
            "approval_id": "mail1",
            "tool": "send_email",
            "args": {"to":["priya@northwind.com"], "body":"Hi Priya, Friday works."},
            "preview": {
                "kind": "email",
                "source": "gmail",
                "subject": "Northwind check-in",
                "messages": [{"to": ["priya@northwind.com"]}],
                "proposed_body_text": "Hi Priya, Friday works."
            }
        })];
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((900.0, 680.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("email-send-mail1").is_some());
        let ([_, _, send_width, send_height], _) = rt.presented("email-send-mail1").unwrap();
        assert_eq!(send_width, 44.0, "Send remains an icon target");
        assert_eq!(send_height, 32.0);
        assert!(rt.find("email-revise-mail1").is_none());
        assert!(
            rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some("Send email"))
        );
        assert!(
            rt.elements()
                .iter()
                .any(|element| element.help.as_deref() == Some("Send email"))
        );

        rt.click("draft-mail1-subject");
        rt.key(rune::KeyEvent {
            key: rune::Key::Text("!".into()),
            mods: rune::Mods::default(),
        });
        rt.frame(0.0);
        assert!(rt.find("email-revise-mail1").is_some());
        assert!(rt.find("email-reset-mail1").is_some());
        assert!(rt.find("email-send-mail1").is_none());

        rt.click("email-reset-mail1");
        rt.frame(0.0);
        assert!(rt.find("email-send-mail1").is_some());
        assert!(rt.find("email-revise-mail1").is_none());

        rt.state.snapshot.pending_approvals[0]["tool"] = json!("GMAIL_CREATE_EMAIL_DRAFT");
        rt.invalidate();
        rt.frame(0.0);
        assert!(
            rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| { node.label() == Some("Save draft") && !node.is_disabled() })
        );
        assert!(
            rt.elements()
                .iter()
                .any(|element| element.help.as_deref() == Some("Save draft"))
        );
    }

    #[test]
    fn home_linear_diff_cannot_enable_approval_without_exact_details() {
        let mut state = State::default();
        crate::home::preview(&mut state);
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((1440.0, 1024.0), Env::default());
        rt.frame(0.0);
        rt.click("queue-approval:launch-decisions");
        assert!(rt.find("review-missing-launch-decisions").is_some());
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| { node.label() == Some("Apply changes") && node.is_disabled() })
        );
        rt.click("approval-ok-launch-decisions");
        assert!(!rt.state.busy);
    }

    #[test]
    fn approval_path_requires_viewed_session_and_pending_id() {
        use crate::actions::approval_path;
        let mut state = State::default();
        crate::home::preview(&mut state);
        state.snapshot.pending_approvals =
            vec![json!({"approval_id": "ok_1", "tool": "run_shell", "args": {}})];
        assert_eq!(
            approval_path(&state, "preview", "ok_1", "").as_deref(),
            Some("sessions/preview/approvals/ok_1")
        );
        assert!(approval_path(&state, "other", "ok_1", "").is_none());
        assert!(approval_path(&state, "preview", "../bad", "").is_none());
        assert!(approval_path(&state, "preview", "missing", "").is_none());
    }

    #[test]
    fn comment_icon_toggles_revise_drawer_and_always_allow() {
        let mut state = State::default();
        crate::home::preview(&mut state);
        state.page = Page::Chat;
        state.snapshot.pending_approvals = vec![json!({
            "approval_id": "linear1",
            "tool": "update_linear_issue",
            "grantable": true,
            "args": {
                "owner": {"before": "Unassigned", "after": "Dana Kim"}
            }
        })];
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((900.0, 680.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("always-allow-linear1").is_none());

        rt.click("approval-comment-linear1");
        rt.frame(0.0);
        assert!(rt.find("always-allow-linear1").is_some());
        assert!(rt.find("revise-linear1").is_some());

        rt.click("approval-comment-linear1");
        rt.frame(0.0);
        assert!(rt.find("always-allow-linear1").is_none());
    }
}

#[cfg(test)]
#[test]
fn long_address_respects_copy_toggle_and_wide_card_bounds() {
    for width in [720.0, 839.0, 840.0, 960.0, 1440.0] {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                crate::home::preview_dark(&mut s);
                crate::ui_audit::apply(&mut s, "worst").unwrap();
                s
            })
            .headless_runtime((width, 510.0), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        if width < 840.0 {
            rt.click("queue-approval:email-jordan");
        }
        let ([x, _, w, _], _) = rt.presented("draft-email-jordan-to").unwrap();
        let ([copy_x, _, copy_w, _], _) = rt.presented("Recipients").unwrap();
        let ([card_x, _, card_w, _], _) = rt.presented("approval-email-jordan").unwrap();
        assert!(
            w >= 80.0 && x + w <= copy_x - 3.0,
            "recipient overlaps copies at {width}pt: addr {x}+{w}, copies {copy_x}+{copy_w}"
        );
        assert!(copy_x + copy_w <= card_x + card_w);
        let address = rt.state.snapshot.pending_approvals[0]["args"]["to"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some("To")
                    && node.value() == Some(address.as_str()))
        );
        rt.update(|_, tx| tx.focus("draft-email-jordan-to", true));
        rt.frame(0.0);
        rt.key(rune::KeyEvent {
            key: rune::Key::End,
            mods: Default::default(),
        });
        rt.frame(0.0);
        let edit = &rt.state.fields["draft-email-jordan-to"];
        assert_eq!(
            edit.text, address,
            "keyboard navigation must not edit the address"
        );
        assert_eq!(
            edit.focus,
            address.len(),
            "keyboard reaches the full domain"
        );
        rt.update(|_, tx| tx.focus("Recipients", true));
        rt.frame(0.0);
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.0);
        assert!(rt.state.flags.contains("copies-email-jordan"));
        assert!(rt.find("envelope-to-full-email-jordan").is_some());
        assert!(rt.find("email-send-email-jordan").is_some());
        assert!(rt.state.error.is_none() && !rt.state.sending);
    }
}
