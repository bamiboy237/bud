use std::hash::{DefaultHasher, Hash, Hasher};

use rune::{
    El, ScrollSpec, TextEdit, Tx, auto_grow, col, row, text_input,
    tok::{TextStyle, motion},
};
use serde_json::Value;

use crate::{
    actions::{ComponentAction, dispatch},
    questions,
    state::{Activity, Page, State, items, string},
    theme::{
        CARD_HEAD, EMAIL_BODY, LABEL, META, ROW_TITLE, Theme, action, button, card,
        catalog_ghost_icon, catalog_icon, hairline, input, label, paragraph, space, toggle,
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
    let data: Value = serde_json::from_str(result).unwrap_or_default();
    if data["ok"] == false || data["successful"] == false || !data["error"].is_null() {
        return None;
    }
    let scope = ["path", "directory"]
        .into_iter()
        .find_map(|key| call.args[key].as_str().and_then(source_name));
    let mut title = scope.map_or_else(
        || "Searched files".to_owned(),
        |scope| format!("Searched {scope}"),
    );
    if let Some(count) = data["count"].as_u64() {
        title.push_str(&format!(" ({count} found)"));
    }
    Some(title)
}

fn source_title(sources: &[Evidence], search: Option<String>) -> String {
    let files = sources
        .iter()
        .filter(|source| source.kind == "file")
        .count();
    let emails = sources
        .iter()
        .filter(|source| source.kind == "email")
        .count();
    let calendar = sources.iter().any(|source| source.kind == "calendar");
    let mut groups: Vec<String> = search.into_iter().collect();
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
    let total = groups.len();
    let mut title = String::new();
    for (index, group) in groups.into_iter().enumerate() {
        if index == 0 {
            title.push_str(&group);
        } else {
            if index + 1 == total {
                title.push_str(if total == 2 { " and " } else { ", and " });
            } else {
                title.push_str(", ");
            }
            // Each generated group starts with an ASCII verb. Preserve path,
            // provider and document casing in the remainder of the sentence.
            let mut chars = group.chars();
            if let Some(first) = chars.next() {
                title.extend(first.to_lowercase());
                title.push_str(chars.as_str());
            }
        }
    }
    title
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
    let title = source_title(&sources, search);
    if sources.is_empty() {
        return Some(
            label(title, META, t.secondary)
                .key(format!("activity-{seq}"))
                .w_full()
                .wrap_anywhere(),
        );
    }
    let open = s.disclosed.contains(&seq);
    let heading = action(&title, t)
        .key("activity-trigger")
        .h(28.0)
        .px(4.0)
        .gap(6.0)
        .expanded(open)
        .child(catalog_icon("circle-check", t.icon.sm, t.good))
        .child(
            label(&title, META, t.secondary)
                .min_w(0.0)
                .truncate_fade()
                .help_when_truncated(title),
        )
        .child(
            catalog_icon("chevron-down", 11.0, t.secondary)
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
        "email" => ("mail", t.rose),
        "calendar" => ("calendar", t.good),
        _ => ("file-text", t.warn),
    };
    let line = || {
        row()
            .items_center()
            .gap(5.0)
            .min_w(0.0)
            .child(catalog_icon(glyph, 14.0, tone))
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
            .child(catalog_icon(
                if open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                10.0,
                t.secondary,
            ))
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
            start.format("%a, %b %-d, %-I:%M %p"),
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
        .max_w(520.0)
        .padding(12.0)
        .gap(6.0)
        .child(label("Review actions", CARD_HEAD, t.ink).w_full());
    for (index, item) in approvals.iter().enumerate() {
        let id = string(item, "approval_id");
        let tool = string(item, "tool");
        // The model's title names the original action; after an owner changes
        // its destination, a collapsed row must not keep implying the old one.
        let changed_recipient = is_mail(tool)
            && s.fields
                .get(&format!("draft-{id}-to"))
                .is_some_and(|edit| edit.text != email_origin(item).0);
        let title = if changed_recipient {
            clean_tool_title(tool)
        } else {
            item["title"]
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
                )
        };
        let open_key = format!("review-row-open:{}:{id}", s.session);
        let closed_key = format!("review-row-closed:{}:{id}", s.session);
        let revising = s.flags.contains(&format!("revise-open-{id}"));
        // A row's explicit disclosure survives changes to the queue order.
        // The first row is only the default when the owner has not chosen.
        let open = revising
            || s.flags.contains(&open_key)
            || (index == 0 && !s.flags.contains(&closed_key));
        let context = if open {
            None
        } else if changed_recipient {
            Some(
                mail_edit(s, item)
                    .and_then(|edit| edit["to"].as_str().and_then(source_name).map(str::to_owned))
                    .unwrap_or_else(|| "Check edits".into()),
            )
        } else {
            pending_review_context(item)
        };
        let accessible = context
            .as_ref()
            .map_or_else(|| title.clone(), |context| format!("{title}, {context}"));
        let session = s.session.clone();
        let request = (**item).clone();
        let toggle = action(&accessible, t)
            .key(format!("review-row-{id}"))
            .disabled(revising)
            .w_full()
            .min_h(28.0)
            .px(4.0)
            .gap(6.0)
            .items_center()
            .expanded(open)
            .child(catalog_icon(
                match tool {
                    mail if is_mail(mail) => "mail",
                    "create_event"
                    | "move_event"
                    | "delete_event"
                    | "GOOGLECALENDAR_CREATE_EVENT" => "calendar",
                    "workspace_create" | "workspace_update" => "file-text",
                    _ => "clock-3",
                },
                14.0,
                t.secondary,
            ))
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
            .child(catalog_icon(
                if open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                11.0,
                t.secondary,
            ))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if s.session != session || !s.snapshot.pending_approvals.contains(&request) {
                    return;
                }
                if open {
                    s.flags.remove(&open_key);
                    s.flags.insert(closed_key.clone());
                } else {
                    s.flags.remove(&closed_key);
                    s.flags.insert(open_key.clone());
                }
                tx.animated();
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
                    .format("%a, %b %-d, %Y, %-I:%M:%S%.f %p %:z")
                    .to_string(),
                // Slack channels are often expressed as #channel-name. The
                // leading hash is part of the destination, not a Markdown heading.
                ("channel", Value::String(value))
                    if value.strip_prefix('#').and_then(source_name).is_some() =>
                {
                    value.clone()
                }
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

pub(crate) fn review_details(body: El, item: &Value, t: Theme) -> El {
    review_details_except(body, item, &[], t)
}

fn mail_review_details(body: El, item: &Value, t: Theme) -> El {
    // The native fields already display exact outgoing To, Subject and Message.
    // A full-preview mail also expands its Cc/Bcc envelope before approval.
    // Keep every remaining audited field, including any newly supported metadata.
    review_details_except(
        body,
        item,
        &["To", "Subject", "Exact message", "Cc", "Bcc"],
        t,
    )
}

fn review_details_except(mut body: El, item: &Value, visible: &[&str], t: Theme) -> El {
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
        let remaining: Vec<_> = fields
            .into_iter()
            .filter(|(name, _)| !visible.contains(name))
            .collect();
        if full_preview(item) && !remaining.is_empty() {
            body = body.child(exact_review(id, remaining, t));
        } else if is_mail(string(item, "tool")) {
            body = body.children(remaining.into_iter().map(|(name, value)| {
                paragraph(format!("{name}: {value}"), t.secondary).selectable(true)
            }));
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

fn exact_review(id: &str, mut fields: Vec<ReviewField>, t: Theme) -> El {
    // Start with the destination, then the revision/evidence, then the payload.
    // Sorting only workspace fields preserves other tool-specific review order.
    if fields.iter().any(|(name, _)| *name == "Workspace file") {
        fields.sort_by_key(|(name, _)| match *name {
            "Workspace file" => 0,
            "Required file revision" => 1,
            _ => 2,
        });
    }
    col()
        .key(format!("full-preview-{id}"))
        .w_full()
        .gap(8.0)
        .children(fields.into_iter().map(|(name, value)| {
            // Keep the exact message/description and long recipient lists
            // reviewable in a local viewport, rather than pushing the fixed
            // decision controls out of the transcript.
            let bounded = name == "Exact file content"
                || value.chars().count() > 220
                || value.lines().count() > 4;
            let exact = if name == "Exact file content" && value.is_empty() {
                label("Empty file", META, t.secondary)
            } else {
                paragraph(value, t.prose).selectable(true)
            };
            let content = if bounded {
                let key = if name == "Exact file content" {
                    format!("file-content-{id}")
                } else {
                    format!("exact-content-{id}-{name}")
                };
                col()
                    .key(key)
                    .w_full()
                    .max_h(if t.short_viewport { 128.0 } else { 240.0 })
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .scroll_edge_fade(6.0)
                    .child(exact)
            } else {
                exact
            };
            col()
                .key(format!("field-{id}-{name}"))
                .w_full()
                .gap(2.0)
                .child(label(name, META, t.secondary))
                .child(content)
        }))
}

// IME preedit is visible but not yet committed into the reviewed argument.
pub(crate) fn approval_fields_composing(s: &State, item: &Value) -> bool {
    let id = string(item, "approval_id");
    (s.flags.contains(&format!("revise-open-{id}"))
        && s.field_is_composing(&format!("revise-{id}")))
        || (is_mail(string(item, "tool"))
            && ["to", "subject", "body"]
                .iter()
                .any(|field| s.field_is_composing(&format!("draft-{id}-{field}"))))
}

pub(crate) fn can_approve(s: &State, item: &Value) -> bool {
    let id = string(item, "approval_id");
    if s.busy
        || s.approval_in_flight.is_some()
        || approval_fields_composing(s, item)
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

// Only fields that actually belong to the approved mail call may be edited.
fn editable_mail_arg<'a>(item: &'a Value, field: &str) -> Option<&'a str> {
    let tool = string(item, "tool");
    if !is_mail(tool)
        || item["args"]
            .get("is_html")
            .is_some_and(|v| !v.is_null() && v != false)
    {
        return None;
    }
    if matches!(tool, "draft_reply" | "GMAIL_REPLY_TO_THREAD") && field != "body" {
        return None;
    }
    let aliases: &[&'static str] = match field {
        "to" => &[
            "to",
            "recipient",
            "recipient_email",
            "recipient_email_address",
        ],
        "subject" => &["subject"],
        "body" => &["body", "content", "reply"],
        _ => return None,
    };
    let mut present = aliases
        .iter()
        .copied()
        .filter(|key| item["args"].get(*key).is_some());
    let key = present.next()?;
    if present.next().is_some() {
        return None;
    }
    let value = &item["args"][key];
    if value.is_string()
        || (field == "to"
            && value
                .as_array()
                .is_some_and(|xs| !xs.is_empty() && xs.iter().all(Value::is_string)))
    {
        Some(key)
    } else {
        None
    }
}

/// The API receives only changed user-authored fields and the exact original
/// argument object. The server validates the schema and persists the override.
fn mail_edit(s: &State, item: &Value) -> Option<Value> {
    if approval_fields_composing(s, item) {
        return None;
    }
    let id = string(item, "approval_id");
    let (to, subject, body, _, _) = email_origin(item);
    let mut edit = serde_json::Map::new();
    for (field, original) in [("to", to), ("subject", subject), ("body", body)] {
        let Some(value) = s
            .fields
            .get(&format!("draft-{id}-{field}"))
            .map(|v| v.text.as_str())
        else {
            continue;
        };
        if value == original {
            continue;
        }
        let key = editable_mail_arg(item, field)?;
        if value.contains('\0') || (field != "body" && value.contains(['\r', '\n'])) {
            return None;
        }
        if field == "body" && value.trim().is_empty() {
            return None;
        }
        if field == "to" {
            let mut distinct = std::collections::HashSet::new();
            let addresses: Vec<_> = value.split(',').map(str::trim).collect();
            if item["args"][key].is_string() && addresses.len() != 1 {
                return None;
            }
            if addresses.is_empty()
                || !addresses.iter().all(|address| {
                    address.split_once('@').is_some_and(|(local, domain)| {
                        !local.is_empty() && domain.contains('.') && !domain.contains('@')
                    }) && !address.chars().any(char::is_whitespace)
                        && !address.contains(['<', '>'])
                        && distinct.insert(address.to_ascii_lowercase())
                })
            {
                return None;
            }
        }
        edit.insert(field.into(), Value::String(value.to_owned()));
    }
    if edit.is_empty() {
        return None;
    }
    edit.insert("original_args".into(), item["args"].clone());
    Some(Value::Object(edit))
}

fn effective_mail(item: &Value, edit: &Value) -> Option<Value> {
    let mut effective = item.clone();
    for field in ["to", "subject", "body"] {
        if let Some(value) = edit[field].as_str() {
            let key = editable_mail_arg(item, field)?;
            effective["args"][key] = if field == "to" && item["args"][key].is_array() {
                serde_json::json!(value.split(',').map(str::trim).collect::<Vec<_>>())
            } else {
                serde_json::json!(if field == "to" { value.trim() } else { value })
            };
        }
    }
    Some(effective)
}

pub(crate) fn can_approve_with_edit(s: &State, item: &Value, edit: Option<&Value>) -> bool {
    let Some(edit) = edit else {
        return can_approve(s, item);
    };
    let id = string(item, "approval_id");
    !s.busy
        && s.approval_in_flight.is_none()
        && !approval_fields_composing(s, item)
        && s.snapshot.pending_approvals.contains(item)
        && reviewable(item)
        && s.field(&format!("revise-{id}")).is_empty()
        && mail_edit(s, item).as_ref() == Some(edit)
        && effective_mail(item, edit).is_some_and(|effective| reviewable(&effective))
}

fn approve_with_edit(
    s: &mut State,
    tx: &mut Tx,
    session: &str,
    item: &Value,
    remember: bool,
    edit: Option<&Value>,
) {
    if let Some(edit) = edit {
        if s.session != session || remember || !can_approve_with_edit(s, item, Some(edit)) {
            return;
        }
        dispatch(
            s,
            tx,
            ComponentAction::ApproveEditedMail {
                session: session.to_owned(),
                approval_id: string(item, "approval_id").to_owned(),
                edit: edit.clone(),
            },
        );
    } else {
        approve_reviewed(s, tx, session, item, remember);
    }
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
    let cc = addresses(&args["cc"]);
    let bcc = addresses(&args["bcc"]);
    let cc_label = match (cc.is_empty(), bcc.is_empty()) {
        (true, true) => None,
        (false, true) => Some(format!("Cc ({})", cc.split(',').count())),
        (true, false) => Some(format!("Bcc ({})", bcc.split(',').count())),
        (false, false) => Some(format!(
            "Cc, Bcc ({})",
            cc.split(',').count() + bcc.split(',').count()
        )),
    };
    (to, subject, body, header_label, cc_label)
}

fn is_positive_status(val: &str) -> bool {
    let lower = val.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "ready" | "ready for review" | "approved" | "done" | "complete" | "completed"
    )
}

/// Keep the native input itself editable (or selectable when bound to the
/// original request), with compact inline affordances and a stable focus target.
fn mail_field(
    s: &State,
    item: &Value,
    field: &str,
    fallback: &str,
    style: TextStyle,
    t: Theme,
) -> El {
    let id = string(item, "approval_id");
    let key = format!("draft-{id}-{field}");
    let default_edit = TextEdit::new(fallback);
    let edit_ref = s.fields.get(&key).unwrap_or(&default_edit);
    let seed = fallback.to_owned();
    let read_only =
        editable_mail_arg(item, field).is_none() || s.busy || s.approval_in_flight.is_some();
    let (name, hint) = match field {
        "to" => ("To", "Recipient’s email address"),
        "subject" => ("Subject", "Email subject"),
        _ => ("Message", "Write your message…"),
    };
    let field_input = text_input(edit_ref, style)
        .key(key.clone())
        .label(name)
        .read_only(read_only)
        .placeholder(hint, t.secondary)
        .color(t.ink)
        .caret(t.ink, t.accent.alpha(0.24))
        .w_full()
        .min_w(0.0)
        .on_edit(move |st: &mut State| {
            crate::motion_hold::disarm(st);
            st.fields
                .entry(key.clone())
                .or_insert_with(|| TextEdit::new(&seed))
        });
    if field != "body" {
        let help = if read_only {
            if edit_ref.text.is_empty() {
                "Read only".to_owned()
            } else {
                format!("Read only: {}", edit_ref.text)
            }
        } else {
            edit_ref.text.clone()
        };
        return field_input
            .single_line()
            .min_h(22.0)
            .focus_ring(1.0, 0.0, t.interaction.focus_ring)
            .help(help)
            .clip_x();
    }
    // Long content scrolls within the body rather than stretching the
    // transcript or clipping the caret beneath a fixed-height editor.
    auto_grow(
        field_input.wrap_anywhere(),
        2,
        if t.short_viewport { 6 } else { 12 },
    )
    .key(format!("draft-{id}-body-viewport"))
    .scroll_edge_fade(24.0)
    .scroll_margin(8.0)
    .w_full()
    .min_w(0.0)
    .focus_within_ring(1.0, 0.0, t.interaction.focus_ring)
}

pub fn previous_draft(s: &State, item: &Value, t: Theme) -> El {
    let (to, subject, body, _, _) = email_origin(item);
    let id = string(item, "approval_id");
    let key = format!("previous-mail-{id}");
    let open = s.flags.contains(&key);
    let mut panel = col()
        .key(format!("{key}-container"))
        .w_full()
        .max_w(512.0)
        .items_start()
        .gap(8.0)
        .child(
            action("Earlier draft", t)
                .key(key.clone())
                .min_h(34.0)
                .px(12.0)
                .gap(8.0)
                .radius(10.0)
                .expanded(open)
                .fill(t.fill.alpha(0.85))
                .hover_fill(t.fill)
                .child(catalog_icon("mail", t.icon.md, t.rose))
                .child(label("Earlier draft", LABEL, t.ink))
                .child(
                    label(&subject, META, t.secondary)
                        .min_w(0.0)
                        .truncate_fade()
                        .help_when_truncated(subject.clone()),
                )
                .child(catalog_icon(
                    if open {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    t.icon.md,
                    t.secondary,
                ))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    dispatch(s, tx, ComponentAction::ToggleFlag { key: key.clone() })
                }),
        );
    if open {
        panel = panel.child(
            card(t)
                .padding(16.0)
                .gap(10.0)
                .key(format!("previous-mail-content-{id}"))
                .max_h(if t.short_viewport { 132.0 } else { 240.0 })
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_edge_fade(8.0)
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
    } else {
        s.cancel_field_composition(input);
    }
    if s.flags.contains(flag) {
        tx.focus(input.to_owned(), false);
        tx.scroll_into_view(input.to_owned());
    }
}

struct ApprovalIntent {
    remember: bool,
    edit: Option<Value>,
}

// Keep the same dimensions and contrast treatment as the disabled Send plane
// when a text-labelled decision must remain explicit (e.g. high-risk confirmation).
pub(crate) fn approval_button(title: &str, t: Theme, enabled: bool) -> El {
    let palette = if enabled {
        t
    } else {
        Theme {
            primary: t.send_idle,
            on_primary: t.disabled_ink,
            ..t
        }
    };
    button(title, palette, true).help(title).disabled(!enabled)
}

// A disabled native control must not acquire a later enabled press handler
// when blur commits an IME candidate between pointer-down and pointer-up.
pub(crate) fn review_intent_button(button: El, key: &str, enabled: bool) -> El {
    row()
        .key(format!("{key}-intent-{enabled}"))
        .preserve_focus_on_press(!enabled)
        .child(button)
}

fn directly_approve(
    s: &State,
    item: &Value,
    key: String,
    title: &str,
    send_icon: bool,
    intent: ApprovalIntent,
    t: Theme,
) -> El {
    let ApprovalIntent { remember, edit } = intent;
    let session = s.session.clone();
    let item = item.clone();
    let enabled = can_approve_with_edit(s, &item, edit.as_ref());
    // Rune binds a pointer release to the original element path. A revision must
    // replace that path, not update the old click handler beneath the pointer.
    let mut revision = DefaultHasher::new();
    (
        &session,
        item.to_string(),
        remember,
        edit.as_ref().map(Value::to_string),
        approval_fields_composing(s, &item),
    )
        .hash(&mut revision);
    let control = if send_icon {
        crate::theme::primary_send(key.clone(), title, t, enabled).radius(t.radius.sm)
    } else {
        approval_button(title, t, enabled)
            .key(&key)
            .h(28.0)
            .press_on_return()
    };
    row()
        .key(format!("{key}-revision-{:x}", revision.finish()))
        .child(if enabled {
            control.on_press(move |s: &mut State, tx: &mut Tx| {
                if !tx.key_repeat() {
                    approve_with_edit(s, tx, &session, &item, remember, edit.as_ref());
                }
            })
        } else {
            control
        })
}

fn confirmed_action(
    s: &State,
    item: &Value,
    key: String,
    title: &str,
    hold_title: &str,
    intent: ApprovalIntent,
    t: Theme,
) -> El {
    let ApprovalIntent { remember, edit } = intent;
    let session = s.session.clone();
    let item = item.clone();
    let enabled = can_approve_with_edit(s, &item, edit.as_ref());
    let mut revision = DefaultHasher::new();
    (
        item.to_string(),
        edit.as_ref().map(Value::to_string),
        approval_fields_composing(s, &item),
    )
        .hash(&mut revision);
    let revision = revision.finish();
    let flag = format!(
        "confirm:{}:{}:{revision:x}:{remember}",
        s.session,
        string(&item, "approval_id"),
    );
    let path = format!("{key}-revision-{revision:x}");
    let cancel_key = format!("{key}-cancel");
    if s.flags.contains(&flag) {
        let cancel = flag.clone();
        let finish = flag.clone();
        let confirm = format!("{key}-confirm");
        return row()
            .key(&path)
            .items_center()
            .gap(4.0)
            .child(
                approval_button(title, t, enabled)
                    .h(28.0)
                    .key(confirm)
                    .press_on_return()
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        if enabled && !tx.key_repeat() && s.flags.remove(&finish) {
                            approve_with_edit(s, tx, &session, &item, remember, edit.as_ref());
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
    let guard = crate::motion_hold::Guard::new(s, &key, &flag, &item).with_mail_edit(edit.clone());
    let keyboard_guard = guard.clone();
    let click_guard = guard.clone();
    let control = crate::motion_hold::control(s, t, title, hold_title, &guard);
    if !enabled {
        return row().key(path).child(control);
    }
    row().key(path).child(
        control
            .on_long_press(move |s: &mut State, _, tx: &mut Tx| {
                if crate::motion_hold::complete(s, &guard) {
                    s.flags.remove(&flag);
                    approve_with_edit(s, tx, &session, &item, remember, edit.as_ref());
                }
            })
            .long_press_delay(crate::motion_hold::DURATION)
            .on_key(move |s: &mut State, key, tx: &mut Tx| {
                if key.key == rune::Key::Enter
                    || matches!(&key.key, rune::Key::Text(text) if text == " ")
                {
                    if keyboard_guard.is_current(s) && !tx.key_repeat() {
                        crate::motion_hold::disarm(s);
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
                if click_guard.is_current(s) && !tx.key_repeat() {
                    crate::motion_hold::disarm(s);
                    s.flags.insert(arm.clone());
                    tx.focus(&cancel_key, true);
                }
            }),
    )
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

    let copy_key = format!("copies-{id}");
    // Long addresses in single-line editors can hide the destination domain.
    // Keep the full, wrapping address in the same disclosure as Cc and Bcc.
    let long_to = cur_to.chars().count() > 36;
    let show_copies = full_preview(item) || s.flags.contains(&copy_key);
    let disclosure = if long_to {
        Some("Recipients")
    } else {
        cc_label.as_deref()
    };

    let mut to_line = row()
        .key(format!("mail-to-heading-{id}"))
        .w_full()
        .items_center()
        .gap(8.0)
        .child(label("To", META, t.secondary).w(48.0).shrink_by(0.0))
        .child(
            row().grow(1.0).min_w(0.0).items_center().child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .px(9.0)
                    .py(2.0)
                    .radius(t.radius.pill)
                    .fill(t.well)
                    .child(mail_field(s, item, "to", &orig_to, META, t)),
            ),
        );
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
    let mut recipients = col()
        .key(format!("mail-recipients-{id}"))
        .w_full()
        .gap(4.0)
        .child(to_line);
    if show_copies {
        let mut addresses_panel = col()
            .key(format!("envelope-copies-{id}"))
            .w_full()
            .px(10.0)
            .py(6.0)
            .gap(6.0)
            .radius(t.radius.sm)
            .fill(t.fill);
        if long_to {
            addresses_panel = addresses_panel.child(
                row()
                    .key(format!("envelope-to-full-{id}"))
                    .w_full()
                    .gap(8.0)
                    .child(label("To", META, t.secondary).w(36.0).shrink_by(0.0))
                    .child(
                        label(cur_to, META, t.ink)
                            .grow(1.0)
                            .min_w(0.0)
                            .wrap_anywhere()
                            .selectable(true),
                    ),
            );
        }
        let mut has_copy_fields = false;
        for (name, key) in [("Cc", "cc"), ("Bcc", "bcc")] {
            let value = addresses(&item["args"][key]);
            if !value.is_empty() || (full_preview(item) && item["args"].get(key).is_some()) {
                has_copy_fields = true;
                addresses_panel = addresses_panel.child(
                    row()
                        .key(format!("envelope-{key}-full-{id}"))
                        .w_full()
                        .gap(8.0)
                        .child(label(name, META, t.secondary).w(36.0).shrink_by(0.0))
                        .child(
                            label(
                                if value.is_empty() {
                                    "None".to_owned()
                                } else {
                                    value
                                },
                                META,
                                t.ink,
                            )
                            .grow(1.0)
                            .min_w(0.0)
                            .wrap_anywhere()
                            .selectable(true),
                        ),
                );
            }
        }
        if long_to || has_copy_fields {
            recipients = recipients.child(addresses_panel);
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
                .key(format!("mail-subject-{id}"))
                .w_full()
                .items_center()
                .gap(8.0)
                .child(label("Subject", META, t.secondary).w(48.0).shrink_by(0.0))
                .child(mail_field(s, item, "subject", &orig_subject, ROW_TITLE, t).grow(1.0)),
        );
    let mut body_col = col()
        .key(format!("email-form-{id}"))
        .w_full()
        .px(if home { 8.0 } else { 10.0 })
        .py(if home { 6.0 } else { 8.0 })
        .gap(6.0)
        .child(envelope)
        .child(mail_field(
            s,
            item,
            "body",
            &orig_body,
            if embedded || home {
                TextStyle::new(14.0, 400.0).lh(18.0)
            } else {
                EMAIL_BODY
            },
            t,
        ));

    let locked = s.busy || s.approval_in_flight.is_some();
    let direct_edit = mail_edit(s, item);
    if let Some(effective) = direct_edit
        .as_ref()
        .and_then(|edit| effective_mail(item, edit))
    {
        body_col = mail_review_details(body_col, &effective, t);
    } else if !edited {
        body_col = mail_review_details(body_col, item, t);
    } else if !approval_fields_composing(s, item) {
        body_col = body_col.child(
            label(
                "Check the edited address or message before sending.",
                META,
                t.warn,
            )
            .key(format!("mail-invalid-{id}"))
            .wrap_anywhere(),
        );
    }
    if rev_open {
        let rev_txt = s.field(&rev_input_key).to_owned();
        let note_enabled =
            !edited && !locked && !rev_txt.is_empty() && !approval_fields_composing(s, item);
        let (s_rev, id_rev, r_key, r_open) = (
            s.session.clone(),
            id.to_owned(),
            rev_input_key.clone(),
            rev_open_key.clone(),
        );
        let button = approval_button("Send note", t, note_enabled)
            .key(format!("email-note-{id}"))
            .press_on_return();
        let button = if note_enabled {
            button.on_press(move |st: &mut State, tx: &mut Tx| {
                if st.busy || st.approval_in_flight.is_some() {
                    return;
                }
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
            })
        } else {
            button
        };
        body_col = body_col.child(
            row()
                .key(format!("email-note-row-{id}"))
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    input(s, rev_input_key.clone(), "Comment on this draft…", t)
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .single_line()
                        .disabled(locked),
                )
                .child(review_intent_button(
                    button,
                    &format!("mail-note-{id}"),
                    note_enabled,
                )),
        );
    }

    let (session_deny, id_deny) = (s.session.clone(), id.to_owned());
    let ro = rev_open_key;

    let footer = {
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
                ApprovalIntent {
                    remember: false,
                    edit: direct_edit.clone(),
                },
                t,
            )
        } else {
            directly_approve(
                s,
                item,
                send_key,
                title,
                title == "Send email",
                ApprovalIntent {
                    remember: false,
                    edit: direct_edit,
                },
                t,
            )
        };
        let defer_id = id.to_owned();
        let mut controls = row()
            .key(format!("email-actions-{id}"))
            .w_full()
            .flex_wrap()
            .gap(6.0)
            .items_center();
        if chat {
            controls = controls.child(
                catalog_ghost_icon(format!("email-more-{id}"), "More actions", "ellipsis", t)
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
                    catalog_ghost_icon(
                        format!("email-comment-{id}"),
                        "Comment",
                        "message-square",
                        t,
                    )
                    .press_on_return()
                    .disabled(locked)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        toggle_note(st, tx, &ro, &input_key);
                    }),
                )
                .child(
                    catalog_ghost_icon(format!("email-deny-{id}"), "Decline", "x", t)
                        .press_on_return()
                        .disabled(locked)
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
        if edited {
            let focus = if cur_body != orig_body {
                k_body.clone()
            } else if cur_sub != orig_subject {
                k_sub.clone()
            } else {
                k_to.clone()
            };
            controls = controls.child(
                catalog_ghost_icon(
                    format!("email-reset-{id}"),
                    "Reset draft edits",
                    "undo-2",
                    t,
                )
                .press_on_return()
                .disabled(locked)
                .on_press(move |st: &mut State, tx: &mut Tx| {
                    dispatch(
                        st,
                        tx,
                        ComponentAction::ResetDraft {
                            keys: vec![k_to.clone(), k_sub.clone(), k_body.clone()],
                        },
                    );
                    tx.focus(&focus, true);
                }),
            );
        }
        {
            controls = controls.child(space().key("email-action-spacer")).child(
                catalog_ghost_icon(format!("email-defer-{id}"), "Move to Later", "clock-3", t)
                    .press_on_return()
                    .disabled(locked)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        dispatch(
                            s,
                            tx,
                            ComponentAction::SnoozeItem {
                                item_id: format!("approval:{defer_id}"),
                            },
                        );
                    }),
            );
        }
        controls.child(send)
    };
    body_col = body_col.child(footer);

    let original_key = format!("original-{id}");
    let expanded = s.flags.contains(&original_key);
    let mut header = row()
        .key(format!("email-header-{id}"))
        .w_full()
        .px(10.0)
        .py(if embedded { 2.0 } else { 6.0 })
        .items_center()
        .gap(6.0);
    if !embedded {
        header = header
            .fill(t.tint_header)
            .child(catalog_icon("mail", t.icon.md, t.rose));
    }
    if header_label != "Mail" {
        let detail = header_label
            .strip_prefix("Mail · ")
            .unwrap_or(&header_label);
        header = header.child(
            label(detail, LABEL, t.secondary)
                .grow(1.0)
                .min_w(0.0)
                .truncate_fade()
                .help(detail.to_owned()),
        );
    } else {
        header = header.child(space());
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
        .max_w(400.0)
        .clip_rounded(t.radius.card);
    if !embedded || header_label != "Mail" || !messages.is_empty() {
        panel = panel.child(header);
    }
    if expanded {
        panel = panel.child(
            col()
                .key(format!("thread-{id}"))
                .w_full()
                .max_h(if t.short_viewport { 100.0 } else { 240.0 })
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_edge_fade(8.0)
                .px(if embedded { 4.0 } else { 14.0 })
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

    let locked = s.busy || s.approval_in_flight.is_some();
    let mut header = row()
        .key(format!("approval-heading-{id}"))
        .w_full()
        .gap(8.0)
        .items_center()
        .child(catalog_icon(
            "lock",
            t.icon.md,
            if require_preview { t.warn } else { t.secondary },
        ))
        .child(
            label(&heading, if home { ROW_TITLE } else { CARD_HEAD }, t.ink)
                .grow(1.0)
                .min_w(0.0)
                .wrap_anywhere(),
        );
    if let Some(reference) = item["reference"]
        .as_str()
        .and_then(source_name)
        .filter(|_| reviewable(item) || matches!(tool, "move_event" | "update_linear_issue"))
    {
        // Real task labels can also be used to identify the request in chat.
        // Keep them accessible but subordinate to the action title.
        header = header.child(
            label(format!("Task {reference}"), META, t.secondary)
                .max_w(112.0)
                .wrap_anywhere()
                .selectable(true)
                .help(format!("Approval reference: {reference}")),
        );
    }
    let mut body = col()
        .w_full()
        .padding(if home || tool.starts_with("workspace_") {
            10.0
        } else {
            12.0
        })
        .gap(if tool.starts_with("workspace_") {
            6.0
        } else {
            8.0
        })
        .child(header);

    let mut has_diff = false;
    let preview_rows = items(&item["preview"]["rows"]);
    if require_preview {
        body = body.child(hairline(t).key(format!("approval-divider-{id}")));
    } else if matches!(tool, "move_event" | "update_linear_issue") && !preview_rows.is_empty() {
        let mut grid = col()
            .key(format!("approval-diff-{id}"))
            .w_full()
            .gap(if home { 6.0 } else { 9.0 });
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
        let note_enabled = !locked && !rev_txt.is_empty() && !approval_fields_composing(s, item);
        let (s_rev, id_rev, r_key, r_open) = (
            s.session.clone(),
            id.to_owned(),
            rev_input_key.clone(),
            rev_open_key.clone(),
        );
        let button = approval_button("Send note", t, note_enabled).press_on_return();
        let button = if note_enabled {
            button.on_press(move |st: &mut State, tx: &mut Tx| {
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
            })
        } else {
            button
        };
        let mut drawer = col()
            .key(format!("approval-note-{id}"))
            .w_full()
            .gap(8.0)
            .pt(4.0)
            .child(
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
                        .w(0.0)
                        .min_w(0.0)
                        .grow(1.0)
                        .single_line()
                        .read_only(locked),
                    )
                    .child(review_intent_button(
                        button,
                        &format!("approval-note-{id}"),
                        note_enabled,
                    )),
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
                            .disabled(locked || !reviewable(item))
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
        confirmed_action(
            s,
            item,
            key,
            primary_lbl,
            "Hold to approve",
            ApprovalIntent {
                remember,
                edit: None,
            },
            t,
        )
    } else {
        directly_approve(
            s,
            item,
            key,
            primary_lbl,
            false,
            ApprovalIntent {
                remember,
                edit: None,
            },
            t,
        )
    };
    body = body.child(
        row()
            .key(format!("approval-actions-{id}"))
            .w_full()
            .pt(2.0)
            .gap(4.0)
            .items_center()
            .child(
                catalog_ghost_icon(
                    format!("approval-comment-{id}"),
                    "Comment",
                    "message-square",
                    t,
                )
                .press_on_return()
                .disabled(locked)
                .on_press(move |st: &mut State, tx: &mut Tx| {
                    toggle_note(st, tx, &ro, &rev_input_key);
                }),
            )
            .child(
                catalog_ghost_icon(
                    format!("approval-snooze-{id}"),
                    "Move to Later",
                    "clock-3",
                    t,
                )
                .press_on_return()
                .disabled(locked)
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
                catalog_ghost_icon(format!("approval-deny-{id}"), "Decline", "x", t)
                    .press_on_return()
                    .disabled(locked)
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
            )
            .child(space().key(format!("approval-action-spacer-{id}")))
            .child(approve),
    );
    card(t)
        .key(format!("approval-{id}"))
        .w_full()
        .clip_rounded(t.radius.card)
        .max_w(520.0)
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
            "field-html1-HTML formatting",
            "review-details-html1",
            "review-reason-html1",
            "draft-html1-body",
        ] {
            assert!(rt.find(key).is_some(), "{key}");
        }
        assert!(rt.find("field-html1-Exact message").is_none());
        assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
            node.label() == Some("Message") && node.value() == Some(html) && node.is_read_only()
        }));
    }

    #[test]
    fn production_full_preview_mail_does_not_repeat_exact_fields_or_push_footer_offscreen() {
        for (width, height) in [(720., 510.), (1120., 780.)] {
            for mode in ["light", "dark"] {
                let mut rt=crate::app().init(move || {
                    let mut s=State::default();
                    crate::chat::preview(&mut s);
                    s.docs.get_mut("settings").unwrap()["appearance"]=serde_json::json!({"theme":"studio","mode":mode});
                    s.snapshot.pending_approvals[0]["require_full_preview"]=serde_json::json!(true);
                    s.snapshot.pending_approvals[0]["review"]=serde_json::json!({"require_full_preview":true,"reason":"Review outgoing mail before sending."});
                    s
                }).headless_runtime((width,height),rune::Env::default());
                rt.set_system_reduced_motion(true);
                rt.frame(0.0);
                rt.settle_all();
                rt.frame(0.0);
                assert!(rt.find("review-reason-preview").is_some());
                assert!(rt.find("draft-preview-body").is_some());
                for name in ["To", "Subject", "Cc", "Bcc", "Exact message"] {
                    assert!(
                        rt.find(&format!("field-preview-{name}")).is_none(),
                        "duplicate {name}"
                    );
                }
                let [_, hy, _, hh] = rt.presented("email-header-preview").unwrap().0;
                let [_, by, _, bh] = rt.presented("draft-preview-body-viewport").unwrap().0;
                let [_, sy, _, sh] = rt.presented("email-send-preview").unwrap().0;
                let [_, cy, _, _] = rt.presented("draft-viewport").unwrap().0;
                assert!(
                    hy >= 0. && hy + hh < by && by + bh <= sy && sy + sh < cy,
                    "production card header/body/send must fit at {width}×{height}"
                );
                if let Ok(dir) = std::env::var("BUD_FULL_PREVIEW_PROOF_DIR") {
                    rt.set_viewport((width, height), 2.0);
                    let dims = (width as u32 * 2, height as u32 * 2);
                    let pixels = crate::cpu_frame(&mut rt, dims).unwrap();
                    rune::render::write_png(
                        &std::path::Path::new(&dir)
                            .join(format!("full-preview-mail-{mode}-{width}.png")),
                        dims.0,
                        dims.1,
                        &pixels,
                    )
                    .unwrap();
                }
            }
        }
    }

    #[test]
    fn full_preview_mail_keeps_authoritative_envelope_risk_and_effective_edits() {
        let recipient =
            "bartholomew.fitzgerald+international-research@northwind-industries.example.com";
        let item = json!({
            "approval_id":"production-mail","tool":"GMAIL_SEND_EMAIL",
            "args":{"recipient_email":recipient,"subject":"Original","body":"Original message",
                "cc":["copy@example.org"],"bcc":[],"user_id":"account@example.org","is_html":false},
            "review":{"risk":"high","require_full_preview":true,"reason":"Check recipient.","details":"Verify the correct account."}
        });
        let edit_item = item.clone();
        let mut rt = crate::app()
            .init(move || {
                let mut s = State::default();
                crate::questions::preview_chat(&mut s, "Mail review", "Review draft.");
                s.snapshot.pending_approvals = vec![item.clone()];
                s
            })
            .headless_runtime((1120., 780.), rune::Env::default());
        rt.frame(0.0);
        for key in [
            "envelope-to-full-production-mail",
            "envelope-cc-full-production-mail",
            "envelope-bcc-full-production-mail",
            "field-production-mail-Account",
            "field-production-mail-HTML formatting",
            "review-reason-production-mail",
            "review-details-production-mail",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        let a11y = rt.accessibility_tree();
        for value in [
            recipient,
            "copy@example.org",
            "None",
            "account@example.org",
            "No",
            "Check recipient.",
            "Verify the correct account.",
        ] {
            assert!(
                a11y.nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some(value) || node.value() == Some(value)),
                "missing exact {value}"
            );
        }
        rt.update(|s, _| {
            s.fields.insert(
                "draft-production-mail-to".into(),
                TextEdit::new("new@example.org"),
            );
            s.fields.insert(
                "draft-production-mail-subject".into(),
                TextEdit::new("Final"),
            );
            s.fields.insert(
                "draft-production-mail-body".into(),
                TextEdit::new("Exact owner revision"),
            );
        });
        rt.frame(0.0);
        let edit = mail_edit(&rt.state, &edit_item).unwrap();
        let effective = effective_mail(&edit_item, &edit).unwrap();
        assert_eq!(effective["args"]["recipient_email"], "new@example.org");
        assert_eq!(effective["args"]["subject"], "Final");
        assert_eq!(effective["args"]["body"], "Exact owner revision");
        for unchanged in ["cc", "bcc", "user_id", "is_html"] {
            assert_eq!(effective["args"][unchanged], edit_item["args"][unchanged]);
        }
        assert!(can_approve_with_edit(&rt.state, &edit_item, Some(&edit)));
        for key in [
            "envelope-cc-full-production-mail",
            "envelope-bcc-full-production-mail",
            "field-production-mail-Account",
            "field-production-mail-HTML formatting",
            "review-reason-production-mail",
        ] {
            assert!(rt.find(key).is_some(), "lost after editing: {key}");
        }
        for name in ["To", "Cc", "Bcc", "Subject", "Exact message"] {
            assert!(
                rt.find(&format!("field-production-mail-{name}")).is_none(),
                "duplicate {name}"
            );
        }
        let reply = json!({"approval_id":"thread-proof","tool":"GMAIL_REPLY_TO_THREAD",
            "args":{"thread_id":"thread-123","body":"Reply body","user_id":"account@example.org","is_html":false},
            "review":{"require_full_preview":true}});
        rt.update(|s, _| s.snapshot.pending_approvals = vec![reply.clone()]);
        rt.frame(0.0);
        assert!(rt.find("field-thread-proof-Thread").is_some());
        assert!(rt.find("field-thread-proof-Account").is_some());
        assert!(rt.find("field-thread-proof-Exact message").is_none());
        assert!(
            editable_mail_arg(&reply, "to").is_none()
                && editable_mail_arg(&reply, "subject").is_none()
        );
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
            // Edit the actual pending body without creating a new model prompt.
            rt.update(|s, _| {
                s.fields.insert(
                    "draft-mail-proof-body".into(),
                    TextEdit::new("Owner's exact final words."),
                );
            });
            rt.frame(0.0);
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
            assert_eq!(payload["email_edit"]["body"], "Owner's exact final words.");
            assert_eq!(
                payload["email_edit"]["original_args"]["body"],
                "Revised draft."
            );
            assert!(payload["email_edit"].get("to").is_none());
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
    fn high_risk_confirmation_cannot_reappear_after_editing_back_to_original() {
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
            .headless_runtime((900., 680.), Env::default());
        rt.frame(0.0);
        rt.click("email-send-mail-proof");
        assert!(rt.find("email-send-mail-proof-confirm").is_some());
        rt.click("draft-mail-proof-body");
        rt.key(rune::KeyEvent {
            key: rune::Key::Text("!".into()),
            mods: Default::default(),
        });
        rt.frame(0.0);
        assert!(rt.find("email-send-mail-proof-confirm").is_none());
        assert!(
            !rt.state
                .flags
                .iter()
                .any(|flag| flag.starts_with("confirm:"))
        );
        rt.key(rune::KeyEvent {
            key: rune::Key::Backspace,
            mods: Default::default(),
        });
        rt.frame(0.0);
        assert_eq!(rt.state.field("draft-mail-proof-body"), "Original draft.");
        assert!(rt.find("email-send-mail-proof-confirm").is_none());
        assert!(!rt.state.busy);
        rt.click("email-send-mail-proof");
        assert!(rt.find("email-send-mail-proof-confirm").is_some());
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
    fn email_draft_edit_preserves_send_and_reset_restores_original() {
        let mut state = State::default();
        crate::home::preview(&mut state);
        state.page = Page::Chat;
        state.snapshot.pending_approvals = vec![json!({
            "approval_id": "mail1",
            "tool": "send_email",
            "args": {"to":["priya@northwind.com"], "subject":"Northwind check-in", "body":"Hi Priya, Friday works."},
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
        assert!(rt.find("email-send-plane").is_some());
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
        assert!(rt.find("email-revise-mail1").is_none());
        assert!(rt.find("email-reset-mail1").is_some());
        assert!(rt.find("email-send-mail1").is_some());
        let original = &rt.state.snapshot.pending_approvals[0];
        let change = mail_edit(&rt.state, original).unwrap();
        assert_eq!(change["original_args"], original["args"]);
        assert_eq!(change["subject"], rt.state.field("draft-mail1-subject"));
        assert!(can_approve_with_edit(&rt.state, original, Some(&change)));
        assert!(!can_approve(&rt.state, original));

        rt.click("email-reset-mail1");
        rt.frame(0.0);
        assert_eq!(rt.presented_focus_key(), Some("draft-mail1-subject"));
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
        let ([x, y, w, _], _) = rt.presented("draft-email-jordan-to").unwrap();
        let ([copy_x, copy_y, copy_w, copy_h], _) = rt.presented("Recipients").unwrap();
        let ([card_x, _, card_w, _], _) = rt.presented("approval-email-jordan").unwrap();
        assert!(
            w >= 80.0 && x + w <= copy_x && (copy_y - y).abs() <= copy_h,
            "inline recipient editor must remain beside, and never overlap, its copy disclosure at {width}pt"
        );
        assert!(x >= card_x && x + w <= card_x + card_w);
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

#[cfg(test)]
#[test]
fn mail_form_uses_aligned_fields_and_keeps_long_body_bounded() {
    use serde_json::json;
    for (width, height) in [(720., 510.), (1120., 780.)] {
        for theme in ["studio", "paper", "stone"] {
            for mode in ["light", "dark"] {
                let mut rt = crate::app()
                    .init(move || {
                        let mut s = State::default();
                        crate::chat::preview_review(&mut s, "awaiting-approval");
                        s.docs.get_mut("settings").unwrap()["appearance"] =
                            json!({"theme": theme, "mode": mode});
                        s.snapshot.pending_approvals[0]["args"]["body"] = json!(format!(
                            "Hi Aleksandra, 東京研究チーム\n\n{}\n\nBest, Alex",
                            "Review the quarterly handoff and https://example.com/projects/quarterly-launch/readiness-review?filter=unresolved-items.\n".repeat(20)
                        ));
                        s
                    })
                    .headless_runtime((width, height), rune::Env::default());
                rt.set_system_reduced_motion(true);
                rt.frame(0.0);
                let [x, y, w, h] = rt.presented("draft-fixture-send-to").unwrap().0;
                let [sx, sy, sw, sh] = rt.presented("draft-fixture-send-subject").unwrap().0;
                let [bx, by, bw, bh] = rt.presented("draft-fixture-send-body-viewport").unwrap().0;
                assert!(
                    (x - sx - 9.).abs() < 1.0 && (sx - bx - 56.).abs() < 1.0,
                    "{theme}/{mode}: envelope labels and fields must align (to={x}, subject={sx}, body={bx})"
                );
                let cap = if height < 600. { 132. } else { 264. };
                assert!(h >= 22. && sh >= 22. && (36. ..=cap).contains(&bh));
                assert!(sy >= y + h && by >= sy + sh + 8.);
                assert!(x > 0. && x + w < width && sx + sw <= bx + bw + 1.);
                let viewport = "draft-fixture-send-body-viewport";
                rt.update(|_, tx| tx.scroll_into_view(viewport));
                rt.frame(0.0);
                rt.settle_all();
                rt.frame(0.0);
                let [bx, by, bw, bh] = rt.presented(viewport).unwrap().0;
                assert_eq!(
                    rt.scroll_at_bottom(viewport),
                    Some(false),
                    "long draft starts at the top"
                );
                rt.wheel(bx + bw / 2., by + bh / 2., -20_000.);
                rt.frame(0.1);
                rt.settle_all();
                rt.frame(0.0);
                assert_eq!(
                    rt.scroll_at_bottom(viewport),
                    Some(true),
                    "full message remains reachable"
                );
                let send = "email-send-fixture-send";
                rt.update(|_, tx| tx.scroll_into_view(send));
                rt.frame(0.0);
                rt.settle_all();
                rt.frame(0.0);
                let [x, y, w, h] = rt.presented(send).unwrap().0;
                assert!(x >= 0. && x + w <= width && y >= 0. && y + h <= height);
                assert!(rt.find("email-send-plane").is_some());
                assert!(!rt.state.busy && !rt.state.sending);
            }
        }
    }
}

#[cfg(test)]
#[test]
fn bound_mail_fields_and_in_flight_edits_are_selectable_but_read_only() {
    use serde_json::json;
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            crate::home::preview(&mut s);
            s.page = Page::Chat;
            s.snapshot.pending_approvals = vec![json!({
                "approval_id":"bound", "tool":"GMAIL_REPLY_TO_THREAD",
                "args":{"thread_id":"thread-local", "to":"alex@example.test", "subject":"Original", "body":"Reply"},
                "preview":{"source":"gmail", "messages":[{"sender":"alex@example.test", "body_text":"Original message"}]}
            })];
            s
        })
        .headless_runtime((1120., 780.), rune::Env::default());
    rt.frame(0.0);
    let read_only = |rt: &rune::Runtime<State>, field: &str, value: &str, expected: bool| {
        assert!(
            rt.accessibility_tree().nodes.iter().any(|(_, node)| {
                node.label() == Some(field)
                    && node.value() == Some(value)
                    && node.is_read_only() == expected
            }),
            "{field}: expected read-only={expected}"
        );
    };
    read_only(&rt, "To", "alex@example.test", true);
    read_only(&rt, "Subject", "Original", true);
    read_only(&rt, "Message", "Reply", false);
    rt.click("draft-bound-to");
    rt.key(rune::KeyEvent {
        key: rune::Key::Text("!".into()),
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert!(
        !rt.state
            .fields
            .get("draft-bound-to")
            .is_some_and(|edit| edit.text != "alex@example.test")
    );
    rt.update(|s, _| {
        s.approval_in_flight = Some(("bound".into(), true));
    });
    rt.frame(0.0);
    read_only(&rt, "Message", "Reply", true);
    rt.click("draft-bound-body");
    rt.key(rune::KeyEvent {
        key: rune::Key::Text("!".into()),
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert!(
        !rt.state
            .fields
            .get("draft-bound-body")
            .is_some_and(|edit| edit.text != "Reply")
    );
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| { node.label() == Some("Send email") && node.is_disabled() })
    );
    rt.update(|s, _| {
        // A failed decision has not consumed the request and permits retries.
        s.approval_in_flight = None;
        s.error = Some("Couldn’t send the request. Try again.".into());
    });
    rt.frame(0.0);
    read_only(&rt, "Message", "Reply", false);
    rt.click("draft-bound-body");
    rt.key(rune::KeyEvent {
        key: rune::Key::End,
        mods: Default::default(),
    });
    rt.key(rune::KeyEvent {
        key: rune::Key::Text("!".into()),
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert_eq!(rt.state.field("draft-bound-body"), "Reply!");
    assert!(rt.find("email-reset-bound").is_some());
    assert!(!rt.state.busy && !rt.state.sending);
}

#[cfg(test)]
#[test]
fn email_copy_labels_and_secondary_actions_remain_exact_and_available() {
    use serde_json::json;
    let mut s = State::default();
    crate::chat::preview_review(&mut s, "awaiting-approval");
    let mail = &mut s.snapshot.pending_approvals[0];
    mail["args"]["cc"] = json!(["cc@example.test"]);
    assert_eq!(email_origin(mail).4.as_deref(), Some("Cc (1)"));
    mail["args"]["bcc"] = json!(["one@example.test", "two@example.test"]);
    assert_eq!(email_origin(mail).4.as_deref(), Some("Cc, Bcc (3)"));
    mail["args"].as_object_mut().unwrap().remove("cc");
    assert_eq!(email_origin(mail).4.as_deref(), Some("Bcc (2)"));
    let mut rt = crate::app()
        .init(move || s)
        .headless_runtime((1120., 780.), rune::Env::default());
    rt.frame(0.0);
    assert!(rt.find("email-defer-fixture-send").is_some());
    rt.click("email-more-fixture-send");
    rt.frame(0.0);
    assert!(rt.find("email-defer-fixture-send").is_some());
    assert!(rt.find("email-comment-fixture-send").is_some());
    assert!(rt.find("email-deny-fixture-send").is_some());
    rt.click("Bcc (2)");
    rt.frame(0.0);
    assert!(rt.find("envelope-copies-fixture-send").is_some());
    assert!(!rt.state.busy && !rt.state.sending);
}

#[cfg(test)]
#[test]
fn collapsed_review_describes_edited_destination_not_original_title() {
    let mut rt = crate::app()
        .init(|| {
            let mut s = State::default();
            crate::chat::preview_review(&mut s, "awaiting-approval");
            s.fields.insert(
                "draft-fixture-send-to".into(),
                TextEdit::new("owner-edited@example.test"),
            );
            s
        })
        .headless_runtime((1120., 780.), rune::Env::default());
    rt.frame(0.0);
    rt.click("review-row-fixture-send");
    rt.frame(0.0);
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| { node.label() == Some("Send email, owner-edited@example.test") })
    );
    assert!(rt.find("email-send-fixture-send").is_none());
    rt.update(|s, _| {
        s.fields.insert(
            "draft-fixture-send-to".into(),
            TextEdit::new("not-an-address"),
        );
    });
    rt.frame(0.0);
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| { node.label() == Some("Send email, Check edits") })
    );
    rt.click("review-row-fixture-send");
    rt.frame(0.0);
    assert!(rt.find("mail-invalid-fixture-send").is_some());
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| { node.label() == Some("Send email") && node.is_disabled() })
    );
    assert!(!rt.state.busy && !rt.state.sending);
}

#[cfg(test)]
#[test]
fn file_review_shows_destination_before_bounded_exact_payload_and_keeps_decision_reachable() {
    for (width, height) in [(720., 510.), (1120., 780.)] {
        for mode in ["light", "dark"] {
            let content = "Draft for approval.\n";
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    crate::questions::preview_chat(&mut s, "Review file", "Create report.md.");
                    s.docs.get_mut("settings").unwrap()["appearance"] =
                        serde_json::json!({"theme":"studio","mode":mode});
                    s.snapshot.pending_approvals = vec![serde_json::json!({
                        "approval_id":"file-proof","tool":"workspace_create","reference":"1-A",
                        "title":"Create workspace file",
                        "args":{"path":"report.md","content":content},
                        "review":{"require_full_preview":true}
                    })];
                    s
                })
                .headless_runtime((width, height), rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(0.0);
            let [_, path_y, _, path_h] = rt.presented("field-file-proof-Workspace file").unwrap().0;
            let [_, body_y, _, body_h] = rt.presented("file-content-file-proof").unwrap().0;
            let [approve_x, approve_y, approve_w, approve_h] =
                rt.presented("approval-ok-file-proof").unwrap().0;
            let [deny_x, _, _, _] = rt.presented("approval-deny-file-proof").unwrap().0;
            assert!(path_y >= 0. && path_y + path_h <= body_y);
            assert!(body_y + body_h <= approve_y && approve_y + approve_h < height);
            assert!(deny_x < approve_x && approve_x + approve_w <= width);
            assert_eq!(
                rt.state.snapshot.pending_approvals[0]["args"]["content"],
                content
            );
            if let Ok(dir) = std::env::var("BUD_REVIEW_PROOF_DIR") {
                let size = (width as u32 * 2, height as u32 * 2);
                rt.set_viewport((width, height), 2.0);
                let pixels = crate::cpu_frame(&mut rt, size).unwrap();
                rune::render::write_png(
                    &std::path::Path::new(&dir).join(format!("file-{mode}-{width}.png")),
                    size.0,
                    size.1,
                    &pixels,
                )
                .unwrap();
            }
            let long =
                "A line of exact content with a URL https://example.invalid/path.\n".repeat(30);
            rt.update(|s, _| {
                s.snapshot.pending_approvals[0]["args"]["content"] = serde_json::json!(long)
            });
            rt.frame(0.0);
            rt.update(|_, tx| tx.scroll_into_view("file-content-file-proof"));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(0.0);
            let [x, y, w, h] = rt.presented("file-content-file-proof").unwrap().0;
            assert!(h <= if height < 600. { 128. } else { 240. });
            assert_eq!(rt.scroll_at_bottom("file-content-file-proof"), Some(false));
            rt.wheel(x + w / 2., y + h / 2., -20_000.);
            rt.frame(0.1);
            rt.settle_all();
            rt.frame(0.0);
            assert_eq!(rt.scroll_at_bottom("file-content-file-proof"), Some(true));
            assert_eq!(
                rt.state.snapshot.pending_approvals[0]["args"]["content"],
                long
            );
        }
    }
}

#[cfg(test)]
#[test]
fn standalone_mail_header_body_and_send_fit_in_short_window() {
    for mode in ["light", "dark"] {
        let mut rt = crate::app()
            .init(move || {
                let mut s = State::default();
                crate::chat::preview(&mut s);
                s.docs.get_mut("settings").unwrap()["appearance"] =
                    serde_json::json!({"mode":mode,"theme":"studio"});
                s
            })
            .headless_runtime((720., 510.), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        let [_, hy, _, hh] = rt
            .presented("email-header-preview")
            .expect("standalone mail header visible")
            .0;
        let [_, by, _, bh] = rt.presented("draft-preview-body-viewport").unwrap().0;
        let [_, sy, _, sh] = rt.presented("email-send-preview").unwrap().0;
        let [_, cy, _, _] = rt.presented("draft-viewport").unwrap().0;
        assert!(
            hy >= 0.0 && hy + hh < by && by + bh <= sy && sy + sh < cy,
            "header, exact-body viewport, send and composer must fit simultaneously (header={hy}, body={by}/{bh}, send={sy}/{sh}, composer={cy})"
        );
    }
}

#[cfg(test)]
#[test]
fn exact_mail_waits_for_native_ime_commit_for_each_editable_field() {
    use std::io::Write;
    use std::net::TcpListener;
    for (field, committed) in [("to", "x"), ("subject", " updated"), ("body", " updated")] {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let tokio = tokio::runtime::Runtime::new().unwrap();
        let _guard = tokio.enter();
        let app = crate::app();
        let handle = app.handle();
        let api = crate::api::Api::approval_fixture(listener.local_addr().unwrap());
        let item = serde_json::json!({"approval_id":"ime-mail","tool":"send_email","args":{"to":["recipient@example.test"],"subject":"Draft","body":"Original body."}});
        let original = match field {
            "to" => "recipient@example.test",
            "subject" => "Draft",
            _ => "Original body.",
        };
        let mut rt = app
            .init(move || {
                let mut s = State::with_handle(handle);
                crate::chat::preview_empty(&mut s);
                s.api = Some(api);
                s.snapshot.pending_approvals = vec![item];
                s
            })
            .headless_runtime((1120., 780.), rune::Env::default());
        rt.frame(0.0);
        let key = format!("draft-ime-mail-{field}");
        let focus_end = |rt: &mut rune::Runtime<State>| {
            rt.update(|_, tx| tx.focus(key.clone(), true));
            rt.frame(0.0);
            rt.key(rune::KeyEvent {
                key: rune::Key::End,
                mods: Default::default(),
            });
            rt.frame(0.0);
        };
        focus_end(&mut rt);
        rt.ime(rune::Ime::Preedit("candidate".into(), None, Vec::new()));
        rt.frame(0.0);
        assert!(
            rt.state.fields[&key].is_composing(),
            "native field is composing"
        );
        assert_eq!(rt.state.fields[&key].text, original);
        assert!(!can_approve(
            &rt.state,
            &rt.state.snapshot.pending_approvals[0]
        ));
        assert!(mail_edit(&rt.state, &rt.state.snapshot.pending_approvals[0]).is_none());
        assert!(
            rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some("Send email") && node.is_disabled())
        );
        // Direct invocation of the approval dispatch cannot bypass the UI guard either.
        rt.update(|s,tx| {
            dispatch(s,tx,ComponentAction::ApproveAction {
                session:s.session.clone(),approval_id:"ime-mail".into(),remember:false
            });
            dispatch(s,tx,ComponentAction::ApproveEditedMail {
                session:s.session.clone(),approval_id:"ime-mail".into(),
                edit:serde_json::json!({"body":"should not send","original_args":s.snapshot.pending_approvals[0]["args"]})
            });
        });
        assert!(!rt.state.busy);
        assert!(rt.state.approval_in_flight.is_none());
        // Click while the candidate is still active, not after Enter commits it.
        let [x, y, w, h] = rt.presented("email-send-ime-mail").unwrap().0;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.0);
        assert!(
            !rt.state.busy,
            "pointer released pending IME must not dispatch"
        );
        // Start an independent keyboard attempt: some IMEs commit on focus loss.
        rt.update(|s, _| {
            s.fields.insert(key.clone(), TextEdit::new(original));
        });
        focus_end(&mut rt);
        rt.ime(rune::Ime::Preedit("candidate".into(), None, Vec::new()));
        rt.frame(0.0);
        assert!(rt.state.field_is_composing(&key));
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.0);
        assert!(
            !rt.state.busy,
            "the candidate's Enter must not submit an email"
        );
        rt.update(|s, _| {
            s.fields.insert(key.clone(), TextEdit::new(original));
        });
        focus_end(&mut rt);
        // Canceling a candidate retains the exact original value and permits review.
        rt.ime(rune::Ime::Preedit("candidate".into(), None, Vec::new()));
        rt.ime(rune::Ime::Preedit(String::new(), None, Vec::new()));
        rt.frame(0.0);
        assert!(!rt.state.fields[&key].is_composing());
        assert_eq!(rt.state.fields[&key].text, original);
        assert!(can_approve(
            &rt.state,
            &rt.state.snapshot.pending_approvals[0]
        ));
        // Now commit real owner text and send the exact edited request to a local test listener.
        rt.ime(rune::Ime::Preedit(committed.into(), None, Vec::new()));
        rt.ime(rune::Ime::Commit(committed.into()));
        rt.frame(0.0);
        let exact = format!("{original}{committed}");
        assert_eq!(rt.state.fields[&key].text, exact);
        let item = &rt.state.snapshot.pending_approvals[0];
        let edit = mail_edit(&rt.state, item).unwrap();
        assert!(can_approve_with_edit(&rt.state, item, Some(&edit)));
        assert_eq!(edit[field], exact);
        rt.click("email-send-ime-mail");
        assert!(rt.state.busy);
        let (mut conn, payload) = crate::actions::take_test_post(
            &listener,
            "POST /sessions/empty-conversation/approvals/ime-mail HTTP/1.1",
        );
        assert_eq!(payload["approved"], true);
        assert_eq!(payload["email_edit"][field], exact);
        assert_eq!(
            payload["email_edit"]["original_args"]["body"],
            "Original body."
        );
        conn.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Length: 16\r\nConnection: close\r\n\r\n{\"applied\":true}",
        )
        .unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[cfg(test)]
#[test]
fn heightened_email_confirmation_cannot_arm_while_native_ime_is_composing() {
    let mut rt=crate::app().init(|| {
        let mut s=State::default();
        crate::chat::preview_empty(&mut s);
        s.snapshot.pending_approvals=vec![serde_json::json!({
            "approval_id":"ime-high","tool":"send_email","review":{"risk":"high","concern":"exfiltration"},
            "args":{"to":["recipient@example.test"],"subject":"Draft","body":"Original body."}
        })];
        s
    }).headless_runtime((1120.,780.),rune::Env::default());
    rt.frame(0.0);
    rt.click("email-send-ime-high");
    assert!(rt.find("email-send-ime-high-confirm").is_some());
    rt.click("draft-ime-high-body");
    rt.ime(rune::Ime::Preedit("candidate".into(), None, Vec::new()));
    rt.frame(0.0);
    assert!(rt.state.field_is_composing("draft-ime-high-body"));
    assert!(rt.find("email-send-ime-high-confirm").is_none());
    let [x, y, w, h] = rt.presented("email-send-ime-high").unwrap().0;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.frame(0.7);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.0);
    assert!(rt.find("email-send-ime-high-confirm").is_none());
    assert!(rt.state.approval_in_flight.is_none());
    assert!(
        rt.state.error.is_none(),
        "disabled hold must not attempt approval"
    );
}

#[cfg(test)]
#[test]
fn email_note_cannot_submit_on_pointer_blur_during_native_ime_preedit() {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let _guard = tokio.enter();
    let app = crate::app();
    let handle = app.handle();
    let api = crate::api::Api::approval_fixture(listener.local_addr().unwrap());
    let mut rt=app.init(move || {
        let mut s=State::with_handle(handle);
        s.api=Some(api);
        crate::chat::preview_empty(&mut s);
        s.snapshot.pending_approvals=vec![serde_json::json!({
            "approval_id":"ime-note","tool":"send_email","args":{"to":["recipient@example.test"],"subject":"Draft","body":"Original body."}
        })];
        s.flags.insert("revise-open-ime-note".into());
        s.fields.insert("revise-ime-note".into(),TextEdit::new("Please adjust the subject"));
        s
    }).headless_runtime((1120.,780.),rune::Env::default());
    rt.frame(0.0);
    rt.click("revise-ime-note");
    rt.ime(rune::Ime::Preedit("candidate".into(), None, Vec::new()));
    rt.frame(0.0);
    assert!(rt.state.field_is_composing("revise-ime-note"));
    assert!(
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Send note") && node.is_disabled())
    );
    let [x, y, w, h] = rt.presented("email-note-ime-note").unwrap().0;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.frame(0.0);
    if rt.state.field_is_composing("revise-ime-note") {
        rt.ime(rune::Ime::Commit(" committed".into()));
        rt.frame(0.0);
    }
    assert!(!rt.state.field_is_composing("revise-ime-note"));
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.0);
    assert!(
        !rt.state.busy,
        "disabled Send note must not dispatch an earlier draft after preedit blur"
    );
}

#[cfg(test)]
#[path = "card_qa.rs"]
mod card_qa;
