use std::collections::HashSet;

use serde::Deserialize;
use serde_json::Value;

pub const SCHEMA_VERSION: u8 = 2;
pub const MAX_DEPTH: usize = 4;
pub const MAX_NODES: usize = 64;
pub const MAX_CHILDREN: usize = 24;
pub const MAX_ROWS: usize = 100;
pub const MAX_SERIES: usize = 12;
pub const MAX_COLS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleState {
    Preparing,
    #[default]
    #[serde(alias = "active")]
    Working,
    #[serde(alias = "needs_you")]
    AwaitingInput,
    AwaitingApproval,
    #[serde(alias = "done")]
    Completed,
    Interrupted,
    Failed,
    Cancelled,
}

impl LifecycleState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preparing => "preparing",
            Self::Working => "working",
            Self::AwaitingInput => "awaiting_input",
            Self::AwaitingApproval => "awaiting_approval",
            Self::Completed => "completed",
            Self::Interrupted => "interrupted",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn label(self) -> &'static str {
        crate::theme::Theme::lifecycle_label(self.as_str())
    }
}

#[derive(Deserialize)]
pub struct ChoiceOption {
    pub id: String,
    pub label: String,
    pub subtitle: Option<String>,
    pub detail: Option<String>,
    #[serde(default)]
    pub selected: bool,
    #[serde(default)]
    pub disabled: bool,
}

#[derive(Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    #[serde(default = "default_file_kind")]
    pub entry_kind: String,
    pub size_label: Option<String>,
    pub modified_label: Option<String>,
    pub excerpt: Option<String>,
}

fn default_file_kind() -> String {
    "file".to_owned()
}

#[derive(Deserialize)]
pub struct EventEntry {
    pub title: String,
    pub date_month: String,
    pub date_day: String,
    pub time_range: String,
    pub location: Option<String>,
    #[serde(default)]
    pub attendees: Vec<String>,
    #[serde(default = "default_event_status")]
    pub status: String,
    pub summary: Option<String>,
}

fn default_event_status() -> String {
    "confirmed".to_owned()
}

#[derive(Deserialize)]
pub struct PhotoEntry {
    pub title: String,
    pub path: String,
    pub caption: Option<String>,
    pub metadata: Option<String>,
    #[serde(default)]
    pub selected: bool,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UiNode {
    Stack {
        direction: Option<String>,
        gap: Option<String>,
        children: Vec<UiNode>,
    },
    Card {
        title: Option<String>,
        subtitle: Option<String>,
        tone: Option<String>,
        #[serde(default)]
        shader_backdrop: bool,
        #[serde(default)]
        children: Vec<UiNode>,
    },
    Badge {
        label: String,
        tone: Option<String>,
    },
    Metric {
        label: String,
        value: String,
        delta: Option<String>,
        tone: Option<String>,
    },
    Breakdown {
        title: Option<String>,
        unit: Option<String>,
        items: Vec<SeriesPoint>,
    },
    Table {
        columns: Vec<String>,
        #[serde(default)]
        rows: Vec<Vec<String>>,
        caption: Option<String>,
    },
    BarChart {
        title: Option<String>,
        unit: Option<String>,
        bars: Vec<SeriesPoint>,
        #[serde(default)]
        sparkline: bool,
    },
    Diff {
        reference: Option<String>,
        rows: Vec<DiffRow>,
        note: Option<String>,
    },
    Markdown {
        body: String,
    },
    Artifact {
        title: String,
        path: String,
        kind_label: Option<String>,
        excerpt: Option<String>,
        language: Option<String>,
    },
    ChoiceList {
        title: Option<String>,
        selection_mode: Option<String>,
        #[serde(default)]
        allow_skip: bool,
        submit_label: Option<String>,
        options: Vec<ChoiceOption>,
    },
    FileList {
        title: Option<String>,
        #[serde(default)]
        items: Vec<FileEntry>,
    },
    EventList {
        title: Option<String>,
        #[serde(default)]
        items: Vec<EventEntry>,
    },
    PhotoCollection {
        title: Option<String>,
        layout: Option<String>,
        #[serde(default)]
        items: Vec<PhotoEntry>,
    },
    StatusNotice {
        state: LifecycleState,
        title: String,
        detail: Option<String>,
        progress: Option<f64>,
        #[serde(default)]
        recoverable: bool,
        retry_prompt: Option<String>,
    },
    Receipt {
        label: String,
        decision: String,
        status: String,
        decided_at: Option<String>,
        detail: Option<String>,
        reversible_grant_tool: Option<String>,
    },
}

fn default_schema_version() -> u8 {
    SCHEMA_VERSION
}

fn default_revision() -> u32 {
    1
}

#[derive(Deserialize)]
pub struct SurfaceSpec {
    #[serde(default = "default_schema_version")]
    pub schema_version: u8,
    pub surface_id: String,
    pub surface: Option<String>,
    pub title: String,
    #[serde(default)]
    pub status: LifecycleState,
    pub task_id: Option<i64>,
    pub approval_id: Option<String>,
    pub summary: Option<String>,
    pub error: Option<String>,
    pub progress: Option<f64>,
    pub updated_at: Option<String>,
    #[serde(default = "default_revision")]
    pub revision: u32,
    pub root: UiNode,
}

#[derive(Deserialize)]
pub struct SeriesPoint {
    pub label: String,
    pub value: f64,
    pub tone: Option<String>,
}

#[derive(Deserialize)]
pub struct DiffRow {
    pub label: String,
    pub before: String,
    pub after: String,
}

pub fn bounded(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max
}

pub fn opt_bounded(text: &Option<String>, max: usize) -> bool {
    text.as_deref().is_none_or(|v| bounded(v, max))
}

pub fn valid_id(id: &str, max: usize) -> bool {
    (1..=max).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn safe_rel_path(path: &str) -> bool {
    let p = path.trim();
    !p.is_empty()
        && p.len() <= 260
        && !p.starts_with('/')
        && !p.contains(['\\', '\0'])
        && !p.contains("://")
        && !p.chars().any(|c| c < ' ')
        && p.split('/')
            .all(|seg| !seg.is_empty() && seg != ".." && !seg.starts_with('.'))
}

fn valid_series(
    title: &Option<String>,
    unit: &Option<String>,
    pts: &[SeriesPoint],
    max_lbl: usize,
    non_neg: bool,
) -> bool {
    opt_bounded(title, 120)
        && opt_bounded(unit, 24)
        && (1..=MAX_SERIES).contains(&pts.len())
        && pts.iter().all(|p| {
            bounded(&p.label, max_lbl) && p.value.is_finite() && (!non_neg || p.value >= 0.0)
        })
}

pub fn validate_surface(raw: &Value) -> Option<SurfaceSpec> {
    let spec: SurfaceSpec = serde_json::from_value(raw.clone()).ok()?;
    if !matches!(spec.schema_version, 1 | 2)
        || !valid_id(&spec.surface_id, 64)
        || !matches!(
            spec.surface.as_deref(),
            None | Some("chat" | "home" | "both")
        )
        || !bounded(&spec.title, 120)
        || !spec
            .approval_id
            .as_deref()
            .is_none_or(|id| valid_id(id, 128))
        || !opt_bounded(&spec.summary, 240)
        || !opt_bounded(&spec.error, 400)
        || !opt_bounded(&spec.updated_at, 64)
        || !spec
            .progress
            .is_none_or(|p| p.is_finite() && (0.0..=1.0).contains(&p))
    {
        return None;
    }

    let mut stack = vec![(&spec.root, 1usize)];
    let mut count = 0usize;
    while let Some((node, depth)) = stack.pop() {
        count += 1;
        if depth > MAX_DEPTH || count > MAX_NODES {
            return None;
        }
        let ok = match node {
            UiNode::Stack {
                direction,
                gap,
                children,
            } => {
                stack.extend(children.iter().map(|c| (c, depth + 1)));
                matches!(direction.as_deref(), None | Some("vertical" | "horizontal"))
                    && matches!(gap.as_deref(), None | Some("sm" | "md" | "lg"))
                    && (1..=MAX_CHILDREN).contains(&children.len())
            }
            UiNode::Card {
                title,
                subtitle,
                tone,
                children,
                ..
            } => {
                stack.extend(children.iter().map(|c| (c, depth + 1)));
                matches!(
                    tone.as_deref(),
                    None | Some("default" | "subtle" | "accent")
                ) && opt_bounded(title, 120)
                    && opt_bounded(subtitle, 240)
                    && children.len() <= MAX_CHILDREN
            }
            UiNode::Badge { label, .. } => bounded(label, 48),
            UiNode::Metric {
                label,
                value,
                delta,
                ..
            } => bounded(label, 64) && bounded(value, 64) && opt_bounded(delta, 40),
            UiNode::Breakdown { title, unit, items } => valid_series(title, unit, items, 64, true),
            UiNode::Table {
                columns,
                rows,
                caption,
            } => {
                (1..=MAX_COLS).contains(&columns.len())
                    && columns.iter().all(|c| bounded(c, 80))
                    && rows.len() <= MAX_ROWS
                    && opt_bounded(caption, 200)
                    && rows.iter().all(|r| {
                        r.len() == columns.len() && r.iter().all(|c| c.chars().count() <= 240)
                    })
            }
            UiNode::BarChart {
                title, unit, bars, ..
            } => valid_series(title, unit, bars, 48, false),
            UiNode::Diff {
                reference,
                rows,
                note,
            } => {
                opt_bounded(reference, 120)
                    && (1..=MAX_SERIES).contains(&rows.len())
                    && opt_bounded(note, 600)
                    && rows.iter().all(|r| {
                        bounded(&r.label, 48)
                            && r.before.chars().count() <= 120
                            && r.after.chars().count() <= 120
                    })
            }
            UiNode::Markdown { body } => bounded(body, 8_000),
            UiNode::Artifact {
                title,
                path,
                kind_label,
                excerpt,
                language,
            } => {
                bounded(title, 120)
                    && safe_rel_path(path)
                    && opt_bounded(kind_label, 32)
                    && opt_bounded(excerpt, 2_400)
                    && opt_bounded(language, 32)
            }
            UiNode::ChoiceList {
                title,
                selection_mode,
                submit_label,
                options,
                ..
            } => {
                let single = selection_mode.as_deref() != Some("multiple");
                let mut ids = HashSet::new();
                let mut labels = HashSet::new();
                opt_bounded(title, 120)
                    && matches!(
                        selection_mode.as_deref(),
                        None | Some("single" | "multiple")
                    )
                    && opt_bounded(submit_label, 40)
                    && (1..=MAX_SERIES).contains(&options.len())
                    && (!single || options.iter().filter(|o| o.selected).count() <= 1)
                    && options.iter().all(|o| {
                        valid_id(&o.id, 64)
                            && bounded(&o.label, 120)
                            && opt_bounded(&o.subtitle, 160)
                            && opt_bounded(&o.detail, 120)
                            && ids.insert(o.id.as_str())
                            && labels.insert(o.label.trim())
                    })
            }
            UiNode::FileList { title, items } => {
                opt_bounded(title, 120)
                    && items.len() <= MAX_CHILDREN
                    && items.iter().all(|f| {
                        bounded(&f.name, 120)
                            && safe_rel_path(&f.path)
                            && matches!(f.entry_kind.as_str(), "file" | "folder")
                            && opt_bounded(&f.size_label, 32)
                            && opt_bounded(&f.modified_label, 48)
                            && opt_bounded(&f.excerpt, 240)
                    })
            }
            UiNode::EventList { title, items } => {
                opt_bounded(title, 120)
                    && items.len() <= MAX_SERIES
                    && items.iter().all(|e| {
                        bounded(&e.title, 120)
                            && bounded(&e.date_month, 12)
                            && bounded(&e.date_day, 8)
                            && bounded(&e.time_range, 64)
                            && opt_bounded(&e.location, 120)
                            && e.attendees.len() <= 8
                            && e.attendees.iter().all(|a| bounded(a, 80))
                            && matches!(
                                e.status.as_str(),
                                "confirmed" | "tentative" | "free" | "busy"
                            )
                            && opt_bounded(&e.summary, 240)
                    })
            }
            UiNode::PhotoCollection {
                title,
                layout,
                items,
            } => {
                opt_bounded(title, 120)
                    && matches!(layout.as_deref(), None | Some("grid" | "compare"))
                    && items.len() <= MAX_SERIES
                    && items.iter().all(|p| {
                        bounded(&p.title, 120)
                            && safe_rel_path(&p.path)
                            && opt_bounded(&p.caption, 160)
                            && opt_bounded(&p.metadata, 80)
                    })
            }
            UiNode::StatusNotice {
                title,
                detail,
                progress,
                retry_prompt,
                ..
            } => {
                bounded(title, 120)
                    && opt_bounded(detail, 320)
                    && progress.is_none_or(|p| p.is_finite() && (0.0..=1.0).contains(&p))
                    && opt_bounded(retry_prompt, 240)
            }
            UiNode::Receipt {
                label,
                decision,
                status,
                decided_at,
                detail,
                reversible_grant_tool,
            } => {
                bounded(label, 140)
                    && matches!(decision.as_str(), "approved" | "denied" | "expired")
                    && matches!(status.as_str(), "confirmed" | "denied" | "unknown")
                    && opt_bounded(decided_at, 48)
                    && opt_bounded(detail, 240)
                    && reversible_grant_tool
                        .as_deref()
                        .is_none_or(|tool| valid_id(tool, 80))
            }
        };
        if !ok {
            return None;
        }
    }
    Some(spec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn schema_normalizes_legacy_states_and_rejects_unsafe_paths_or_duplicates() {
        let v1 = json!({
            "surface_id": "v1-card",
            "title": "Legacy status",
            "status": "needs_you",
            "root": {"kind": "badge", "label": "Waiting"}
        });
        let spec = validate_surface(&v1).expect("legacy status normalizes");
        assert_eq!(spec.status, LifecycleState::AwaitingInput);

        let valid_v2 = json!({
            "schema_version": 2,
            "surface_id": "kyoto-trip",
            "surface": "both",
            "title": "Kyoto Trip",
            "status": "awaiting_input",
            "progress": 0.5,
            "root": {
                "kind": "stack",
                "children": [
                    {
                        "kind": "choice_list",
                        "selection_mode": "single",
                        "options": [
                            {"id": "c1", "label": "Alex Chen", "selected": true},
                            {"id": "c2", "label": "Alex Rivera"}
                        ]
                    },
                    {"kind": "file_list", "items": []},
                    {"kind": "status_notice", "state": "interrupted", "title": "Paused"}
                ]
            }
        });
        assert!(validate_surface(&valid_v2).is_some());

        for bad in [
            json!({
                "surface_id": "bad-choice",
                "title": "Dup",
                "root": {
                    "kind": "choice_list",
                    "options": [
                        {"id": "same", "label": "A"},
                        {"id": "same", "label": "B"}
                    ]
                }
            }),
            json!({
                "surface_id": "multi-pick-on-single",
                "title": "Single",
                "root": {
                    "kind": "choice_list",
                    "selection_mode": "single",
                    "options": [
                        {"id": "a", "label": "A", "selected": true},
                        {"id": "b", "label": "B", "selected": true}
                    ]
                }
            }),
            json!({
                "surface_id": "dotfile",
                "title": "Hidden",
                "root": {
                    "kind": "file_list",
                    "items": [{"name": ".env", "path": ".env"}]
                }
            }),
            json!({
                "surface_id": "bad-grant",
                "title": "Grant",
                "root": {
                    "kind": "receipt",
                    "label": "Sent email",
                    "decision": "approved",
                    "status": "confirmed",
                    "reversible_grant_tool": "../bad"
                }
            }),
        ] {
            assert!(validate_surface(&bad).is_none(), "{bad}");
        }
    }
}
