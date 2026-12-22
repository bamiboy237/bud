use rune::{El, Tx, col, el, row};
use serde_json::{Value, json};

use crate::{
    actions::{ComponentAction, dispatch},
    schema::{FileEntry, LifecycleState, SurfaceSpec, UiNode, safe_rel_path, validate_surface},
    state::State,
    theme::{
        LABEL, META, MICRO, ROW_TITLE, Theme, action, button, card, catalog_ghost_icon,
        catalog_icon, hairline, inline, label, paragraph, space,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Review {
    Moves,
    Copies,
}

impl Review {
    fn title(self) -> &'static str {
        match self {
            Self::Moves => "Review moves",
            Self::Copies => "Compare copies",
        }
    }

    fn instruction(self) -> &'static str {
        match self {
            Self::Moves => "Select files to propose moving.",
            Self::Copies => "Keep at least one original.",
        }
    }

    fn prompt(self) -> &'static str {
        match self {
            Self::Moves => {
                "Show proposed destinations for only these workspace paths. Do not move or delete anything."
            }
            Self::Copies => {
                "Check these possible duplicates against the keep list. Show exact matches and ask before moving anything to Trash. Do not change any files."
            }
        }
    }
}

fn paths(items: &[&FileEntry]) -> String {
    items.iter().map(|f| format!("\n- {}", f.path)).collect()
}

fn proposal(mode: Review, items: &[FileEntry], selected: &[String]) -> Option<String> {
    let (picked, kept): (Vec<_>, Vec<_>) = items
        .iter()
        .partition(|entry| selected.contains(&entry.path));
    if picked.is_empty()
        || picked.len() != selected.len()
        || items.iter().any(|entry| !safe_rel_path(&entry.path))
    {
        return None;
    }
    let mut prompt = format!("{}\nSelected:{}", mode.prompt(), paths(&picked));
    if mode == Review::Copies {
        if kept.is_empty() || items.iter().any(|entry| entry.entry_kind == "folder") {
            return None;
        }
        prompt.push_str(&format!("\nKeep:{}", paths(&kept)));
    }
    Some(prompt)
}

fn draft(s: &State, key: &str, title: &str, prompt: String, t: Theme) -> El {
    let session = s.session.clone();
    inline(title, t)
        .key(format!("{key}:{title}"))
        .help("Add an editable request to Ask Bud")
        .disabled(s.sending || s.in_activity())
        .press_on_return()
        .on_press(move |st: &mut State, tx: &mut Tx| {
            if !st.sending && st.session == session {
                dispatch(
                    st,
                    tx,
                    ComponentAction::AddToDraft {
                        prompt: prompt.clone(),
                    },
                );
            }
        })
}

fn toggle(key: String, title: &str, on: bool, t: Theme) -> El {
    inline(title, t)
        .key(key.clone())
        .checked(on)
        .press_on_return()
        .on_press(move |st: &mut State, tx: &mut Tx| {
            dispatch(st, tx, ComponentAction::ToggleFlag { key: key.clone() });
        })
}

fn finder(s: &State, key: &str, file: &FileEntry, t: Theme) -> El {
    let path = file.path.clone();
    catalog_ghost_icon("Finder", "Show in Finder", "folder-open", t)
        .key(format!("{key}:finder"))
        .label(format!("Show {} in Finder", file.path))
        .help("Show in Finder")
        .press_on_return()
        .disabled(s.busy)
        .on_press(move |st: &mut State, tx: &mut Tx| {
            dispatch(
                st,
                tx,
                ComponentAction::RevealInFinder { path: path.clone() },
            );
        })
}

fn file_details(
    s: &State,
    key: &str,
    file: &FileEntry,
    recover: bool,
    in_review: bool,
    t: Theme,
) -> El {
    let path = file.path.clone();
    let copy_path = path.clone();
    let copy_key = format!("{key}:copy");
    let mut actions = row().w_full().wrap().gap(4.0);
    if file.entry_kind != "folder" {
        actions = actions.child(
            catalog_ghost_icon("Open", "Open file", "external-link", t)
                .key(format!("{key}:open"))
                .label(format!("Open {path}"))
                .press_on_return()
                .disabled(s.busy)
                .on_press(move |st: &mut State, tx: &mut Tx| {
                    dispatch(
                        st,
                        tx,
                        ComponentAction::OpenWorkspaceFile { path: path.clone() },
                    );
                }),
        );
    }
    actions = actions.child(
        crate::theme::copy_icon(s, &copy_key, "Copy path", t)
            .key(copy_key.clone())
            .on_press(move |st: &mut State, tx: &mut Tx| {
                dispatch(
                    st,
                    tx,
                    ComponentAction::CopyText {
                        block_id: copy_key.clone(),
                        text: copy_path.clone(),
                    },
                );
            }),
    );
    if in_review {
        actions = actions.child(finder(s, key, file, t));
    }
    if recover {
        for (title, request) in [
            (
                "Ask to retry",
                "Retry only this file if unresolved. Preserve completed work and the original",
            ),
            (
                "Ask to skip",
                "Skip this file if unresolved and keep completed results",
            ),
            (
                "Ask for help",
                "Explain how to unlock or replace this file safely. Do not ask for passwords in chat",
            ),
        ] {
            actions = actions.child(draft(
                s,
                key,
                title,
                format!("{request}:{}", paths(&[file])),
                t,
            ));
        }
    }
    let mut detail = col()
        .key(format!("{key}:expanded-detail"))
        .w_full()
        .gap(4.0);
    if !in_review {
        detail = detail.child(
            label(&file.path, META, t.secondary)
                .wrap_anywhere()
                .selectable(true),
        );
    }
    detail.child(actions)
}

struct List<'a> {
    s: &'a State,
    key: String,
    items: &'a [FileEntry],
    status: LifecycleState,
    mode: Option<Review>,
    proposed_destinations: bool,
    selected: &'a [String],
    t: Theme,
}

impl List<'_> {
    fn entry(&self, idx: usize, file: &FileEntry) -> El {
        let (s, t) = (self.s, self.t);
        let key = format!("{}:{idx}", self.key);
        let expanded = s.flags.contains(&key);
        let folder = file.entry_kind == "folder";
        let meta = [file.size_label.as_deref(), file.modified_label.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        let mut text = col()
            .min_w(0.0)
            .grow(1.0)
            .gap(2.0)
            .child(label(&file.name, LABEL, t.ink).wrap_anywhere());
        // Keep the exact destination visible during review, even when
        // optional file actions are collapsed.
        if self.mode.is_some() && file.path != file.name {
            text = text.child(
                label(&file.path, META, t.secondary)
                    .key(format!("{key}:review-path"))
                    .wrap_anywhere()
                    .selectable(true),
            );
        }
        if !meta.is_empty() {
            text = text.child(label(meta, MICRO, t.secondary).wrap_anywhere());
        }
        if let Some(excerpt) = &file.excerpt {
            text = text.child(
                label(
                    crate::cards::source_name(excerpt).unwrap_or("Needs review"),
                    META,
                    t.secondary,
                )
                .wrap_anywhere(),
            );
        }
        let expand = key.clone();
        let mut line = row().w_full().items_center().gap(6.0).child(
            action(&format!("File details: {}", file.path), t)
                .key(format!("{key}:details"))
                .expanded(expanded)
                .press_on_return()
                .min_w(0.0)
                .grow(1.0)
                .py(4.0)
                .gap(6.0)
                .child(catalog_icon(
                    if folder { "folder" } else { "file-text" },
                    t.icon.md,
                    t.secondary,
                ))
                .child(text)
                .child(catalog_icon(
                    if expanded {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    t.icon.md,
                    t.muted,
                ))
                .on_press(move |st: &mut State, tx: &mut Tx| {
                    dispatch(
                        st,
                        tx,
                        ComponentAction::ToggleFlag {
                            key: expand.clone(),
                        },
                    );
                }),
        );
        if let Some(mode) = self.mode {
            let picked = self.selected.contains(&file.path);
            let title = match (mode, picked) {
                (Review::Copies, true) => "Duplicate",
                (Review::Moves, true) => "Move",
                (_, false) => "Keep",
            };
            let group = self.key.clone();
            let path = file.path.clone();
            let pick = action(&format!("{title}: {path}"), t)
                .key(format!("{key}:pick"))
                .checked(picked)
                .press_on_return()
                .w(88.0)
                .h(30.0)
                .shrink_by(0.0)
                .center()
                .fill(if picked { t.selected } else { t.well });
            line = line.child(pick.child(label(title, LABEL, t.ink)).on_press(
                move |st: &mut State, tx: &mut Tx| {
                    dispatch(
                        st,
                        tx,
                        ComponentAction::Select {
                            group: group.clone(),
                            value: path.clone(),
                            multi: true,
                        },
                    );
                },
            ));
        } else if !self.proposed_destinations {
            line = line.child(finder(s, &key, file, t));
        }
        let mut block = col().key(key.clone()).w_full().gap(4.0).child(line);
        if expanded {
            block = block.child(file_details(
                s,
                &key,
                file,
                self.recover(),
                self.mode.is_some(),
                t,
            ));
        }
        block
    }

    fn recover(&self) -> bool {
        matches!(
            self.status,
            LifecycleState::Failed | LifecycleState::AwaitingInput
        )
    }

    fn controls(&self) -> El {
        let (s, t) = (self.s, self.t);
        let mut actions = row().w_full().wrap().items_center().gap(4.0);
        if let Some(mode) = self.mode {
            let cancel = self.key.clone();
            actions = actions.child(
                inline("Cancel", t)
                    .key(format!("{cancel}:cancel"))
                    .press_on_return()
                    .on_press(move |st: &mut State| {
                        st.choices.remove(&cancel);
                        st.flags.remove(&format!("{cancel}:{}", mode.title()));
                    }),
            );
            let count = self.selected.len();
            let prompt = proposal(mode, self.items, self.selected);
            let session = s.session.clone();
            let key = self.key.clone();
            let selected = self.selected.to_vec();
            let title = if mode == Review::Copies {
                "Draft comparison"
            } else {
                "Draft move request"
            };
            return actions.child(space()).child(
                crate::cards::approval_button(
                    &format!("{title} · {count}"),
                    t,
                    prompt.is_some() && !s.sending && !s.in_activity(),
                )
                .key(format!("{key}:request"))
                .press_on_return()
                .on_press(move |st: &mut State, tx: &mut Tx| {
                    if let Some(prompt) = &prompt
                        && st.session == session
                        && !st.sending
                        && st.choices.get(&key) == Some(&selected)
                        && st.flags.contains(&format!("{key}:{}", mode.title()))
                    {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::AddToDraft {
                                prompt: prompt.clone(),
                            },
                        );
                    }
                }),
            );
        }
        if matches!(
            self.status,
            LifecycleState::Working | LifecycleState::Preparing
        ) && s.snapshot.run_active
        {
            let session = s.session.clone();
            return actions.child(
                inline("Stop session", t)
                    .key(format!("{}:stop", self.key))
                    .disabled(s.busy)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        if !st.busy && st.session == session && st.snapshot.run_active {
                            dispatch(st, tx, ComponentAction::StopSession);
                        }
                    }),
            );
        }
        let followup = match self.status {
            LifecycleState::Interrupted | LifecycleState::Cancelled => Some((
                "Ask to resume",
                "Check what finished and continue only unfinished work. Keep completed results.",
            )),
            LifecycleState::Failed | LifecycleState::AwaitingInput => Some((
                "Ask to keep results",
                "Keep completed results and skip unresolved files. Do not delete or overwrite anything.",
            )),
            LifecycleState::Completed => Some((
                "Ask to undo",
                "Check which changes can be undone for these items. Show the restoration plan before changing anything.",
            )),
            _ => None,
        };
        if let Some((title, request)) = followup {
            let files = self.items.iter().collect::<Vec<_>>();
            actions = actions.child(draft(
                s,
                &self.key,
                title,
                format!("{request}\nWorkspace paths:{}", paths(&files)),
                t,
            ));
        }
        let mut unique = std::collections::HashSet::new();
        if self.items.iter().all(|entry| unique.insert(&entry.path)) {
            actions = actions.child(toggle(
                format!("{}:{}", self.key, Review::Moves.title()),
                Review::Moves.title(),
                false,
                t,
            ));
            if self.items.len() > 1 && self.items.iter().all(|entry| entry.entry_kind == "file") {
                actions = actions.child(toggle(
                    format!("{}:{}", self.key, Review::Copies.title()),
                    Review::Copies.title(),
                    false,
                    t,
                ));
            }
        }
        actions
    }
}

pub fn view(
    s: &State,
    spec: &SurfaceSpec,
    key: &str,
    title: Option<&str>,
    items: &[FileEntry],
    t: Theme,
) -> El {
    let key = format!("files:{}:{key}:{}", s.session, spec.revision);
    let mut block = col().key(key.clone()).w_full().gap(6.0);
    if let Some(title) = title {
        block = block.child(label(title, ROW_TITLE, t.ink).wrap_anywhere());
    }
    if items.is_empty() {
        return block.child(label("No files matching this request.", META, t.secondary));
    }
    let mode = [Review::Moves, Review::Copies]
        .into_iter()
        .find(|mode| s.flags.contains(&format!("{key}:{}", mode.title())));
    let list = List {
        s,
        key: key.clone(),
        items,
        status: spec.status,
        mode,
        proposed_destinations: false,
        selected: s.choices.get(&key).map(Vec::as_slice).unwrap_or_default(),
        t,
    };
    if let Some(mode) = mode {
        block = block.child(label(mode.instruction(), META, t.secondary).wrap_anywhere());
    }
    let more = format!("{key}:all");
    let all = s.flags.contains(&more);
    let visible = if all || mode.is_some() || list.recover() {
        items.len()
    } else {
        3
    };
    for (idx, entry) in items.iter().take(visible).enumerate() {
        if idx > 0 {
            block = block.child(hairline(t));
        }
        block = block.child(list.entry(idx, entry));
    }
    if items.len() > 3 && mode.is_none() && !list.recover() {
        let caption = if all {
            "Show fewer".into()
        } else {
            format!("View all {}", items.len())
        };
        block = block.child(
            row()
                .w_full()
                .child(toggle(more, &caption, all, t))
                .child(space()),
        );
    }
    block.child(list.controls())
}

fn folder_entries(spec: &SurfaceSpec) -> Option<(&FileEntry, &[FileEntry])> {
    let UiNode::FileList { items, .. } = &spec.root else {
        return None;
    };
    let (folder, children) = items.split_first()?;
    (folder.entry_kind == "folder").then_some((folder, children))
}

pub fn has_active_surface(s: &State) -> bool {
    s.snapshot.surfaces.iter().any(|raw| {
        validate_surface(raw).is_some_and(|spec| {
            matches!(spec.surface.as_deref(), None | Some("" | "chat" | "both"))
                && matches!(
                    spec.status,
                    LifecycleState::Working | LifecycleState::Preparing
                )
                && folder_entries(&spec).is_some()
                && !s
                    .snoozed
                    .contains(&crate::home::surface_key(&s.session, raw))
        })
    })
}

pub fn surface(s: &State, spec: &SurfaceSpec, t: Theme) -> Option<El> {
    let (folder, children) = folder_entries(spec)?;
    let key = format!("folder-{}", spec.surface_id);
    let working = matches!(
        spec.status,
        LifecycleState::Working | LifecycleState::Preparing
    );
    let stopped = matches!(
        spec.status,
        LifecycleState::Interrupted | LifecycleState::Cancelled
    );
    let failed = matches!(
        spec.status,
        LifecycleState::Failed | LifecycleState::AwaitingInput
    );
    let organized = !children.is_empty() && children.iter().all(|f| f.entry_kind == "folder");
    let max_width = if failed || organized { 400.0 } else { 348.0 };
    let mut out = col()
        .key(format!("surface-{}", spec.surface_id))
        .w_full()
        .gap(6.0);
    let summary = if spec.error.is_some() {
        Some("Some files need review.")
    } else {
        spec.summary.as_deref()
    };
    if let Some(text) = summary {
        let mut summary = row().w_full().items_center().gap(6.0);
        if working {
            summary = summary.child(
                col()
                    .size(16.0, 16.0)
                    .shrink_by(0.0)
                    .center()
                    .gap(3.0)
                    .child(
                        row()
                            .gap(3.0)
                            .child(crate::theme::dot(t.primary, 4.0))
                            .child(crate::theme::dot(t.muted, 4.0)),
                    )
                    .child(
                        row()
                            .gap(3.0)
                            .child(crate::theme::dot(t.muted, 4.0))
                            .child(crate::theme::dot(t.primary, 4.0)),
                    ),
            );
        }
        out = out.child(summary.child(paragraph(text, t.ink).min_w(0.0)));
    }

    let mut identity = col()
        .gap(2.0)
        .min_w(0.0)
        .grow(1.0)
        .child(label(&folder.name, ROW_TITLE, t.ink).wrap_anywhere());
    if let Some(detail) = folder.size_label.as_deref() {
        identity = identity.child(label(detail, META, t.secondary).wrap_anywhere());
    }
    let mut header = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(catalog_icon("folder", 22.0, t.secondary))
        .child(identity);
    if !organized {
        let page = |tilt, fill, stroke| {
            el().size(16.0, 21.0)
                .shrink_by(0.0)
                .center()
                .radius(2.0)
                .fill(fill)
                .rotate(tilt)
                .child(catalog_icon("file-text", 11.0, stroke))
        };
        header = header.child(
            row()
                .w(29.0)
                .h(28.0)
                .shrink_by(0.0)
                .items_center()
                .justify_end()
                .gap(-10.0)
                .child(page(-0.10, t.fill, t.muted))
                .child(page(0.03, t.well, t.secondary))
                .child(page(0.10, t.card, t.secondary)),
        );
    }
    let mut shell = card(t)
        .key(key.clone())
        .max_w(max_width)
        .radius(13.0)
        .padding(10.0)
        .gap(6.0)
        .child(header);
    let show = format!("{key}:entries");
    let disclosed = s.flags.contains(&show);
    if !working && (failed || organized || disclosed) && !children.is_empty() {
        let list = List {
            s,
            key: format!("{key}:v{}", spec.revision),
            items: children,
            status: spec.status,
            mode: None,
            // These are destination folders in a proposed organization, not
            // confirmed existing workspace paths. Their details remain inspectable.
            proposed_destinations: organized && spec.status == LifecycleState::AwaitingApproval,
            selected: &[],
            t,
        };
        shell = shell.child(hairline(t));
        for (idx, entry) in children.iter().enumerate() {
            if failed && entry.path.starts_with(&format!("{}/", folder.path)) && !disclosed {
                continue;
            }
            shell = shell.child(list.entry(idx, entry));
        }
    }
    if !working {
        let path = folder.path.clone();
        let mut footer = row().w_full().items_center().wrap().gap(8.0);
        let is_proposal = spec.status == LifecycleState::AwaitingApproval;
        if stopped || failed || is_proposal {
            let (label, instruction) = if stopped {
                (
                    "Ask to resume",
                    "Check what finished and continue only unfinished work. Keep all completed results.",
                )
            } else if failed {
                (
                    "Keep organized files",
                    "Keep completed results without touching unresolved originals.",
                )
            } else {
                (
                    "Review move request",
                    "Show the exact sources and destinations before moving any files. Do not delete anything.",
                )
            };
            let files = std::iter::once(folder).chain(children).collect::<Vec<_>>();
            footer = footer.child(draft(
                s,
                &key,
                label,
                format!("{instruction}\nWorkspace paths:{}", paths(&files)),
                t,
            ));
        }
        if !is_proposal {
            let finder = if failed || stopped {
                catalog_ghost_icon(format!("{key}:finder"), "Show in Finder", "folder-open", t)
            } else {
                button("Show in Finder", t, true)
                    .key(format!("{key}:finder"))
                    .h(28.0)
            };
            footer = footer.child(finder.disabled(s.busy).on_press(
                move |st: &mut State, tx: &mut Tx| {
                    dispatch(
                        st,
                        tx,
                        ComponentAction::RevealInFinder { path: path.clone() },
                    );
                },
            ));
        }
        if !children.is_empty() && !organized {
            footer = footer.child(space()).child(toggle(
                show,
                if disclosed {
                    "Hide files"
                } else {
                    "Show files"
                },
                disclosed,
                t,
            ));
        }
        shell = shell.child(hairline(t)).child(footer);
    }
    Some(out.child(shell))
}

fn preview_folder(s: &mut State, status: &str, detail: &str, summary: Option<&str>, errors: bool) {
    crate::questions::preview_chat(
        s,
        "November receipts",
        "Can you go through my Downloads folder, find my receipts from last month, and put them together for me?",
    );
    s.snapshot.run_active = status == "working";
    let mut files = vec![
        json!({"name":"November receipts","path":"Downloads/November receipts",
        "entry_kind":"folder","size_label":detail}),
    ];
    for (name, excerpt) in [
        ("Amazon – November 3.pdf", None),
        (
            "Apple Store – November 8.pdf",
            errors.then_some("Password protected"),
        ),
        ("Uber – November 14.pdf", errors.then_some("Unable to open")),
    ] {
        let path = if excerpt.is_some() {
            format!("Downloads/{name}")
        } else {
            format!("Downloads/November receipts/{name}")
        };
        files.push(json!({"name":name,"path":path,"excerpt":excerpt}));
    }
    s.activities.push(crate::state::Activity {
        id: "receipts-search".into(),
        title: "search_files".into(),
        seq: 2,
        args: json!({"path":"Downloads"}),
        result: Some(("ok".into(), json!({"count":12}).to_string())),
    });
    if s.snapshot.run_active {
        for (index, name) in [
            "Amazon – November 3.pdf",
            "Apple Store – November 8.pdf",
            "Uber – November 14.pdf",
        ]
        .into_iter()
        .enumerate()
        {
            s.activities.push(crate::state::Activity {
                id: format!("receipt-{index}"),
                title: "read_file".into(),
                seq: index as u64 + 3,
                args: json!({"path":format!("Downloads/{name}")}),
                result: Some(("ok".into(), "Read receipt".into())),
            });
        }
    }
    s.snapshot.surfaces = vec![json!({"surface_id":"receipts","title":"November receipts",
        "status":status,"summary":summary,"root":{"kind":"file_list","items":files}})];
}

pub fn preview_working(s: &mut State) {
    preview_folder(
        s,
        "working",
        "8 of 12 organized",
        Some("Organizing receipts…"),
        false,
    );
    s.disclosed.insert(2);
}

pub fn preview_work_activity(s: &mut State) {
    preview_working(s);
    s.activities.push(crate::state::Activity {
        id: "internal-step".into(),
        title: "run_shell".into(),
        seq: 6,
        args: json!({"command":"printf INTERNAL_STEP"}),
        result: Some((
            "ok".into(),
            r#"{"stdout":"INTERNAL_STEP","exit_code":0}"#.into(),
        )),
    });
}

pub fn preview_completed(s: &mut State) {
    preview_folder(s, "completed", "12 documents · Downloads", None, false);
}

pub fn preview_interrupted(s: &mut State) {
    preview_folder(
        s,
        "interrupted",
        "8 of 12 organized",
        Some("Stopped after organizing 8 of 12 receipts."),
        false,
    );
}

pub fn preview_needs_attention(s: &mut State) {
    preview_folder(
        s,
        "failed",
        "10 of 12 organized",
        Some("Two files couldn’t be opened. The original files are untouched."),
        true,
    );
}

fn preview_downloads(s: &mut State, complete: bool) {
    crate::questions::preview_chat(
        s,
        "Downloads cleanup",
        "Can you clean up my Downloads folder and organize everything?",
    );
    let mut files = vec![json!({"name":"Downloads","path":"Downloads","entry_kind":"folder"})];
    for (name, count) in [
        ("Documents", 32),
        ("Images", 28),
        ("Archives", 14),
        ("Other", 12),
    ] {
        files.push(json!({"name":name,"path":format!("Downloads/{name}"),"entry_kind":"folder","size_label":format!("{count} files")}));
    }
    let summary = if complete {
        "Four proposed destinations, ready to review."
    } else {
        "Here’s how I’d organize your Downloads."
    };
    s.snapshot.surfaces = vec![
        json!({"surface_id":"downloads","title":"Downloads","status":"awaiting_approval",
        "summary":summary,"root":{"kind":"file_list","items":files}}),
    ];
}

pub fn preview_file_changes(s: &mut State) {
    preview_downloads(s, false);
}

pub fn preview_file_changes_confirmed(s: &mut State) {
    preview_downloads(s, true);
}

fn duplicate_photos() -> Vec<Value> {
    [("IMG_4812.jpg", "4.2 MB", "Nov 18"), ("IMG_4812 (1).jpg", "4.2 MB", "Nov 21"),
      ("Courtyard_04.jpg", "3.8 MB", "Nov 24"), ("Courtyard_04 copy.jpg", "3.8 MB", "Nov 26")]
        .map(|(name, size, date)| json!({"name":name, "path":format!("Downloads/{name}"),"size_label":size,"modified_label":date}))
        .into()
}

pub fn preview_destructive_action(s: &mut State) {
    crate::questions::preview_chat(
        s,
        "Duplicate photos",
        "Delete the duplicate photos from my Downloads.",
    );
    s.snapshot.surfaces = vec![
        json!({"surface_id":"copies","title":"Duplicate photos","status":"awaiting_approval",
        "root":{"kind":"file_list","items":duplicate_photos()}}),
    ];
    let key = format!("files:{}:copies-files-1:1", s.session);
    s.flags.insert(format!("{key}:{}", Review::Copies.title()));
    s.choices.insert(
        key,
        vec![
            "Downloads/IMG_4812 (1).jpg".into(),
            "Downloads/Courtyard_04 copy.jpg".into(),
        ],
    );
}

pub fn preview_destructive_action_completed(s: &mut State) {
    crate::questions::preview_chat(
        s,
        "Duplicate photos",
        "Delete the duplicate photos from my Downloads.",
    );
    crate::questions::preview_turn(
        s,
        "assistant",
        "Moved two duplicate copies to Trash. The two originals are still in Downloads.",
        Vec::new(),
    );
    let originals = duplicate_photos()
        .into_iter()
        .step_by(2)
        .collect::<Vec<_>>();
    s.snapshot.surfaces = vec![json!({
        "surface_id":"copies","title":"Originals kept","status":"completed",
        "root":{"kind":"file_list","items":originals}
    })];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{UiNode, validate_surface};
    use serde_json::json;

    fn files() -> Vec<FileEntry> {
        serde_json::from_value(json!([
            {"name":"Photo","path":"originals/photo.jpg"},
            {"name":"Photo","path":"copies/photo.jpg"}
        ]))
        .unwrap()
    }

    #[test]
    fn review_uses_paths_not_display_names_and_requires_a_kept_original() {
        let mut items = files();
        let picked = vec![items[1].path.clone()];
        let all = vec![items[0].path.clone(), items[1].path.clone()];
        assert!(proposal(Review::Moves, &items, &[]).is_none());
        assert!(proposal(Review::Copies, &items, &all).is_none());
        assert!(proposal(Review::Moves, &items, &all).is_some());
        let prompt = proposal(Review::Copies, &items, &picked).unwrap();
        assert!(prompt.contains("Selected:\n- copies/photo.jpg\nKeep:\n- originals/photo.jpg"));
        let moves = proposal(Review::Moves, &items, &picked).unwrap();
        assert!(!moves.contains("originals/photo.jpg"));
        items[0].entry_kind = "folder".into();
        assert!(proposal(Review::Copies, &items, &picked).is_none());
        items[1].path = "../outside".into();
        assert!(proposal(Review::Moves, &items, &["../outside".into()]).is_none());
        assert!(proposal(Review::Moves, &items, &picked).is_none());
    }

    #[test]
    fn long_folder_entries_keep_the_finder_icon_reachable_and_do_not_reuse_details() {
        for width in [320.0, 1440.0] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    crate::questions::preview_chat(&mut s, "Receipts", "Open receipts");
                    s.snapshot.surfaces = vec![json!({
                        "surface_id":"narrow","revision":1,"title":"Receipts","status":"completed","surface":"chat",
                        "root":{"kind":"file_list","items":[
                            {"name":"November 2026 International Research Reconciliation Reports","path":"receipts","entry_kind":"folder"},
                            {"name":"IMG_20250914_183022_HDR_portrait_edited_edited_approved_final_HEIC_export",
                             "path":"receipts/IMG_20250914_183022_HDR_portrait_edited_edited.HEIC","entry_kind":"file","size_label":"12,345,678.90 KB"}
                        ]}
                    })];
                    s.flags.insert("folder-narrow:entries".into());
                    s
                })
                .headless_runtime((width, 760.0), rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            let ([x, _, w, _], _) = rt.presented("folder-narrow:v1:0:finder").unwrap();
            assert!(x >= 0.0 && x + w <= width + 1.0);
            rt.click("folder-narrow:v1:0:details");
            assert!(rt.find("folder-narrow:v1:0:copy").is_some());
            rt.update(|s, _| s.snapshot.surfaces[0]["revision"] = json!(2));
            rt.frame(0.0);
            assert!(rt.find("folder-narrow:v1:0:details").is_none());
            assert!(rt.find("folder-narrow:v2:0:finder").is_some());
            assert!(rt.find("folder-narrow:v2:0:copy").is_none());
        }
    }

    #[test]
    fn proposed_destination_folders_do_not_offer_fake_finder_actions() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_file_changes(&mut s);
                s
            })
            .headless_runtime((720.0, 510.0), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        for index in 0..4 {
            assert!(
                rt.find(&format!("folder-downloads:v1:{index}:details"))
                    .is_some()
            );
            assert!(
                rt.find(&format!("folder-downloads:v1:{index}:finder"))
                    .is_none()
            );
        }
        rt.update(|s, _| s.snapshot.surfaces[0]["status"] = json!("completed"));
        rt.frame(0.0);
        for index in 0..4 {
            assert!(
                rt.find(&format!("folder-downloads:v1:{index}:finder"))
                    .is_some()
            );
        }
    }

    #[test]
    fn validated_lists_render_through_progress_partial_failure_and_completion() {
        let mut state = State::default();
        state.snapshot.run_active = true;
        for status in [
            "working",
            "interrupted",
            "failed",
            "awaiting_input",
            "awaiting_approval",
            "completed",
            "cancelled",
        ] {
            let spec = validate_surface(&json!({
                "surface_id":"receipts","title":"Receipts","status":status,"progress":0.5,
                "root":{"kind":"file_list","items":[
                    {"name":"Saved","entry_kind":"folder","path":"receipts"},
                    {"name":"Invoice","path":"invoice.pdf","excerpt":"Password protected"}
                ]}
            }))
            .unwrap();
            let UiNode::FileList { items, .. } = &spec.root else {
                unreachable!()
            };
            for dark in [false, true] {
                let _ = view(
                    &state,
                    &spec,
                    "receipts",
                    None,
                    items,
                    Theme::new(&json!({}), dark),
                );
            }
        }
        assert!(state.draft.text.is_empty());
    }
}

#[cfg(test)]
#[test]
fn duplicate_review_keeps_exact_path_and_selection_geometry_when_detail_toggles() {
    let path = "Downloads/2026 International Research/".to_owned() + &"x".repeat(100) + ".jpg";
    for size in [(720., 510.), (1120., 780.)] {
        let long_path = path.clone();
        let mut rt = crate::app()
            .init(move || {
                let mut s = State::default();
                preview_destructive_action(&mut s);
                s.snapshot.surfaces[0]["root"]["items"][0]["path"] = json!(long_path);
                s
            })
            .headless_runtime(size, rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        let group = "files:preview:copies-files-1:1";
        let pick = format!("{group}:0:pick");
        let disclosure = format!("{group}:0:details");
        let copy = format!("{group}:0:copy");
        let review_path = format!("{group}:0:review-path");
        assert!(rt.find(&review_path).is_some());
        assert!(rt.find(&copy).is_none());
        let before = rt.presented(&pick).unwrap().0;
        let name_before = rt.presented(&disclosure).unwrap().0;
        assert!(before[0] + before[2] <= size.0);
        rt.window_focus(true);
        rt.update(|_, tx| tx.focus(&pick, true));
        rt.frame(0.0);
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.0);
        let after = rt.presented(&pick).unwrap().0;
        let name_after = rt.presented(&disclosure).unwrap().0;
        assert_eq!(before[0], after[0]);
        assert_eq!(before[2], after[2]);
        assert_eq!(name_before[2], name_after[2]);
        assert!(rt.state.choices[group].contains(&path));
        assert_eq!(rt.presented_focus_key(), Some(pick.as_str()));
        rt.click(&disclosure);
        rt.frame(0.0);
        assert!(rt.find(&copy).is_some());
        assert!(rt.find(&format!("{group}:0:finder")).is_some());
        assert!(rt.find(&review_path).is_some());
        rt.click(&disclosure);
        rt.frame(0.0);
        assert!(rt.find(&copy).is_none());
        assert!(rt.find(&review_path).is_some());
        assert!(!rt.state.sending && rt.state.snapshot.pending_approvals.is_empty());
    }
}
