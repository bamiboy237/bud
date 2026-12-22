use reqwest::Method;
use rune::{Color, El, TextStyle, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    state::{Page, State, Tab, items, string},
    theme::{
        CHECK, ICON_BACK, ICON_REFRESH, LABEL, META, ROW_TITLE, Theme, WORKSPACE_TOP, action,
        button, dot, label, paragraph, toggle, workspace_frame,
    },
};

const TABS: [(Tab, &str); 4] = [
    (Tab::General, "General"),
    (Tab::Appearance, "Appearance"),
    (Tab::Permissions, "Permissions"),
    (Tab::Memory, "Memory"),
];

pub const PANE_WIDTH: f32 = 592.0;
pub const HEADER: TextStyle = TextStyle::new(18.0, 600.0).lh(24.0);
pub const ROW: TextStyle = TextStyle::new(14.0, 500.0).lh(20.0);
pub const DETAIL: TextStyle = TextStyle::new(12.0, 400.0).lh(16.0);

pub fn icon_control(
    s: &State,
    t: Theme,
    key: impl Into<String>,
    title: impl Into<String>,
    clip: &str,
    path: &str,
) -> El {
    let key = key.into();
    let glyph = if let Some(icon) = crate::icon_motion::lookup(clip) {
        if !t.reduced_motion && motion_active(s, &key, clip) {
            icon.play(
                16.0,
                t.secondary,
                rune::AnimPlayback::play()
                    .once()
                    .speed(icon.period_ms as f32 / duration(clip) as f32)
                    .restart(s.settings_motion[&key].token),
            )
            .key("settings-motion")
        } else {
            icon.still(16.0, t.secondary).key("settings-still")
        }
    } else {
        crate::theme::icon_sized(path, 16.0, 1.5, t.secondary)
    };
    let title = title.into();
    action(&title, t)
        .key(key)
        .label(title.clone())
        .help(title)
        .size(32.0, 32.0)
        .center()
        .radius(6.0)
        .focus_ring(1.5, 0.0, t.interaction.focus_ring)
        .press_on_return()
        .child(glyph)
}

fn duration(clip: &str) -> u64 {
    match clip {
        "refresh-cw" | "rotate-ccw" => 220,
        "check" => 200,
        "x" => 150,
        "chevron-right" | "chevron-left" | "chevron-down" | "pencil" => 160,
        _ => 180,
    }
}

pub(crate) fn motion_active(s: &State, key: &str, clip: &str) -> bool {
    if clip == "refresh-cw" {
        let scope = key.strip_prefix("refresh-").map(str::to_owned).or_else(|| {
            key.strip_prefix("connect-")
                .map(|id| format!("connection-{id}"))
        });
        if scope.is_some_and(|scope| !s.settings_pending.contains(&scope)) {
            return false;
        }
    }
    s.settings_motion
        .get(key)
        .is_some_and(|cue| cue.clip == clip)
}

pub fn cue(s: &mut State, tx: &mut Tx, key: impl Into<String>, clip: &'static str) {
    let ms = duration(clip);
    s.settings_motion_token = s.settings_motion_token.wrapping_add(1);
    s.settings_motion.insert(
        key.into(),
        crate::state::SettingsMotion {
            clip,
            until: tx.clock() + ms as f64 / 1000.0,
            token: s.settings_motion_token,
        },
    );
    tx.wake_after(std::time::Duration::from_millis(ms));
}

pub fn hover_icon(el: El, key: &str, clip: &'static str) -> El {
    let key = key.to_owned();
    el.on_hover_change(move |s: &mut State, hovered, tx| {
        if hovered {
            if s.settings_hovered.insert(key.clone()) {
                cue(s, tx, key.clone(), clip);
            }
        } else {
            s.settings_hovered.remove(&key);
            s.settings_motion.remove(&key);
        }
    })
}

pub fn group(rows: impl IntoIterator<Item = El>, t: Theme) -> El {
    let mut container = col()
        .w_full()
        .radius(8.0)
        .clip_rounded(8.0)
        .fill(t.card)
        .border(0.5, t.ink.alpha(if t.dark { 0.08 } else { 0.14 }));
    for (i, item) in rows.into_iter().enumerate() {
        if i != 0 {
            container = container.child(
                row()
                    .key(format!("settings-divider-{i}"))
                    .w_full()
                    .px(16.0)
                    .child(rune::el().grow(1.0).h(0.5).fill(t.ink.alpha(0.08))),
            );
        }
        container = container.child(item);
    }
    container
}

pub fn section(title: &str, rows: impl IntoIterator<Item = El>, t: Theme) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(label(title, DETAIL, t.secondary).px(16.0))
        .child(group(rows, t))
}

pub fn pair(title: &str, detail: &str, control: El, t: Theme) -> El {
    let left = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(label(title, ROW, t.row_ink).w_full().wrap_anywhere())
        .children(
            (!detail.is_empty())
                .then(|| label(detail, DETAIL, t.secondary).w_full().wrap_anywhere()),
        );
    row()
        .key(title.to_owned())
        .w_full()
        .gap(8.0)
        .px(16.0)
        .py(6.0)
        .min_h(if detail.is_empty() { 44.0 } else { 56.0 })
        .items_center()
        .child(left)
        .child(control.shrink_by(0.0))
}

pub fn view(s: &State, t: Theme) -> El {
    let selected = match s.tab {
        Tab::Integrations | Tab::Computers => Tab::Permissions,
        tab => tab,
    };
    let tabs = row()
        .key("settings-tabs")
        .role("tablist")
        .label("Settings sections")
        .focus_group()
        .tab_always(true)
        .gap(2.0)
        .scroll_x()
        .shrink()
        .min_w(0.0)
        .max_w(PANE_WIDTH)
        .children(TABS.map(|(tab, name)| {
            let active = tab == selected;
            action(name, t)
                .role("tab")
                .a11y_selected(active)
                .focus_selected(active)
                .press_on_return()
                .center()
                .shrink_by(0.0)
                .h(32.0)
                .radius(6.0)
                .px(12.0)
                .fill(if active { t.hover } else { Color::TRANSPARENT })
                .hover_fill(t.hover)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if s.tab != tab {
                        s.select_tab(tab);
                        tx.animated();
                    }
                })
                .child(label(name, LABEL, if active { t.ink } else { t.secondary }))
        }));
    let pane = match s.tab {
        Tab::General => general(s, t).key("general-tab"),
        Tab::Appearance => appearance(s, t).key("appearance-tab"),
        Tab::Permissions => permissions(s, t).key("permissions-tab"),
        Tab::Integrations => {
            subsection(s, "Connected apps", integrations(s, t), t).key("integrations-tab")
        }
        Tab::Memory => memory(s, t).key("memory-tab"),
        Tab::Computers => subsection(s, "Computers", computers(s, t), t).key("computers-tab"),
    };
    workspace_frame().min_h(0.0).grow(1.0).items_center().child(
        col()
            .key("settings-grid")
            .w_full()
            .max_w(PANE_WIDTH)
            .min_h(0.0)
            .grow(1.0)
            .pt(WORKSPACE_TOP)
            .child(if matches!(s.tab, Tab::Integrations | Tab::Computers) {
                rune::el().key("detail-nav-spacer")
            } else {
                col()
                    .key("settings-root-header")
                    .w_full()
                    .shrink_by(0.0)
                    .gap(16.0)
                    .child(label("Settings", HEADER, t.ink))
                    .child(tabs)
            })
            .child(crate::scroll(
                col()
                    .w_full()
                    .pt(if matches!(s.tab, Tab::Integrations | Tab::Computers) {
                        0.0
                    } else {
                        24.0
                    })
                    .child(pane),
            )),
    )
}

fn resource_name(resource: &str) -> &str {
    match resource {
        "runtime" => "approval settings",
        "grants" => "permissions",
        "connections" => "connected apps",
        "macs" => "paired computers",
        "onboarding" => "accounts and API keys",
        _ => resource,
    }
}

pub(crate) fn refresh(s: &State, resource: &'static str, t: Theme) -> El {
    let key = format!("refresh-{resource}");
    icon_control(
        s,
        t,
        key.clone(),
        format!("Refresh {}", resource_name(resource)),
        "refresh-cw",
        ICON_REFRESH,
    )
    .disabled(s.settings_pending.contains(resource))
    .on_press(move |s: &mut State, tx: &mut Tx| {
        if s.settings_pending.contains(resource) {
            return;
        }
        if matches!(resource, "runtime" | "grants" | "macs") {
            s.load_settings_if_idle(resource);
            if s.settings_pending.contains(resource) {
                cue(s, tx, key.clone(), "refresh-cw");
            }
        } else {
            s.settings_errors.remove(resource);
            s.settings_pending.insert(resource.into());
            cue(s, tx, key.clone(), "refresh-cw");
            s.load(resource);
        }
    })
}

pub fn loading(s: &State, resource: &'static str, t: Theme) -> El {
    let error = s.settings_errors.get(resource);
    let title = if error.is_some() {
        "Unavailable"
    } else {
        "Loading…"
    };
    pair(
        title,
        error.map_or("", String::as_str),
        refresh(s, resource, t),
        Theme {
            secondary: if error.is_some() {
                t.error
            } else {
                t.secondary
            },
            ..t
        },
    )
}

pub(crate) fn navigation_row(s: &State, key: &str, title: &str, t: Theme) -> El {
    let icon = crate::icon_motion::lookup("chevron-right").expect("catalog chevron-right");
    let glyph = if !t.reduced_motion && motion_active(s, key, "chevron-right") {
        icon.play(
            16.0,
            t.secondary,
            rune::AnimPlayback::play()
                .once()
                .speed(icon.period_ms as f32 / 160.0)
                .restart(s.settings_motion[key].token),
        )
        .key("settings-motion")
    } else {
        icon.still(16.0, t.secondary).key("settings-still")
    };
    let entry = action(title, t)
        .key(key.to_owned())
        .press_on_return()
        .w_full()
        .min_h(44.0)
        .px(16.0)
        .radius(0.0)
        .focus_ring(1.5, 0.0, t.interaction.focus_ring)
        .child(label(title, ROW, t.row_ink).grow(1.0).min_w(0.0).wrap())
        .child(rune::el().size(32.0, 32.0).center().child(glyph));
    hover_icon(entry, key, "chevron-right")
}

fn subsection(s: &State, title: &str, body: El, t: Theme) -> El {
    col()
        .w_full()
        .gap(24.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    hover_icon(
                        icon_control(
                            s,
                            t,
                            "settings-subsection-back",
                            "Back to Permissions",
                            "chevron-left",
                            ICON_BACK,
                        ),
                        "settings-subsection-back",
                        "chevron-left",
                    )
                    .press_on_return()
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        let (destination, focus) = match s.tab {
                            Tab::Integrations => (Tab::Permissions, "permissions-integrations"),
                            Tab::Computers => (Tab::Permissions, "permissions-computers"),
                            _ => return,
                        };
                        s.select_tab(destination);
                        tx.focus(focus, tx.focus_visible());
                        tx.animated();
                    }),
                )
                .child(
                    label(title, HEADER, t.ink)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere(),
                )
                .children(
                    (s.tab == Tab::Computers)
                        .then(|| refresh(s, "macs", t).mr(16.0).shrink_by(0.0)),
                ),
        )
        .child(body)
}

fn patch_appearance(s: &mut State, key: &str, value: &str) -> bool {
    let error_key = format!("appearance-{key}");
    if s.patch_preferences(json!({"appearance":{(key):value}})) {
        s.settings_errors.remove(&error_key);
        true
    } else {
        s.settings_errors
            .insert(error_key, "Couldn’t save this setting. Try again.".into());
        false
    }
}

fn appearance_row(s: &State, title: &str, key: &str, control: El, t: Theme) -> El {
    col()
        .key(format!("appearance-row-{key}"))
        .w_full()
        .child(pair(title, "", control, t))
        .children(
            s.settings_errors
                .get(&format!("appearance-{key}"))
                .map(|error| {
                    label(error, DETAIL, t.error)
                        .key("appearance-error")
                        .w_full()
                        .px(16.0)
                        .pb(12.0)
                        .wrap_anywhere()
                }),
        )
}

// Use only the saved identity here: typing or a failed save must not change
// the avatar. Letter/number initials keep the fixed-size mark readable for
// short, multilingual and emoji-only names without duplicating the field label.
fn owner_initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|part| part.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .filter_map(|c| c.to_uppercase().next())
        .collect()
}

fn owner_avatar(name: &str, t: Theme) -> El {
    let initials = owner_initials(name);
    row()
        .key("owner-avatar")
        .size(32.0, 32.0)
        .shrink_by(0.0)
        .radius(16.0)
        .clip_rounded(16.0)
        .center()
        .fill(t.fill)
        .a11y_hidden()
        .child(if initials.is_empty() {
            crate::theme::icon_sized(crate::theme::ICON_USER, 16.0, 1.5, t.row_ink)
                .key("owner-unknown")
        } else {
            label(initials, LABEL, t.row_ink).key("owner-initials")
        })
}

fn general(s: &State, t: Theme) -> El {
    let doc = s.doc("settings");
    let name = string(doc, "owner_name");
    let question = "What should Bud call you?";
    let initial = rune::TextEdit::new(name);
    let edited = s.fields.get("owner-name").unwrap_or(&initial);
    let seed = name.to_owned();
    let save_name = |s: &mut State, tx: &mut Tx| {
        if s.field_is_composing("owner-name") {
            return;
        }
        let Some(edit) = s.fields.get("owner-name") else {
            return;
        };
        let name = edit.text.trim().to_owned();
        if name == string(s.doc("settings"), "owner_name") {
            return;
        }
        if s.patch_preferences(json!({"owner_name":name})) {
            s.clear_fields(&["owner-name"]);
            s.settings_errors.remove("owner-name");
            cue(s, tx, "save-owner", "check");
            tx.focus("owner-name", tx.focus_visible());
        } else {
            s.settings_errors.insert(
                "owner-name".into(),
                "Couldn’t save your name. Try again.".into(),
            );
            tx.focus("owner-name", tx.focus_visible());
        }
    };
    let name_control = row()
        .key("name-group")
        .w_full()
        .px(16.0)
        .py(8.0)
        .min_h(56.0)
        .gap(8.0)
        .items_center()
        .on_key_preview(|s: &mut State, event, tx| {
            if event.key != rune::Key::Escape
                || event.mods.cmd
                || event.mods.ctrl
                || event.mods.alt
                || event.mods.shift
                || !s.fields.contains_key("owner-name")
                || s.field_is_composing("owner-name")
            {
                return false;
            }
            s.clear_fields(&["owner-name"]);
            s.settings_errors.remove("owner-name");
            tx.focus("owner-name", tx.focus_visible());
            true
        })
        .child(owner_avatar(name, t))
        .child(
            rune::text_input(edited, ROW)
                .key("owner-name")
                .label(question)
                .help(question)
                .placeholder(question, t.muted)
                .color(t.ink)
                .caret(t.ink, t.accent.alpha(0.24))
                .grow(1.0)
                .min_w(0.0)
                .px(4.0)
                .py(6.0)
                .focus_ring(1.0, 0.0, t.interaction.focus_ring)
                .on_edit(move |s: &mut State| {
                    s.fields
                        .entry("owner-name".into())
                        .or_insert_with(|| rune::TextEdit::new(&seed))
                })
                .h(32.0)
                .radius(6.0)
                .fill(t.card)
                .hover_fill(t.hover)
                .single_line()
                .on_submit(save_name),
        )
        .child({
            let dirty = s
                .fields
                .get("owner-name")
                .is_some_and(|edit| edit.text.trim() != name);
            let composing = s.field_is_composing("owner-name");
            let enabled = dirty && !composing;
            if dirty || composing || motion_active(s, "save-owner", "check") {
                let palette = if composing {
                    Theme {
                        secondary: t.disabled_ink,
                        ..t
                    }
                } else {
                    t
                };
                let control =
                    icon_control(s, palette, "save-owner", "Save owner name", "check", CHECK)
                        .disabled(!enabled)
                        .on_press(save_name);
                // Disabled preedit cannot inherit a newly committed press handler.
                crate::cards::review_intent_button(control, "save-owner", enabled)
            } else {
                rune::el()
                    .size(32.0, 32.0)
                    .shrink_by(0.0)
                    .a11y_hidden()
                    .key("save-owner-slot")
            }
        });
    let mode = string(s.doc("runtime"), "approval_mode");
    let mode_known = matches!(mode, "strict" | "auto")
        && !s.settings_pending.contains("runtime")
        && !s.settings_errors.contains_key("runtime");
    let approval = if mode_known {
        let strict = mode == "strict";
        pair(
            "Strict approvals",
            "",
            row()
                .items_center()
                .gap(6.0)
                .children(
                    s.settings_pending
                        .contains("approval-mode")
                        .then(|| label("Saving…", DETAIL, t.secondary)),
                )
                .child(
                    toggle("Strict approvals", strict, t)
                        .key("change-approval-mode")
                        .fill(if strict { t.primary } else { t.switch_off })
                        .hover_fill(if strict {
                            t.primary.alpha(0.90)
                        } else {
                            t.hover
                        })
                        .help("Auto approves workspace writes, not sends.")
                        .disabled(s.busy)
                        .on_press(move |s: &mut State| {
                            if (string(s.doc("runtime"), "approval_mode") == "strict") == strict {
                                s.set_approval_mode(!strict);
                            }
                        }),
                ),
            t,
        )
    } else {
        // Loading and recovery are one trailing lane, so the next row never
        // moves beneath a pointer when the server confirms the switch state.
        let error = s.settings_errors.get("runtime");
        let status = error.map_or("Loading…", String::as_str);
        pair(
            "Strict approvals",
            "",
            row()
                .gap(6.0)
                .items_center()
                .child(
                    label(
                        status,
                        DETAIL,
                        if error.is_some() {
                            t.error
                        } else {
                            t.secondary
                        },
                    )
                    .max_w(210.0)
                    .min_w(0.0)
                    .truncate_fade()
                    .help(status),
                )
                .child(refresh(s, "runtime", t)),
            t,
        )
    };
    col()
        .w_full()
        .gap(24.0)
        .child(group(
            [col()
                .w_full()
                .child(name_control)
                .children(s.settings_errors.get("owner-name").map(|error| {
                    label(error, DETAIL, t.error)
                        .key("owner-name-error")
                        .w_full()
                        .pl(56.0)
                        .pr(16.0)
                        .pb(12.0)
                        .wrap_anywhere()
                }))],
            t,
        ))
        .child(section(
            "Approvals & models",
            [
                col().w_full().child(approval).children(
                    s.settings_errors
                        .get("approval-mode")
                        .filter(|_| mode_known)
                        .map(|error| {
                            label(error, DETAIL, t.error)
                                .w_full()
                                .px(16.0)
                                .pb(12.0)
                                .wrap_anywhere()
                        }),
                ),
                navigation_row(s, "manage-accounts", "Accounts and API keys", t).on_press(
                    |s: &mut State, tx: &mut Tx| {
                        s.onboarding_open = true;
                        s.load("onboarding");
                        tx.focus("account-access-done", tx.focus_visible());
                    },
                ),
            ],
            t,
        ))
}

fn permissions(s: &State, t: Theme) -> El {
    let doc = s.doc("grants");
    let pane = col().w_full().gap(24.0).child(section(
        "Connections",
        [
            navigation_row(s, "permissions-integrations", "Connected apps", t).on_press(
                |s: &mut State, tx: &mut Tx| {
                    s.select_tab(Tab::Integrations);
                    tx.focus("settings-subsection-back", tx.focus_visible());
                    tx.animated();
                },
            ),
            navigation_row(s, "permissions-computers", "Computers", t).on_press(
                |s: &mut State, tx: &mut Tx| {
                    s.select_tab(Tab::Computers);
                    tx.focus("settings-subsection-back", tx.focus_visible());
                    tx.animated();
                },
            ),
        ],
        t,
    ));
    let tools = items(&doc["tools"]);
    let stale = !doc.is_null()
        && (s.settings_errors.contains_key("grants") || s.settings_pending.contains("grants"));
    let title = if stale && !tools.is_empty() {
        "Last known permissions"
    } else {
        "Allowed without asking"
    };
    let mut rows = Vec::new();
    if doc.is_null() || stale {
        rows.push(loading(s, "grants", t));
    }
    if tools.is_empty() && !doc.is_null() && !stale {
        rows.push(
            row()
                .w_full()
                .min_h(44.0)
                .px(16.0)
                .items_center()
                .child(label("No standing permissions.", DETAIL, t.secondary)),
        );
    }
    for tool in tools.iter().filter_map(Value::as_str) {
        let tool = tool.to_owned();
        let scope = format!("revoke-{tool}");
        let title = permission_title(&tool);
        let pending = s.settings_pending.contains(&scope);
        let error = s.settings_errors.get(&scope);
        let detail = if pending {
            "Revoking…"
        } else {
            error.map_or("", String::as_str)
        };
        let safe = permission_id_is_safe(&tool);
        rows.push(
            pair(
                &title,
                detail,
                button("Revoke", t, false)
                    .radius(6.0)
                    .h(32.0)
                    .press_on_return()
                    .key(scope.clone())
                    .label(format!("Revoke permission for {title}"))
                    .help(format!("Revoke {tool}"))
                    .disabled(s.busy || !safe || s.settings_pending.contains("grants"))
                    .on_press(move |s: &mut State| revoke_permission(s, &tool)),
                Theme {
                    secondary: if error.is_some() && !pending {
                        t.error
                    } else {
                        t.secondary
                    },
                    ..t
                },
            )
            .key(format!("grant-row-{scope}")),
        );
    }
    pane.child(section(title, rows, t))
}

fn permission_title(tool: &str) -> String {
    if !permission_id_is_safe(tool) {
        return "Unknown permission".into();
    }
    // Reuse the same action vocabulary as the review card. Exact identity
    // stays in the control tooltip and request rather than leaking machine IDs.
    match tool {
        "calendar.read" => "Read calendar".into(),
        "GMAIL_ARCHIVE_THREAD" => "Archive email thread".into(),
        _ => crate::cards::clean_tool_title(&tool.replace('.', " ")),
    }
}

fn permission_id_is_safe(tool: &str) -> bool {
    !tool.is_empty()
        && !matches!(tool, "." | "..")
        && tool
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

pub(crate) fn restore_revoke_error_focus(s: &State, tx: &mut Tx, control: &str) {
    if s.page == Page::Settings
        && s.tab == Tab::Permissions
        && matches!(tx.focused(), None | Some("Settings"))
        && control.strip_prefix("revoke-").is_some_and(|tool| {
            items(&s.doc("grants")["tools"])
                .iter()
                .any(|entry| entry.as_str() == Some(tool))
        })
    {
        tx.focus(control, true);
    }
}

fn revoke_permission(s: &mut State, tool: &str) {
    if s.busy
        || s.settings_pending.contains("grants")
        || !permission_id_is_safe(tool)
        || !items(&s.doc("grants")["tools"])
            .iter()
            .any(|entry| entry.as_str() == Some(tool))
    {
        return;
    }
    let scope = format!("revoke-{tool}");
    let tool = tool.to_owned();
    s.settings_errors.remove(&scope);
    s.mutate_scoped(
        Method::DELETE,
        format!("grants/{tool}"),
        None,
        None,
        Some(scope.clone()),
        move |s, result, tx| {
            // A boolean is the server's exact removal result. False means the
            // named grant was already absent, not an unverified success.
            if result["removed"].as_bool().is_none() {
                restore_revoke_error_focus(s, tx, &scope);
                s.settings_errors.insert(
                    scope,
                    "Bud did not confirm removal of this permission.".into(),
                );
                return;
            }
            let restore_focus = s.page == Page::Settings
                && s.tab == Tab::Permissions
                && (tx.focused() == Some(scope.as_str())
                    || tx.focused() == Some("Settings")
                    || tx.focused().is_none());
            if let Some(list) = s
                .docs
                .get_mut("grants")
                .and_then(|doc| doc["tools"].as_array_mut())
            {
                list.retain(|entry| entry.as_str() != Some(tool.as_str()));
            }
            s.receipt_grants.retain(|_, granted| granted != &tool);
            if s.page == Page::Settings && s.tab == Tab::Permissions {
                if restore_focus {
                    tx.focus("permissions-integrations", true);
                }
                s.load_settings_if_idle("grants");
            }
        },
    );
}

fn appearance(s: &State, t: Theme) -> El {
    let current = &s.doc("settings")["appearance"];
    let preset = current["theme"].as_str().unwrap_or("studio");
    let mode = current["mode"].as_str().unwrap_or("light");
    group(
        [
            appearance_row(
                s,
                "Color mode",
                "mode",
                preference_options(
                    "Color mode",
                    "mode",
                    mode,
                    [("System", "system"), ("Light", "light"), ("Dark", "dark")],
                    t,
                )
                .key("appearance-mode"),
                t,
            ),
            appearance_row(
                s,
                "Theme",
                "theme",
                appearance_picker(
                    s,
                    "Theme",
                    "theme",
                    preset,
                    &[("Studio", "studio"), ("Stone", "stone"), ("Paper", "paper")],
                    t,
                )
                .key("appearance-theme"),
                t,
            ),
            appearance_row(
                s,
                "Backdrop",
                "backdrop",
                appearance_picker(
                    s,
                    "Backdrop",
                    "backdrop",
                    current["backdrop"].as_str().unwrap_or("plain"),
                    &crate::backdrop::OPTIONS,
                    t,
                )
                .key("appearance-backdrop"),
                t,
            ),
        ],
        t,
    )
}

fn preference_options(
    title: &str,
    key: &'static str,
    current: &str,
    options: [(&str, &'static str); 3],
    t: Theme,
) -> El {
    row()
        .role("radiogroup")
        .label(title.to_owned())
        .focus_group()
        .tab_always(true)
        .gap(2.0)
        .children(options.map(|(name, value)| {
            let active = current == value;
            action(name, t)
                .role("radio")
                .checked(active)
                .focus_selected(active)
                .press_on_return()
                .center()
                .h(32.0)
                .radius(6.0)
                .px(10.0)
                .fill(if active { t.hover } else { Color::TRANSPARENT })
                .help(name)
                .child(
                    crate::icon_motion::lookup(match value {
                        "system" => "monitor",
                        "light" => "sun",
                        _ => "moon",
                    })
                    .expect("mode icon")
                    .still(16.0, if active { t.ink } else { t.secondary }),
                )
                .on_press(move |s: &mut State| {
                    patch_appearance(s, key, value);
                })
        }))
}

fn appearance_picker(
    s: &State,
    title: &str,
    key: &'static str,
    current: &str,
    options: &'static [(&'static str, &'static str)],
    t: Theme,
) -> El {
    let index = options
        .iter()
        .position(|(_, value)| *value == current)
        .unwrap_or(0);
    let (name, value) = options[index];
    let size = if key == "theme" {
        (52., 30.)
    } else {
        (76., 44.)
    };
    let tile = if key == "theme" {
        theme_preview(value, t)
    } else {
        let base = rune::el()
            .size(size.0, size.1)
            .radius(6.)
            .clip_rounded(6.)
            .fill(t.canvas);
        base.children(crate::backdrop::surface(value, t, true))
    };
    let step = |direction: &str, delta: usize, clip: &'static str, path: &str| {
        let action_key = format!("{key}-{}", direction.to_ascii_lowercase());
        let motion_key = action_key.clone();
        icon_control(s, t, action_key, format!("{direction} {title}"), clip, path).on_press(
            move |s: &mut State, tx: &mut Tx| {
                let current = string(&s.doc("settings")["appearance"], key);
                let i = options
                    .iter()
                    .position(|(_, value)| *value == current)
                    .unwrap_or(0);
                let next = options[(i + delta) % options.len()].1;
                if patch_appearance(s, key, next) {
                    cue(s, tx, motion_key.clone(), clip);
                    tx.animated();
                }
            },
        )
    };
    row()
        .label(format!("{title}: {name}"))
        .items_center()
        .gap(6.)
        .child(step(
            "Previous",
            options.len() - 1,
            "chevron-left",
            ICON_BACK,
        ))
        .child(
            col()
                .w(104.)
                .items_center()
                .gap(3.)
                .child(crate::review_motion::reveal_without_exit(
                    col()
                        .key(format!("appearance-preview-{key}-{value}"))
                        .items_center()
                        .gap(3.)
                        .child(
                            row()
                                .radius(8.)
                                .padding(1.5)
                                .fill(t.strong_rule)
                                .child(tile),
                        )
                        .child(label(name, DETAIL, t.secondary)),
                    t,
                )),
        )
        .child(step("Next", 1, "chevron-right", crate::theme::ICON_FORWARD))
}

fn theme_preview(value: &str, t: Theme) -> El {
    let preset = Theme::new(
        &json!({"theme": value, "mode": if t.dark { "dark" } else { "light" }}),
        t.dark,
    );
    row()
        .size(52.0, 30.0)
        .radius(6.0)
        .clip_rounded(6.0)
        .fill(preset.canvas)
        .child(
            col()
                .w(11.0)
                .h_full()
                .fill(preset.rail)
                .pt(4.0)
                .items_center()
                .gap(3.0)
                .children([
                    rune::el().size(3.0, 3.0).radius(1.0).fill(preset.rail_icon),
                    rune::el()
                        .size(3.0, 3.0)
                        .radius(1.0)
                        .fill(preset.rail_icon.alpha(0.5)),
                ]),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .px(4.0)
                .py(4.0)
                .gap(3.0)
                .child(
                    rune::el()
                        .size(16.0, 2.0)
                        .radius(1.5)
                        .fill(preset.ink.alpha(0.65)),
                )
                .child(
                    rune::el()
                        .w_full()
                        .h(12.0)
                        .radius(3.0)
                        .fill(preset.card)
                        .border(0.5, preset.strong_rule),
                ),
        )
}

pub(crate) fn tool_app_row(
    s: &State,
    t: Theme,
    doc: &Value,
    toolkit: String,
    name: String,
    description: &str,
) -> El {
    let raw = string(&doc["statuses"], toolkit.as_str());
    let status = if raw.is_empty() && !doc.is_null() {
        "NOT_CONNECTED"
    } else {
        raw
    };
    let scope = format!("connection-{toolkit}");
    let disconnect_scope = format!("disconnect-{scope}");
    let disconnect_error = s.settings_errors.get(&disconnect_scope);
    let error = if status == "ACTIVE" {
        disconnect_error
    } else {
        s.settings_errors.get(&scope)
    };
    let disconnecting = s.settings_pending.contains(&disconnect_scope);
    let pending = disconnecting || s.settings_pending.contains(&scope);
    let resume = matches!(status, "CONNECT_REQUESTED" | "INITIATED" | "INITIALIZING");
    let detail = if disconnecting {
        "Disconnecting…"
    } else if pending {
        "Connecting…"
    } else if resume {
        "Waiting for sign-in"
    } else if status == "ACTIVE" {
        "Connected"
    } else {
        match status {
            "EXPIRED" => "Sign-in expired",
            "REVOKED" => "Access revoked",
            "FAILED" => "Sign-in failed",
            "DISABLED" => "Disabled",
            "INACTIVE" => "Not active",
            "UNAVAILABLE" | "" => "Unavailable",
            _ => "Not connected",
        }
    };
    let confirming = s.flags.contains(&format!("confirm-app-{toolkit}"));
    let disconnectable = status == "ACTIVE";
    let inventory_uncertain =
        s.settings_pending.contains("connections") || s.settings_errors.contains_key("connections");
    let control = if confirming && !pending && disconnectable {
        rune::el()
            .size(32.0, 32.0)
            .key(format!("disconnect-slot-{toolkit}"))
            .a11y_hidden()
    } else if !pending && disconnectable {
        let id = toolkit.clone();
        icon_control(
            s,
            t,
            format!("disconnect-{toolkit}"),
            if disconnect_error.is_some() {
                format!("Retry disconnecting {name}")
            } else {
                format!("Disconnect {name}")
            },
            if disconnect_error.is_some() {
                "rotate-ccw"
            } else {
                "unplug"
            },
            crate::theme::ICON_OPEN,
        )
        .disabled(s.busy || inventory_uncertain)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if s.busy
                || s.settings_pending.contains("connections")
                || s.settings_errors.contains_key("connections")
                || s.doc("connections")["statuses"][&id] != "ACTIVE"
            {
                return;
            }
            crate::tool_connections::confirm_only(s, format!("confirm-app-{id}"));
            tx.focus(format!("cancel-disconnect-{id}"), true);
        })
    } else if disconnecting {
        rune::el()
            .size(32.0, 32.0)
            .key(format!("disconnect-pending-{toolkit}"))
            .a11y_hidden()
    } else if !pending && error.is_none() && (status == "UNAVAILABLE" || status.is_empty()) {
        rune::el().size(32.0, 32.0).key(format!("status-{toolkit}"))
    } else {
        let clip = if pending {
            "refresh-cw"
        } else if error.is_some() {
            "rotate-ccw"
        } else if resume {
            "external-link"
        } else {
            "plug"
        };
        let title = if pending {
            "Connecting"
        } else if error.is_some() {
            "Retry"
        } else if resume {
            "Continue"
        } else {
            "Connect"
        };
        let action_key = format!("connect-{toolkit}");
        let toolkit = toolkit.clone();
        icon_control(
            s,
            t,
            action_key.clone(),
            format!("{title} {name} sign-in"),
            clip,
            crate::theme::ICON_OPEN,
        )
        .disabled(s.busy || pending || inventory_uncertain)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if s.busy
                || s.settings_pending.contains("connections")
                || s.settings_errors.contains_key("connections")
                || s.doc("connections")["statuses"][&toolkit] == "ACTIVE"
            {
                return;
            }
            cue(s, tx, action_key.clone(), "refresh-cw");
            let row_scope = format!("connection-{toolkit}");
            s.settings_errors.remove(&format!("disconnect-{row_scope}"));
            s.mutate_scoped(
                Method::POST,
                format!("connections/{toolkit}/connect"),
                // Reuse an unfinished link when it exists; never replace an
                // account that became active since the catalog was fetched.
                Some(json!({"resume":true,"refresh":true})),
                None,
                Some(row_scope.clone()),
                move |s, doc, tx| {
                    let url = string(&doc, "url");
                    if !url.starts_with("https://") || tx.open_url_redacted(url).is_err() {
                        s.settings_errors
                            .insert(row_scope, "Couldn’t open sign-in. Try again.".into());
                    }
                    crate::tool_connections::reload_resource(s, "connections");
                },
            );
        })
    };
    let description = if detail == "Not connected" && !description.trim().is_empty() {
        description
    } else {
        detail
    };
    let visible_error = error.filter(|_| !pending);
    let status_text = if s.settings_errors.contains_key("connections")
        && !pending
        && visible_error.is_none()
        && status == "ACTIVE"
    {
        "Last known: connected"
    } else {
        visible_error.map_or(description, String::as_str)
    };
    let status_label = label(
        status_text,
        DETAIL,
        if visible_error.is_some() {
            t.error
        } else {
            t.secondary
        },
    )
    .key(if visible_error.is_some() {
        format!("error-{toolkit}")
    } else {
        format!("app-status-{toolkit}")
    })
    .w_full()
    .min_w(0.0);
    let status_label = if visible_error.is_some() {
        status_label
            .wrap_anywhere()
            .max_lines(3)
            .help_when_truncated(status_text)
    } else {
        status_label.truncate().help_when_truncated(status_text)
    };
    let installed = s.flags.contains("tools-installed");
    let mark = crate::tool_logos::visual(s, &toolkit, t);
    // In Browse, names are catalog identities, not captions for actions. Never
    // remove a searchable name just because its image has finished loading.
    // Preserve the user's logo-only preference for familiar installed apps.
    let logo_only = installed
        && matches!(toolkit.as_str(), "gmail" | "calendar")
        && mark.is_some()
        && visible_error.is_none();
    let mark = row()
        .key(format!("app-mark-{toolkit}"))
        .size(32.0, 32.0)
        .shrink_by(0.0)
        .center()
        .help(name.clone())
        .label(name.clone())
        .child(mark.unwrap_or_else(|| {
            row()
                .size(32.0, 32.0)
                .radius(8.0)
                .fill(t.card)
                .border(0.5, t.card_border)
                .center()
                .child(crate::theme::catalog_icon("app-window", 16.0, t.muted))
        }));
    let mark = if logo_only { mark } else { mark.a11y_hidden() };
    let copy = col()
        .key(format!("app-copy-{toolkit}"))
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .children((!logo_only).then(|| {
            label(&name, ROW, t.row_ink)
                .key(format!("app-name-{toolkit}"))
                .w_full()
                .min_w(0.0)
                .truncate()
                .help_when_truncated(name.clone())
        }))
        .child(status_label);
    let app_row = row()
        .key(format!("app-row-{toolkit}"))
        .w_full()
        .min_h(56.0)
        .radius(8.0)
        .px(16.0)
        .py(6.0)
        .items_center()
        .gap(10.0)
        .hover_fill(t.hover)
        .child(mark)
        .child(copy)
        .child(control.shrink_by(0.0));
    col()
        .key(format!("app-{toolkit}"))
        .w_full()
        .child(app_row)
        .children((confirming && !pending && disconnectable).then(|| {
            let id = toolkit.clone();
            let cancel = id.clone();
            row()
                .key(format!("confirm-{toolkit}"))
                .w_full()
                .px(16.0)
                .pb(8.0)
                .gap(8.0)
                .items_center()
                .child(
                    label("Disconnect this account?", DETAIL, t.secondary)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere(),
                )
                .child(
                    icon_control(
                        s,
                        t,
                        format!("cancel-disconnect-{toolkit}"),
                        "Cancel disconnect",
                        "x",
                        crate::theme::ICON_CLOSE,
                    )
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        s.flags.remove(&format!("confirm-app-{cancel}"));
                        tx.focus(format!("disconnect-{cancel}"), true);
                    }),
                )
                .child(
                    button("Disconnect", t, false)
                        .radius(6.0)
                        .press_on_return()
                        .disabled(s.busy || inventory_uncertain)
                        .on_press(move |s: &mut State| {
                            if s.busy
                                || s.settings_pending.contains("connections")
                                || s.settings_errors.contains_key("connections")
                                || s.doc("connections")["statuses"][&id] != "ACTIVE"
                                || !s.flags.remove(&format!("confirm-app-{id}"))
                            {
                                return;
                            }
                            let scope = format!("disconnect-connection-{id}");
                            s.settings_errors.remove(&format!("connection-{id}"));
                            let id = id.clone();
                            s.mutate_scoped(
                                Method::POST,
                                format!("connections/{id}/disconnect"),
                                None,
                                None,
                                Some(scope),
                                move |s, doc, _| {
                                    if doc["disconnected"] == true {
                                        if let Some(connections) = s.docs.get_mut("connections") {
                                            connections["statuses"][&id] = json!("DISCONNECTED");
                                        }
                                    } else {
                                        s.settings_errors.insert(
                                        format!("disconnect-connection-{id}"),
                                        "Couldn’t confirm the disconnect. Refresh or try again."
                                            .into(),
                                    );
                                    }
                                    crate::tool_connections::reload_resource(s, "connections");
                                },
                            );
                        }),
                )
        }))
        .on_key_preview(move |s: &mut State, event, tx| {
            if event.key == rune::Key::Escape
                && !s.busy
                && s.flags.remove(&format!("confirm-app-{toolkit}"))
            {
                tx.focus(format!("disconnect-{toolkit}"), true);
                true
            } else {
                false
            }
        })
}

fn integrations(s: &State, t: Theme) -> El {
    crate::tool_connections::view(s, t)
}

pub(crate) fn clear_tool_editor(s: &mut State) {
    crate::tool_connections::clear_editor(s);
}

fn memory(s: &State, t: Theme) -> El {
    const PREVIEW_COUNT: usize = 12;
    const MORE: &str = "memory-show-all";
    let mut seen = std::collections::HashSet::new();
    let entries: Vec<_> = s
        .snapshot
        .transcript
        .iter()
        .rev()
        .flat_map(|turn| &turn.memory_used)
        .filter(|entry| {
            let id = string(entry, "id");
            let text = string(entry, "text").trim();
            !id.is_empty() && !text.is_empty() && seen.insert(id)
        })
        .collect();
    if entries.is_empty() {
        return col()
            .w_full()
            .center()
            .gap(12.0)
            .py(48.0)
            .child(label("No memories used yet", ROW_TITLE, t.ink).key("memory-empty"));
    }
    let show_all = s.flags.contains(MORE);
    let count = if show_all {
        entries.len()
    } else {
        PREVIEW_COUNT
    };
    let rows = entries.iter().take(count).map(|entry| {
        let id = string(entry, "id");
        let text = string(entry, "text").trim();
        let scope = string(entry, "scope").trim();
        let source = string(entry, "source").trim();
        let scope_label = match scope {
            "" => String::new(),
            "global" => "All tasks".into(),
            value if value.starts_with("skill:") => {
                format!(
                    "For {}",
                    value.trim_start_matches("skill:").replace(['-', '_'], " ")
                )
            }
            other => format!("Scope: {other}"),
        };
        let source_label = match source {
            "" => String::new(),
            "explicit" => "Saved on request".into(),
            "learned" => "Learned from use".into(),
            other => format!("Source: {other}"),
        };
        let mut note = col()
            .key(format!("memory-{id}"))
            .w_full()
            .gap(4.0)
            .px(16.0)
            .py(8.0)
            .child(
                paragraph(text, t.ink)
                    .key(format!("memory-body-{id}"))
                    .w_full()
                    .wrap_anywhere()
                    .selectable(true),
            );
        if !scope_label.is_empty() || !source_label.is_empty() {
            note = note.child(
                row()
                    .key(format!("memory-provenance-{id}"))
                    .w_full()
                    .gap(8.0)
                    .flex_wrap()
                    .children(
                        [
                            (scope_label, format!("Scope: {scope}")),
                            (source_label, format!("Source: {source}")),
                        ]
                        .into_iter()
                        .filter(|(value, _)| !value.is_empty())
                        .map(|(value, hint)| {
                            label(value, META, t.secondary).wrap_anywhere().help(hint)
                        }),
                    ),
            );
        }
        note
    });
    let mut view = col()
        .w_full()
        .gap(8.0)
        .child(label("Used in this conversation", ROW_TITLE, t.ink))
        .child(group(rows, t));
    if entries.len() > PREVIEW_COUNT {
        view = view.child(
            crate::theme::inline(if show_all { "Show less" } else { "Show more" }, t)
                .key(MORE)
                .expanded(show_all)
                .press_on_return()
                .on_press(|st: &mut State| {
                    if !st.flags.remove(MORE) {
                        st.flags.insert(MORE.into());
                    }
                }),
        );
    }
    view
}

fn computers(s: &State, t: Theme) -> El {
    let doc = s.doc("macs");
    let machines = items(&doc["macs"]);
    let error = s.settings_errors.get("macs");
    let pending = s.settings_pending.contains("macs");
    let stale = error.is_some() || pending;
    let pane = col()
        .w_full()
        .gap(8.0)
        .children(error.map(|error| {
            label(error, DETAIL, t.error)
                .key("computers-refresh-error")
                .w_full()
                .px(16.0)
                .wrap_anywhere()
        }))
        .children(
            ((pending || doc.is_null()) && error.is_none() && machines.is_empty())
                .then(|| label("Loading…", DETAIL, t.secondary).px(16.0)),
        );
    if machines.is_empty() {
        return pane.children(
            (!doc.is_null() && !stale)
                .then(|| label("No paired computers.", DETAIL, t.secondary).px(16.0)),
        );
    }
    pane.child(group(
        machines.iter().map(|machine| {
            let connected = machine["online"].as_bool();
            let name = string(machine, "name");
            pair(
                if name.trim().is_empty() {
                    "Unnamed computer"
                } else {
                    name
                },
                "",
                row()
                    .items_center()
                    .gap(7.0)
                    .child(dot(
                        if connected == Some(true) && !stale {
                            t.good
                        } else {
                            t.muted
                        },
                        6.0,
                    ))
                    .child(label(
                        match (stale, connected) {
                            (true, Some(true)) => "Last seen online",
                            (true, Some(false)) => "Last seen offline",
                            (false, Some(true)) => "Online",
                            (false, Some(false)) => "Offline",
                            (_, None) => "Status unknown",
                        },
                        META,
                        t.secondary,
                    )),
                t,
            )
            .key(string(machine, "id"))
        }),
        t,
    ))
}

pub fn preview(s: &mut State) {
    crate::home::preview(s);
    s.page = Page::Settings;
    s.tab = Tab::General;
    s.docs.insert(
        "runtime",
        json!({"mode":"accounts","approval_mode":"strict"}),
    );
    s.docs.insert(
        "settings",
        json!({
            "owner_name":"Alex",
            "appearance":{"theme":"studio","mode":"light"}
        }),
    );
}

pub fn preview_integrations(s: &mut State) {
    preview_permissions(s);
    s.tab = Tab::Integrations;
    s.docs.insert(
        "settings",
        json!({"appearance":{"theme":"studio","mode":"dark"}}),
    );
    s.docs.insert("runtime", json!({"mode":"live"}));
    s.docs.insert(
        "connections",
        json!({"statuses":{"gmail":"DISCONNECTED","calendar":"CONNECT_REQUESTED"}}),
    );
    s.docs.insert("onboarding", json!({"keys":{
        "COMPOSIO_API_KEY":{"group":"integration","label":"Composio","description":"Gmail, Calendar, and app integrations"},
        "EXA_API_KEY":{"group":"integration","label":"Exa","description":"Web search and webpage reading"}
    }}));
}

pub fn preview_appearance(s: &mut State) {
    preview(s);
    s.tab = Tab::Appearance;
    s.docs.get_mut("settings").expect("sample settings")["appearance"]["mode"] = json!("system");
}

pub fn preview_permissions(s: &mut State) {
    preview(s);
    s.tab = Tab::Permissions;
    s.docs.insert("grants", json!({"tools":[]}));
}

pub fn preview_memory(s: &mut State) {
    preview(s);
    s.tab = Tab::Memory;
    s.snapshot.transcript = serde_json::from_value(json!([
        {"role":"assistant","text":"", "memory_used":[
            {"id":"handoff-date","text":"Northwind handoff scheduled for Dec 11"},
            {"id":"draft-style","text":"Draft emails in concise plain text"}
        ]}
    ]))
    .expect("sample settings memory");
}

pub fn gate_preview(s: &mut State, scene: &str, dark: bool) {
    match scene {
        "general" => preview(s),
        "appearance" => preview_appearance(s),
        "accounts" => {
            crate::onboarding::preview(s, "accounts");
            s.setup_step = crate::onboarding::SetupStep::Key("MISTRAL_API_KEY".into());
            s.fields.insert(
                "MISTRAL_API_KEY".into(),
                rune::TextEdit::new("synthetic-demo-only").secure(),
            );
            s.settings_errors.insert(
                "MISTRAL_API_KEY".into(),
                "Bud couldn’t verify this key. Check it and try again.".into(),
            );
        }
        "integrations" => {
            preview_integrations(s);
            #[cfg(debug_assertions)]
            if std::env::var_os("BUD_PREVIEW_LOGOS").is_some() {
                s.store("connections/catalog", json!({"apps":[
                    {"toolkit":"gmail","name":"Gmail","logo_url":"https://logos.composio.dev/api/gmail"},
                    {"toolkit":"googlecalendar","name":"Google Calendar","logo_url":"https://logos.composio.dev/api/googlecalendar"}
                ],"query":""}));
            }
            s.settings_errors.insert(
                "connection-gmail".into(),
                "Couldn’t connect Gmail. Try again.".into(),
            );
        }
        _ => unreachable!(),
    }
    s.docs.entry("settings").or_insert_with(|| json!({}))["appearance"]["mode"] =
        json!(if dark { "dark" } else { "light" });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Env;

    #[test]
    #[ignore = "opt-in native settings state capture, synthetic fixture only"]
    fn capture_round2_settings_matrix() {
        let dir = std::path::PathBuf::from(
            std::env::var_os("BUD_SETTINGS_QA_DIR").expect("set BUD_SETTINGS_QA_DIR"),
        );
        std::fs::create_dir_all(&dir).unwrap();
        for size in [(720u32, 510u32), (1120, 780)] {
            for mode in ["light", "dark"] {
                let mut rt=crate::app().init(move || {
                    let mut s=State::default();
                    preview(&mut s);
                    s.docs.get_mut("settings").unwrap()["appearance"]["mode"]=json!(mode);
                    s.docs.remove("runtime");
                    s.docs.insert("grants",json!({"tools":["calendar.read","GMAIL_ARCHIVE_THREAD","workspace_create","CUSTOM_SEARCH_INTERNATIONAL_RESEARCH_AND_EXPERIMENTAL_DEVELOPMENT_DATABASE_WITH_A_LONG_NAME"]}));
                    s.docs.insert("macs",json!({"macs":[{"id":"fixture1","name":"Aleksandra Wiśniewska-Kowalczyk’s MacBook Pro — International Research Lab","online":true},{"id":"fixture2","name":"Jo’s Mac","online":false}]}));
                    s
                }).headless_runtime((size.0 as f32,size.1 as f32),Env::default());
                rt.set_system_reduced_motion(true);
                rt.set_renderer_kind(rune::RendererKind::Cpu);
                rune::render::cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
                rt.frame(0.);
                let capture = |rt: &mut rune::Runtime<State>, tag: &str| {
                    rt.settle_all();
                    rt.frame(0.);
                    let pixels = crate::paint_cpu_frame(rt, size).unwrap();
                    std::fs::write(dir.join(format!("{tag}-{mode}-{}.rgba", size.0)), pixels)
                        .unwrap();
                };
                capture(&mut rt, "approval-loading");
                rt.update(|s, _| {
                    s.settings_errors
                        .insert("runtime".into(), "Couldn’t load approval settings.".into());
                });
                capture(&mut rt, "approval-unavailable");
                rt.update(|s, _| {
                    s.settings_errors.remove("runtime");
                    s.docs.insert("runtime", json!({"approval_mode":"strict"}));
                });
                capture(&mut rt, "approval-ready");
                rt.click("owner-name");
                rt.key(rune::KeyEvent {
                    key: rune::Key::End,
                    mods: Default::default(),
                });
                rt.paste(" Lee");
                rt.ime(rune::Ime::Preedit("王".into(), None, Vec::new()));
                capture(&mut rt, "profile-preedit");
                rt.ime(rune::Ime::Preedit(String::new(), None, Vec::new()));
                rt.key(rune::KeyEvent {
                    key: rune::Key::Escape,
                    mods: Default::default(),
                });
                rt.click("Permissions");
                capture(&mut rt, "permissions-populated");
                rt.update(|s, _| {
                    s.settings_errors
                        .insert("grants".into(), "Could not reach the Bud server.".into());
                    s.settings_errors.insert(
                        "revoke-GMAIL_ARCHIVE_THREAD".into(),
                        "Bud couldn’t complete the request.".into(),
                    );
                });
                capture(&mut rt, "permissions-unavailable");
                rt.click("permissions-computers");
                capture(&mut rt, "computers-populated");
                rt.update(|s, _| {
                    s.settings_errors
                        .insert("macs".into(), "Could not reach the Bud server.".into());
                });
                capture(&mut rt, "computers-unavailable");
            }
        }
    }

    #[test]
    fn settings_hover_is_one_shot_across_the_row_and_inactive_rail_only() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s
            })
            .headless_runtime((1120., 780.), Env::default());
        rt.frame(0.);
        let ([x, y, w, h], _) = rt.presented("manage-accounts").unwrap();
        rt.pointer_move(x + 12., y + h / 2.);
        rt.frame(0.016);
        let end = *rt
            .state
            .settings_motion
            .get("manage-accounts")
            .expect("row entered");
        rt.pointer_move(x + w - 24., y + h / 2.);
        rt.frame(0.016);
        assert_eq!(rt.state.settings_motion.get("manage-accounts"), Some(&end));
        rt.frame(0.2);
        assert!(!rt.state.settings_motion.contains_key("manage-accounts"));
        rt.pointer_move(x + 180., y + h / 2.);
        rt.frame(0.016);
        assert!(!rt.state.settings_motion.contains_key("manage-accounts"));
        let ([sx, sy, sw, sh], _) = rt.presented("Settings").unwrap();
        rt.pointer_move(sx + sw / 2., sy + sh / 2.);
        rt.frame(0.016);
        assert!(!rt.state.settings_motion.contains_key("Settings"));
        rt.set_system_reduced_motion(true);
        rt.pointer_move(x + 12., y + h / 2.);
        rt.frame(0.016);
        assert!(
            rt.elements()
                .iter()
                .all(|e| e.key.as_deref() != Some("settings-motion"))
        );
    }
    #[test]
    fn stale_connection_cue_cannot_replay_as_retry() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_integrations(&mut s);
                s
            })
            .headless_runtime((720., 510.), Env::default());
        rt.frame(0.);
        rt.update(|s, tx| {
            s.docs.get_mut("connections").unwrap()["statuses"]["gmail"] =
                json!("CONNECT_REQUESTED");
            cue(s, tx, "connect-gmail", "external-link");
        });
        rt.frame(0.016);
        assert!(motion_active(&rt.state, "connect-gmail", "external-link"));
        assert!(rt.find("settings-motion").is_some());
        rt.update(|s, _| {
            s.settings_errors
                .insert("connection-gmail".into(), "Sign-in failed".into());
        });
        rt.frame(0.016);
        assert!(!motion_active(&rt.state, "connect-gmail", "rotate-ccw"));
        assert!(rt.find("settings-motion").is_none());
        rt.update(|s, tx| {
            s.settings_pending.insert("connection-gmail".into());
            cue(s, tx, "connect-gmail", "refresh-cw");
        });
        rt.frame(0.016);
        assert!(rt.find("settings-motion").is_some());
        rt.update(|s, _| {
            s.settings_pending.remove("connection-gmail");
        });
        rt.frame(0.016);
        assert!(rt.find("settings-motion").is_none());
    }

    #[test]
    fn refresh_motion_stops_as_soon_as_request_completes() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_integrations(&mut s);
                s
            })
            .headless_runtime((720., 510.), Env::default());
        rt.frame(0.);
        rt.update(|s, tx| {
            s.settings_pending.insert("connections".into());
            cue(s, tx, "refresh-connections", "refresh-cw");
        });
        rt.frame(0.016);
        assert!(motion_active(
            &rt.state,
            "refresh-connections",
            "refresh-cw"
        ));
        assert!(rt.find("settings-motion").is_some());
        rt.update(|s, _| {
            s.settings_pending.remove("connections");
        });
        rt.frame(0.016);
        assert!(!motion_active(
            &rt.state,
            "refresh-connections",
            "refresh-cw"
        ));
        assert!(rt.find("settings-motion").is_none());
    }

    #[test]
    fn settings_rail_only_animates_on_inactive_press() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s.page = Page::Home;
                s
            })
            .headless_runtime((720., 510.), Env::default());
        rt.frame(0.);
        let ([x, y, w, h], _) = rt.presented("Settings").unwrap();
        rt.pointer_move(x + w / 2., y + h / 2.);
        rt.frame(0.016);
        assert!(!rt.state.settings_motion.contains_key("Settings"));
        rt.pointer_down(x + w / 2., y + h / 2.);
        rt.pointer_up(x + w / 2., y + h / 2.);
        rt.frame(0.016);
        assert!(rt.state.page == Page::Settings);
        assert!(rt.state.settings_motion.contains_key("Settings"));
        rt.frame(0.3);
        rt.pointer_down(x + w / 2., y + h / 2.);
        rt.pointer_up(x + w / 2., y + h / 2.);
        rt.frame(0.016);
        assert!(!rt.state.settings_motion.contains_key("Settings"));
    }

    #[test]
    fn approved_settings_gate_keeps_width_and_secure_errors_in_scope() {
        for size in [(720., 510.), (1120., 780.)] {
            for dark in [false, true] {
                for scene in ["general", "appearance", "accounts", "integrations"] {
                    let mut rt = crate::app()
                        .init(move || {
                            let mut s = State::default();
                            gate_preview(&mut s, scene, dark);
                            s
                        })
                        .headless_runtime(size, Env::default());
                    rt.set_system_reduced_motion(true);
                    rt.frame(0.);
                    let key = if scene == "accounts" {
                        "accounts-grid"
                    } else {
                        "settings-grid"
                    };
                    let ([x, _, w, _], _) = rt.presented(key).unwrap();
                    assert!((w - 592.).abs() < 0.5);
                    assert!((x - (52. + (size.0 - 60. - 592.) / 2.)).abs() < 0.6);
                    if scene == "accounts" {
                        assert!(rt.find("api-key-error").is_some());
                        assert!(rt.find("error").is_none());
                        assert!(rt.find("settings-tabs").is_none());
                        let ([ex, _, ew, _], _) = rt.presented("MISTRAL_API_KEY").unwrap();
                        assert!(ex + ew <= x + w - 16.);
                    } else if scene == "integrations" {
                        assert!(rt.find("error-gmail").is_some());
                        assert!(rt.find("connect-gmail").is_some());
                        assert!(rt.find("settings-tabs").is_none());
                        assert!(rt.find("error").is_none());
                    }
                    assert!(rt.duplicate_keys().is_empty());
                }
            }
        }
    }

    #[test]
    fn connected_apps_escape_clears_unsaved_secret_and_returns_focus() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_integrations(&mut s);
                s
            })
            .headless_runtime((720., 510.), Env::default());
        rt.frame(0.);
        rt.click("select-COMPOSIO_API_KEY");
        for key in [rune::Key::Text("not-a-live-key".into()), rune::Key::Escape] {
            rt.key(rune::KeyEvent {
                key,
                mods: rune::Mods::default(),
            });
            rt.frame(0.016);
        }
        assert!(rt.find("COMPOSIO_API_KEY").is_none());
        assert!(rt.state.field("COMPOSIO_API_KEY").is_empty());
        assert_eq!(rt.presented_focus_key(), Some("select-COMPOSIO_API_KEY"));
    }

    #[test]
    fn provider_editor_cannot_open_while_an_account_action_is_pending() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_integrations(&mut s);
                s.busy = true;
                s
            })
            .headless_runtime((720., 510.), Env::default());
        rt.frame(0.);
        rt.click("select-COMPOSIO_API_KEY");
        assert!(rt.find("COMPOSIO_API_KEY").is_none());
    }

    #[test]
    fn appearance_uses_one_nearby_value_column_at_compact_and_wide_sizes() {
        for width in [720.0, 1560.0] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview_appearance(&mut s);
                    s
                })
                .headless_runtime((width, 640.), Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.);
            let ([pane_x, _, pane_w, _], _) = rt.presented("appearance-tab").unwrap();
            let ([mode_x, _, mode_w, _], _) = rt.presented("appearance-mode").unwrap();
            let ([theme_x, _, theme_w, _], _) = rt.presented("appearance-theme").unwrap();
            assert!((mode_x + mode_w - theme_x - theme_w).abs() < 0.5);
            assert!((mode_x + mode_w - (pane_x + pane_w - 16.)).abs() < 1.5);
            assert!(mode_x + mode_w <= pane_x + pane_w + 0.5);
        }
    }

    #[test]
    fn appearance_commit_failure_retains_selection_and_retry_persists() {
        let path = std::env::temp_dir().join(format!("bud-appearance-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        let state_path = path.clone();
        let mut rt = crate::app()
            .init(move || {
                let mut s = State::default();
                preview_appearance(&mut s);
                s.load_ui_state(state_path);
                s
            })
            .headless_runtime((720., 510.), Env::default());
        rt.frame(0.);
        rt.click("theme-next");
        rt.frame(0.);
        assert_eq!(rt.state.doc("settings")["appearance"]["theme"], "studio");
        assert!(rt.state.settings_errors.contains_key("appearance-theme"));
        assert!(!motion_active(&rt.state, "theme-next", "chevron-right"));
        assert!(rt.find("appearance-error").is_some());

        std::fs::remove_dir(&path).unwrap();
        rt.click("theme-next");
        rt.frame(0.);
        assert_eq!(rt.state.doc("settings")["appearance"]["theme"], "stone");
        assert!(!rt.state.settings_errors.contains_key("appearance-theme"));
        let mut reloaded = State::default();
        reloaded.load_ui_state(path.clone());
        assert_eq!(reloaded.doc("settings")["appearance"]["theme"], "stone");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn appearance_carousels_cycle_wrap_and_keep_their_hit_targets_stable() {
        for reduced in [false, true] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview_appearance(&mut s);
                    s
                })
                .headless_runtime((720., 510.), Env::default());
            rt.set_system_reduced_motion(reduced);
            rt.frame(0.);
            let initial = rt.presented("backdrop-next").unwrap().0;
            assert!(rt.find("appearance-preview-backdrop-plain").is_some());
            assert!(rt.find("workspace-backdrop").is_none());
            for (_, selected) in crate::backdrop::OPTIONS.iter().skip(1) {
                rt.click("backdrop-next");
                rt.frame(0.);
                rt.settle_all();
                assert_eq!(
                    rt.state.doc("settings")["appearance"]["backdrop"],
                    *selected
                );
                assert!(
                    rt.find(&format!("appearance-preview-backdrop-{selected}"))
                        .is_some()
                );
                assert!(rt.find("workspace-backdrop").is_some());
                assert_eq!(rt.presented("backdrop-next").unwrap().0, initial);
            }
            rt.click("backdrop-next");
            rt.frame(0.);
            rt.settle_all();
            assert_eq!(rt.state.doc("settings")["appearance"]["backdrop"], "plain");
            assert!(rt.find("workspace-backdrop").is_none());
            rt.click("backdrop-previous");
            rt.frame(0.);
            rt.settle_all();
            assert_eq!(rt.state.doc("settings")["appearance"]["backdrop"], "fluted");
            rt.click("theme-next");
            rt.frame(0.);
            rt.settle_all();
            assert_eq!(rt.state.doc("settings")["appearance"]["theme"], "stone");
            rt.click("theme-previous");
            rt.frame(0.);
            rt.settle_all();
            assert_eq!(rt.state.doc("settings")["appearance"]["theme"], "studio");
            assert_eq!(rt.state.doc("settings")["appearance"]["backdrop"], "fluted");
        }
    }

    #[test]
    fn connected_apps_aligns_actions_and_keeps_the_key_editor_inside_its_column() {
        for width in [720.0, 1560.0] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview_integrations(&mut s);
                    s
                })
                .headless_runtime((width, 640.), Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.);
            let ([x, _, pane_w, _], _) = rt.presented("integrations-tab").unwrap();
            assert!(pane_w <= 592.1 && x + pane_w <= width);
            let right = |rt: &rune::Runtime<State>, key| {
                let ([x, _, w, _], _) = rt.presented(key).unwrap();
                x + w
            };
            let trail = right(&rt, "connect-gmail");
            assert!((trail - right(&rt, "connect-calendar")).abs() < 1.);
            assert!((trail - right(&rt, "select-COMPOSIO_API_KEY")).abs() < 1.);
            rt.click("select-COMPOSIO_API_KEY");
            assert_eq!(rt.presented_focus_key(), Some("COMPOSIO_API_KEY"));
            assert!(right(&rt, "COMPOSIO_API_KEY") <= trail + 0.5);
            rt.click("Cancel");
            assert!(rt.find("COMPOSIO_API_KEY").is_none());
            assert!(rt.find("select-EXA_API_KEY").is_some());
        }
    }

    #[test]
    fn disconnect_is_explicit_and_cancel_restores_the_same_control() {
        for reduced in [false, true] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview_integrations(&mut s);
                    s.docs.insert(
                        "connections",
                        json!({"statuses":{"gmail":"ACTIVE","calendar":"CONNECT_REQUESTED"}}),
                    );
                    s
                })
                .headless_runtime((720., 510.), Env::default());
            rt.set_system_reduced_motion(reduced);
            rt.frame(0.);
            let ([x, y, w, h], _) = rt.presented("disconnect-gmail").unwrap();
            rt.pointer_move(x + w / 2., y + h / 2.);
            rt.frame(0.016);
            assert!(!rt.state.settings_motion.contains_key("disconnect-gmail"));
            rt.frame(0.25);
            assert!(!rt.state.settings_motion.contains_key("disconnect-gmail"));
            rt.click("disconnect-gmail");
            rt.frame(0.);
            assert_eq!(rt.presented_focus_key(), Some("cancel-disconnect-gmail"));
            assert!(rt.find("disconnect-gmail").is_none());
            assert_eq!(rt.state.doc("connections")["statuses"]["gmail"], "ACTIVE");
            rt.click("cancel-disconnect-gmail");
            rt.frame(0.);
            assert_eq!(rt.presented_focus_key(), Some("disconnect-gmail"));
            assert!(rt.find("confirm-gmail").is_none());
            assert_eq!(rt.state.doc("connections")["statuses"]["gmail"], "ACTIVE");
        }
    }

    #[test]
    fn connection_refresh_does_not_shift_keys_or_change_hit_locations() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_integrations(&mut s);
                let _ = s.docs.remove("connections");
                s
            })
            .headless_runtime((720., 510.), Env::default());
        rt.frame(0.);
        let key = rt.presented("select-COMPOSIO_API_KEY").unwrap().0;
        let refresh = rt.presented("refresh-connections").unwrap().0;
        rt.update(|s, _| {
            s.docs.insert(
                "connections",
                json!({"statuses":{
                    "gmail":"ACTIVE","calendar":"CONNECT_REQUESTED"
                }}),
            );
        });
        rt.frame(0.1);
        assert_eq!(rt.presented("select-COMPOSIO_API_KEY").unwrap().0, key);
        assert_eq!(rt.presented("refresh-connections").unwrap().0, refresh);
        assert!(rt.find("connect-calendar").is_some());
    }

    #[test]
    fn connection_key_form_survives_rapid_tab_switching() {
        for reduced_motion in [false, true] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview_integrations(&mut s);
                    s
                })
                .headless_runtime((720., 510.), Env::default());
            rt.set_system_reduced_motion(reduced_motion);
            rt.frame(0.);
            for i in 0..5 {
                rt.click("select-COMPOSIO_API_KEY");
                rt.frame(i as f64 * 0.025 + 0.008);
                assert_eq!(rt.presented_focus_key(), Some("COMPOSIO_API_KEY"));
                rt.click("Cancel");
                rt.click("settings-subsection-back");
                rt.click("Appearance");
                assert!(rt.find("COMPOSIO_API_KEY").is_none());
                rt.click("Permissions");
                rt.click("permissions-integrations");
            }
            assert!(rt.find("select-COMPOSIO_API_KEY").is_some());
        }
    }
    #[test]
    fn subsection_navigation_preserves_keyboard_focus_at_minimum_width() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_permissions(&mut s);
                s.docs.insert(
                    "connections",
                    json!({"statuses":{"calendar":"CONNECT_REQUESTED"}}),
                );
                s
            })
            .headless_runtime((720.0, 510.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        let focused = |rt: &rune::Runtime<State>, key: &str| {
            rt.elements()
                .iter()
                .any(|part| part.key.as_deref() == Some(key) && part.focused)
        };
        rt.click("permissions-integrations");
        assert!(focused(&rt, "settings-subsection-back"));
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: rune::Mods::default(),
        });
        rt.frame(0.016);
        assert!(matches!(rt.state.tab, Tab::Permissions));
        assert!(focused(&rt, "permissions-integrations"));
    }

    #[test]
    fn settings_uses_short_rows_and_readable_form_width_at_both_sizes() {
        for size in [(720.0, 510.0), (1120.0, 780.0)] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview(&mut s);
                    s
                })
                .headless_runtime(size, Env::default());
            rt.frame(0.0);
            let ([left, _, width, _], _) = rt.presented("settings-grid").unwrap();
            let ([row_x, y, _, h], _) = rt.presented("Strict approvals").unwrap();
            let ([_, following, _, next_h], _) = rt.presented("manage-accounts").unwrap();
            let ([_, _, hit_w, hit_h], _) = rt.presented("manage-accounts").unwrap();
            assert!((left - row_x).abs() < 1.0 && (width - 592.0).abs() < 0.5);
            assert!((h - 44.0).abs() < 0.5 && (next_h - 44.0).abs() < 0.5);
            assert!((following - y - h - 0.5).abs() < 0.6);
            assert!(
                (hit_w - width).abs() <= 1.0 && (hit_h - 44.0).abs() < 0.5,
                "{hit_w} {hit_h}"
            );
            rt.click("Appearance");
            rt.click("Dark");
            assert!(rt.find("settings-tabs").is_some());
        }
    }

    #[test]
    fn memory_progressively_discloses_unique_readable_preferences() {
        for mode in ["light", "dark"] {
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    preview_memory(&mut s);
                    s.docs.get_mut("settings").unwrap()["appearance"]["mode"] = json!(mode);
                    let mut memories: Vec<_> = (0..15).map(|i| {
                        json!({"id":format!("note-{i}"),"text":format!("Research preference {i}"),
                            "scope":if i == 0 {"skill:attention-briefing"} else {"global"},
                            "source":if i == 0 {"explicit"} else {"learned"}})
                    }).collect();
                    memories.push(memories[0].clone());
                    s.snapshot.transcript = serde_json::from_value(json!([
                        {"role":"assistant","text":"","memory_used":memories}
                    ]))
                    .unwrap();
                    s
                })
                .headless_runtime((720.0, 510.0), rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            assert!(rt.find("memory-note-0").is_some());
            assert!(rt.find("memory-note-11").is_some());
            assert!(rt.find("memory-note-12").is_none());
            assert!(rt.find("memory-show-all").is_some());
            assert!(rt.find("memory-provenance-note-0").is_some());
            let labels = rt.accessibility_tree().nodes;
            assert!(
                labels
                    .iter()
                    .any(|(_, node)| node.value() == Some("For attention briefing")
                        || node.label() == Some("For attention briefing"))
            );
            assert!(
                labels
                    .iter()
                    .any(|(_, node)| node.value() == Some("Saved on request")
                        || node.label() == Some("Saved on request"))
            );
            assert!(!labels.iter().any(|(_, node)| {
                node.label()
                    .is_some_and(|label| label.contains("skill:attention-briefing"))
            }));
            if let Some(dir) = std::env::var_os("BUD_HOME_ROUTINES_QA_IMAGES") {
                let path =
                    std::path::PathBuf::from(dir).join(format!("memory-provenance-{mode}-720.png"));
                let pixels = crate::cpu_frame(&mut rt, (720, 510)).unwrap();
                rune::render::write_png(&path, 720, 510, &pixels).unwrap();
            }
            rt.update(|_, tx| tx.scroll_into_view("memory-show-all"));
            rt.frame(0.0);
            rt.click("memory-show-all");
            rt.frame(0.0);
            assert!(rt.find("memory-note-14").is_some());
            rt.update(|_, tx| tx.scroll_into_view("memory-show-all"));
            rt.frame(0.0);
            rt.click("memory-show-all");
            rt.frame(0.0);
            assert!(rt.find("memory-note-12").is_none());
        }
    }

    #[test]
    fn memory_notes_use_the_same_inset_as_other_settings_rows() {
        for size in [(720., 510.), (1120., 780.)] {
            for dark in [false, true] {
                let mut rt = crate::app()
                    .init(move || {
                        let mut s = State::default();
                        preview_memory(&mut s);
                        s.docs.get_mut("settings").unwrap()["appearance"]["mode"] =
                            json!(if dark { "dark" } else { "light" });
                        s
                    })
                    .headless_runtime(size, Env::default());
                rt.frame(0.);
                for id in ["handoff-date", "draft-style"] {
                    let ([row_x, _, row_w, _], _) = rt.presented(&format!("memory-{id}")).unwrap();
                    let ([body_x, _, body_w, _], _) =
                        rt.presented(&format!("memory-body-{id}")).unwrap();
                    assert!((body_x - row_x - 16.).abs() < 1.);
                    assert!(body_x + body_w <= row_x + row_w - 15.);
                }
            }
        }
    }

    #[test]
    fn profile_avatar_uses_bounded_unicode_initials_and_has_a_blank_fallback() {
        for (name, expected) in [
            ("", ""),
            ("  ", ""),
            ("  Sam   Lee ", "SL"),
            ("Jo", "J"),
            ("Aleksandra Wiśniewska-Kowalczyk", "AW"),
            ("Ólafur Darri Ólafsson", "ÓD"),
            ("王秀英", "王"),
            ("نور الهدى عبد الرحمن", "نا"),
            ("👩🏽‍💻 Priya", "P"),
            ("🦊", ""),
            ("ß", "S"),
        ] {
            assert_eq!(owner_initials(name), expected, "{name}");
        }
        for size in [(720., 510.), (1120., 780.)] {
            for mode in ["light", "dark"] {
                let mut rt = crate::app()
                    .init(move || {
                        let mut s = State::default();
                        preview(&mut s);
                        let doc = s.docs.get_mut("settings").unwrap();
                        doc["appearance"]["mode"] = json!(mode);
                        doc["owner_name"] = json!("");
                        s
                    })
                    .headless_runtime(size, Env::default());
                rt.set_system_reduced_motion(true);
                rt.frame(0.);
                assert!(rt.find("owner-unknown").is_some());
                let avatar = rt.presented("owner-avatar").unwrap().0;
                let input = rt.presented("owner-name").unwrap().0;
                assert_eq!((avatar[2], avatar[3]), (32., 32.));
                assert!((avatar[1] - input[1]).abs() < 0.5);
                assert!((input[0] - avatar[0] - avatar[2] - 8.).abs() < 0.5);
                assert!(rt.find("save-owner").is_none());
                for name in [
                    "Jo",
                    "Aleksandra Wiśniewska-Kowalczyk",
                    "王秀英",
                    "نور الهدى عبد الرحمن",
                    "👩🏽‍💻 Priya",
                ] {
                    rt.update(|s, _| {
                        s.docs.get_mut("settings").unwrap()["owner_name"] = json!(name);
                    });
                    rt.frame(0.);
                    assert_eq!(rt.presented("owner-avatar").unwrap().0, avatar);
                    assert_eq!(rt.presented("owner-name").unwrap().0, input);
                    assert!(rt.find("owner-initials").is_some());
                    assert!(rt.find("manage-accounts").is_some());
                    assert!(rt.duplicate_keys().is_empty());
                }
            }
        }
    }

    #[test]
    fn profile_failure_keeps_saved_identity_and_escape_discards_only_the_draft() {
        for size in [(720., 510.), (1120., 780.)] {
            let path = std::env::temp_dir()
                .join(format!("bud-profile-save-failure-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&path).unwrap();
            let broken_path = path.clone();
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    preview(&mut s);
                    s.load_ui_state(broken_path);
                    s.docs.get_mut("settings").unwrap()["owner_name"] = json!("Alex");
                    s
                })
                .headless_runtime(size, Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.);
            let avatar = rt.presented("owner-avatar").unwrap().0;
            let name = rt.presented("owner-name").unwrap().0;
            rt.update(|s, tx| {
                s.fields.insert(
                    "owner-name".into(),
                    rune::TextEdit::new("Aleksandra Wiśniewska-Kowalczyk"),
                );
                tx.focus("save-owner", true);
            });
            rt.frame(0.);
            assert_eq!(rt.presented("owner-name").unwrap().0, name);
            rt.click("save-owner");
            rt.frame(0.);
            assert!(rt.find("owner-name-error").is_some());
            assert_eq!(string(rt.state.doc("settings"), "owner_name"), "Alex");
            assert_eq!(
                rt.state.field("owner-name"),
                "Aleksandra Wiśniewska-Kowalczyk"
            );
            assert_eq!(rt.presented("owner-avatar").unwrap().0, avatar);
            let error = rt.presented("owner-name-error").unwrap().0;
            let error_element = rt
                .elements()
                .into_iter()
                .find(|part| part.key.as_deref() == Some("owner-name-error"))
                .unwrap();
            assert!((error_element.rect[0] + error_element.inset[0] - name[0]).abs() < 1.);
            assert!(error[1] >= name[1] + name[3]);
            rt.key(rune::KeyEvent {
                key: rune::Key::Escape,
                mods: Default::default(),
            });
            rt.frame(0.);
            // Rune may seed the restored field when focus returns; the
            // important invariant is that the unsaved name is discarded.
            assert!(
                rt.state
                    .fields
                    .get("owner-name")
                    .is_none_or(|edit| edit.text == "Alex")
            );
            assert!(rt.find("owner-name-error").is_none());
            assert!(rt.find("save-owner").is_none());
            assert_eq!(rt.presented_focus_key(), Some("owner-name"));
            assert_eq!(string(rt.state.doc("settings"), "owner_name"), "Alex");
            std::fs::remove_dir(&path).unwrap();
        }
    }

    #[test]
    fn approval_settings_loading_is_a_single_bounded_row() {
        for size in [(720., 510.), (1120., 780.)] {
            for mode in ["light", "dark"] {
                let mut rt = crate::app()
                    .init(move || {
                        let mut s = State::default();
                        preview(&mut s);
                        s.docs.remove("runtime");
                        s.docs.get_mut("settings").unwrap()["appearance"]["mode"] = json!(mode);
                        s
                    })
                    .headless_runtime(size, Env::default());
                rt.set_system_reduced_motion(true);
                rt.frame(0.);
                let label = rt
                    .elements()
                    .into_iter()
                    .find(|e| e.text.as_deref() == Some("Strict approvals"))
                    .unwrap();
                assert!(
                    label.rect[2] >= 100.,
                    "loading must not squeeze label into a single-glyph column"
                );
                assert!(label.rect[3] <= 24.);
                let refresh = rt.presented("refresh-runtime").unwrap().0;
                let nav = rt.presented("manage-accounts").unwrap().0;
                assert!(
                    nav[1] + nav[3] < size.1 - 8.,
                    "account access should remain visible during loading"
                );
                rt.update(|s, _| {
                    s.settings_errors
                        .insert("runtime".into(), "Couldn’t load approval settings.".into());
                });
                rt.frame(0.);
                assert_eq!(rt.presented("refresh-runtime").unwrap().0, refresh);
                assert_eq!(rt.presented("manage-accounts").unwrap().0, nav);
                assert!(
                    rt.elements()
                        .iter()
                        .any(|e| e.text.as_deref() == Some("Couldn’t load approval settings."))
                );
                rt.click("manage-accounts");
                assert!(rt.find("account-access-done").is_some());
                rt.click("account-access-done");
                rt.update(|s, _| {
                    s.docs.insert(
                        "runtime",
                        json!({"mode":"accounts","approval_mode":"strict"}),
                    );
                    s.settings_errors.remove("runtime");
                });
                rt.frame(0.);
                assert!(rt.find("change-approval-mode").is_some());
                assert!(rt.find("refresh-runtime").is_none());
                assert!(rt.duplicate_keys().is_empty());
            }
        }
    }

    #[test]
    fn profile_uses_real_keyboard_edits_and_persists_names_without_layout_shift() {
        let path =
            std::env::temp_dir().join(format!("bud-profile-stress-{}", uuid::Uuid::new_v4()));
        let state_path = path.clone();
        let mut rt = crate::app()
            .init(move || {
                let mut s = State::default();
                preview(&mut s);
                s.load_ui_state(state_path);
                s
            })
            .headless_runtime((720., 510.), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        let field = rt.presented("owner-name").unwrap().0;
        let avatar = rt.presented("owner-avatar").unwrap().0;
        let mut clock = 0.0;
        for (name, icon) in [
            ("🦊".to_owned(), "owner-unknown"),
            ("界".repeat(200), "owner-initials"),
            ("".to_owned(), "owner-unknown"),
        ] {
            rt.click("owner-name");
            rt.key(rune::KeyEvent {
                key: rune::Key::Command('a'),
                mods: rune::Mods {
                    cmd: true,
                    ..Default::default()
                },
            });
            if name.is_empty() {
                rt.key(rune::KeyEvent {
                    key: rune::Key::Backspace,
                    mods: Default::default(),
                });
            } else {
                rt.paste(&name);
            }
            rt.frame(clock);
            assert_eq!(rt.state.field("owner-name"), name);
            assert_eq!(rt.presented("owner-name").unwrap().0, field);
            rt.key(rune::KeyEvent {
                key: rune::Key::Enter,
                mods: Default::default(),
            });
            rt.frame(clock);
            assert_eq!(rt.presented_focus_key(), Some("owner-name"));
            assert_eq!(rt.presented("owner-name").unwrap().0, field);
            assert_eq!(rt.presented("owner-avatar").unwrap().0, avatar);
            assert!(rt.find(icon).is_some());
            clock += 0.3;
            rt.frame(clock);
            assert!(rt.find("save-owner").is_none());
            let mut fresh = State::default();
            fresh.load_ui_state(path.clone());
            assert_eq!(string(fresh.doc("settings"), "owner_name"), name);
            assert!(rt.duplicate_keys().is_empty());
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn saving_owner_name_returns_focus_to_the_persistent_input() {
        for size in [(720., 510.), (1120., 780.)] {
            let path =
                std::env::temp_dir().join(format!("bud-owner-focus-{}", uuid::Uuid::new_v4()));
            let state_path = path.clone();
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    preview(&mut s);
                    s.load_ui_state(state_path);
                    s
                })
                .headless_runtime(size, Env::default());
            rt.frame(0.);
            rt.click("owner-name");
            rt.paste(" test");
            rt.frame(0.);
            rt.key(rune::KeyEvent {
                key: rune::Key::Tab,
                mods: Default::default(),
            });
            rt.frame(0.);
            assert_eq!(rt.presented_focus_key(), Some("save-owner"));
            rt.key(rune::KeyEvent {
                key: rune::Key::Enter,
                mods: Default::default(),
            });
            rt.frame(0.);
            assert_eq!(rt.presented_focus_key(), Some("owner-name"));
            assert!(string(rt.state.doc("settings"), "owner_name").contains("test"));
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn profile_save_waits_for_native_ime_and_escape_cancels_only_the_candidate() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s
            })
            .headless_runtime((720.0, 510.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.click("owner-name");
        rt.key(rune::KeyEvent {
            key: rune::Key::End,
            mods: Default::default(),
        });
        rt.paste(" Lee");
        rt.ime(rune::Ime::Preedit("王".into(), None, Vec::new()));
        rt.frame(0.0);
        assert_eq!(rt.state.field("owner-name"), "Alex Lee");
        assert!(rt.state.field_is_composing("owner-name"));
        let save = rt
            .accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Save owner name") && node.is_disabled());
        assert!(
            save,
            "Save must be disabled while an IME candidate is uncommitted"
        );
        let ([x, y, w, h], _) = rt.presented("save-owner").unwrap();
        rt.pointer_down(x + w / 2., y + h / 2.);
        if rt.state.field_is_composing("owner-name") {
            rt.ime(rune::Ime::Commit("王".into()));
        }
        rt.frame(0.0);
        rt.pointer_up(x + w / 2., y + h / 2.);
        rt.frame(0.0);
        assert_eq!(
            string(rt.state.doc("settings"), "owner_name"),
            "Alex",
            "an inactive press must not adopt a later enabled handler"
        );
        rt.click("owner-name");
        rt.key(rune::KeyEvent {
            key: rune::Key::End,
            mods: Default::default(),
        });
        rt.ime(rune::Ime::Preedit("語".into(), None, Vec::new()));
        rt.frame(0.0);
        let committed = rt.state.field("owner-name").to_owned();
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: Default::default(),
        });
        rt.ime(rune::Ime::Preedit(String::new(), None, Vec::new()));
        rt.frame(0.0);
        assert_eq!(
            rt.state.field("owner-name"),
            committed,
            "Escape cancels the IME candidate, not all prior name edits"
        );
        rt.click("save-owner");
        rt.frame(0.0);
        assert_eq!(string(rt.state.doc("settings"), "owner_name"), committed);
    }

    #[test]
    fn approval_loading_to_ready_keeps_accounts_target_still() {
        for size in [(720., 510.), (1120., 780.)] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview(&mut s);
                    s.docs.remove("runtime");
                    s
                })
                .headless_runtime(size, Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            let nav = rt.presented("manage-accounts").unwrap().0;
            rt.update(|s, _| {
                s.docs.insert("runtime", json!({"approval_mode":"strict"}));
            });
            rt.frame(0.0);
            assert_eq!(
                rt.presented("manage-accounts").unwrap().0,
                nav,
                "loading uses the final row geometry"
            );
        }
    }

    #[test]
    fn name_save_only_appears_when_dirty_and_memory_has_no_duplicate_chat_control() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s);
                s
            })
            .headless_runtime((720., 510.), Env::default());
        rt.frame(0.);
        assert!(rt.find("save-owner").is_none());
        let original = rt.presented("owner-name").unwrap().0;
        rt.click("owner-name");
        rt.paste(" test");
        rt.frame(0.);
        assert!(rt.find("save-owner").is_some());
        assert_eq!(rt.presented("owner-name").unwrap().0, original);
        rt.click("Memory");
        assert!(rt.find("memory-empty").is_some());
        assert!(rt.find("Open chat").is_none());
        assert!(rt.find("Chat").is_some());
    }
    #[test]
    fn permission_names_are_readable_and_cached_failure_is_not_authoritative() {
        for size in [(720., 510.), (1120., 780.)] {
            for mode in ["light", "dark"] {
                let mut rt=crate::app().init(move || {let mut s=State::default();preview_permissions(&mut s);s.docs.get_mut("settings").unwrap()["appearance"]["mode"]=json!(mode);s.docs.insert("grants",json!({"tools":["calendar.read","GMAIL_ARCHIVE_THREAD","workspace_create","../unsafe"]}));s}).headless_runtime(size,Env::default());
                rt.set_system_reduced_motion(true);
                rt.frame(0.);
                let texts = |rt: &rune::Runtime<State>| {
                    rt.elements()
                        .into_iter()
                        .filter_map(|e| e.text)
                        .collect::<Vec<_>>()
                };
                let visible = texts(&rt);
                assert!(visible.contains(&"Read calendar".into()));
                assert!(visible.contains(&"Archive email thread".into()));
                assert!(visible.contains(&"Create workspace file".into()));
                assert!(!visible.contains(&"GMAIL_ARCHIVE_THREAD".into()));
                assert!(
                    rt.accessibility_tree()
                        .nodes
                        .iter()
                        .any(|(_, node)| node.label()
                            == Some("Revoke permission for Archive email thread")
                            && !node.is_disabled())
                );
                assert!(
                    rt.accessibility_tree()
                        .nodes
                        .iter()
                        .any(|(_, node)| node.label()
                            == Some("Revoke permission for Unknown permission")
                            && node.is_disabled())
                );
                let right = |rt: &rune::Runtime<State>, key| {
                    let ([x, _, w, _], _) = rt.presented(key).unwrap();
                    x + w
                };
                assert_eq!(
                    right(&rt, "revoke-calendar.read"),
                    right(&rt, "revoke-GMAIL_ARCHIVE_THREAD")
                );
                rt.update(|s, _| {
                    s.settings_errors
                        .insert("grants".into(), "Could not reach the Bud server.".into());
                    s.settings_errors.insert(
                        "revoke-GMAIL_ARCHIVE_THREAD".into(),
                        "Bud couldn’t complete the request.".into(),
                    );
                });
                rt.frame(0.);
                let visible = texts(&rt);
                assert!(visible.contains(&"Last known permissions".into()));
                assert!(visible.contains(&"Could not reach the Bud server.".into()));
                assert!(visible.contains(&"Bud couldn’t complete the request.".into()));
                assert!(rt.find("refresh-grants").is_some());
                rt.update(|s, _| {
                    s.docs.insert("grants", json!({"tools":[]}));
                });
                rt.frame(0.);
                assert!(!texts(&rt).contains(&"No standing permissions.".into()));
                rt.update(|s, _| {
                    s.settings_errors.remove("grants");
                });
                rt.frame(0.);
                assert!(texts(&rt).contains(&"No standing permissions.".into()));
            }
        }
    }

    #[test]
    fn stale_computers_keep_one_refresh_and_never_report_a_current_online_state() {
        for size in [(720., 510.), (1120., 780.)] {
            let mut rt=crate::app().init(||{let mut s=State::default();preview_permissions(&mut s);s.tab=Tab::Computers;s.docs.insert("macs",json!({"macs":[{"id":"one","name":"Aleksandra Wiśniewska-Kowalczyk’s MacBook Pro","online":true},{"id":"two","name":"Jo’s Mac","online":false},{"id":"three","name":""}]}));s}).headless_runtime(size,Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.);
            let texts = |rt: &rune::Runtime<State>| {
                rt.elements()
                    .into_iter()
                    .filter_map(|e| e.text)
                    .collect::<Vec<_>>()
            };
            let initial = rt.presented("refresh-macs").unwrap().0;
            assert!(!texts(&rt).contains(&"Devices".into()));
            assert!(texts(&rt).contains(&"Online".into()));
            assert!(texts(&rt).contains(&"Status unknown".into()));
            assert!(texts(&rt).contains(&"Unnamed computer".into()));
            rt.update(|s, _| {
                s.settings_errors
                    .insert("macs".into(), "Could not reach the Bud server.".into());
            });
            rt.frame(0.);
            assert_eq!(rt.presented("refresh-macs").unwrap().0, initial);
            assert_eq!(
                rt.elements()
                    .iter()
                    .filter(|e| e.key.as_deref() == Some("refresh-macs"))
                    .count(),
                1
            );
            assert!(texts(&rt).contains(&"Last seen online".into()));
            assert!(!texts(&rt).contains(&"Online".into()));
            assert!(rt.find("computers-refresh-error").is_some());
            rt.update(|s, _| {
                s.docs.insert("macs", json!({"macs":[]}));
            });
            rt.frame(0.);
            assert!(!texts(&rt).contains(&"No paired computers.".into()));
            rt.update(|s, _| {
                s.settings_errors.remove("macs");
            });
            rt.frame(0.);
            assert!(texts(&rt).contains(&"No paired computers.".into()));
        }
    }

    #[test]
    fn reentering_general_refreshes_the_authoritative_approval_setting() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        use std::time::{Duration, Instant};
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
                preview_appearance(&mut s);
                s.docs.insert("runtime", json!({"approval_mode":"strict"}));
                s.api = Some(api);
                s
            })
            .headless_runtime((720., 510.), Env::default());
        rt.frame(0.);
        rt.click("General");
        rt.frame(0.);
        assert!(rt.state.settings_pending.contains("runtime"));
        assert!(rt.find("change-approval-mode").is_none());
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("expected GET /runtime: {e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::new(&mut stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "GET /runtime HTTP/1.1");
        loop {
            line.clear();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            if line == "\r\n" {
                break;
            }
        }
        drop(reader);
        let body = r#"{"approval_mode":"auto"}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while rt.state.settings_pending.contains("runtime") {
            assert!(Instant::now() < deadline);
            rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(rt.state.doc("runtime")["approval_mode"], "auto");
        rt.frame(0.);
        assert!(rt.find("change-approval-mode").is_some());
    }

    #[test]
    fn permission_revoke_scopes_failure_and_requires_exact_confirmed_tool_removal() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        use std::time::{Duration, Instant};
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
                preview_permissions(&mut s);
                s.docs.insert(
                    "grants",
                    json!({"tools":["calendar.read","GMAIL_ARCHIVE_THREAD","workspace_create"]}),
                );
                s.api = Some(api);
                s
            })
            .headless_runtime((720., 510.), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        let receive = |request: &str, status: &str, body: &str| {
            let deadline = Instant::now() + Duration::from_secs(3);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("expected {request}: {e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), request);
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
            }
            drop(reader);
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        };
        let settle = |rt: &mut rune::Runtime<State>| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while rt.state.busy {
                assert!(Instant::now() < deadline);
                rt.frame(0.);
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let key = "revoke-GMAIL_ARCHIVE_THREAD";
        rt.update(|s, _| revoke_permission(s, "../runtime"));
        assert!(!rt.state.busy);
        for (status, body) in [("500 Internal Server Error", "{}"), ("200 OK", "{}")] {
            rt.update(|_, tx| tx.focus(key, true));
            rt.frame(0.);
            rt.key(rune::KeyEvent {
                key: rune::Key::Enter,
                mods: Default::default(),
            });
            rt.frame(0.);
            assert!(rt.state.busy);
            receive("DELETE /grants/GMAIL_ARCHIVE_THREAD HTTP/1.1", status, body);
            settle(&mut rt);
            assert!(rt.state.settings_errors.contains_key(key));
            assert!(rt.state.error.is_none());
            assert!(rt.find(key).is_some());
            assert!(rt.presented_focus_key().is_some());
            assert_eq!(items(&rt.state.doc("grants")["tools"]).len(), 3);
        }
        rt.click(key);
        rt.frame(0.);
        receive(
            "DELETE /grants/GMAIL_ARCHIVE_THREAD HTTP/1.1",
            "200 OK",
            r#"{"removed":true}"#,
        );
        settle(&mut rt);
        assert!(!rt.state.settings_errors.contains_key(key));
        assert!(rt.find(key).is_none());
        assert_eq!(items(&rt.state.doc("grants")["tools"]).len(), 2);
        receive(
            "GET /grants HTTP/1.1",
            "200 OK",
            r#"{"tools":["calendar.read","workspace_create"]}"#,
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        while rt.state.settings_pending.contains("grants") {
            assert!(Instant::now() < deadline);
            rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            rt.state.doc("grants")["tools"],
            json!(["calendar.read", "workspace_create"])
        );
        assert!(rt.state.error.is_none());
    }

    #[test]
    fn compact_settings_keeps_tabs_and_access_controls_reachable() {
        let mut s = State::default();
        preview(&mut s);
        s.docs.insert("grants", json!({"tools":["calendar.read"]}));
        s.docs.insert("macs", json!({"macs":[]}));
        s.docs.insert(
            "onboarding",
            json!({
                "chatgpt":{"status":"waiting","url":"https://example.com/"},
                "keys":{"test-provider":{"group":"model","label":"Test provider"}}
            }),
        );
        s.docs.insert(
            "connections",
            json!({"statuses":{"gmail":"UNAVAILABLE","calendar":"CONNECT_REQUESTED"}}),
        );
        let mut rt = crate::app()
            .init(move || s)
            .headless_runtime((720.0, 510.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        for (tab, key) in [
            ("Appearance", "System"),
            ("Permissions", "revoke-calendar.read"),
            ("Memory", "memory-empty"),
            ("General", "manage-accounts"),
        ] {
            rt.click(tab);
            assert!(rt.find(key).is_some(), "{key} missing in {tab}");
        }
        rt.click("Permissions");
        rt.click("permissions-integrations");
        assert!(rt.find("connect-calendar").is_some());
        assert!(rt.find("connect-gmail").is_none());
        rt.click("settings-subsection-back");
        rt.click("permissions-computers");
        assert!(rt.find("refresh-macs").is_some());
        rt.click("settings-subsection-back");
        rt.click("General");
        assert!(rt.find("default-model").is_none());
        rt.click("manage-accounts");
        assert!(rt.find("select-test-provider").is_some());
        rt.click("select-test-provider");
        assert!(rt.find("test-provider").is_some());
        rt.click("account-access-done");
        assert!(rt.find("manage-accounts").is_some());
    }

    #[test]
    fn settings_respect_server_locks_and_conversation_memory() {
        let mut s = State::default();
        preview(&mut s);
        s.docs.insert("runtime", json!({"mode":"simulate"}));
        s.docs.insert(
            "onboarding",
            json!({"model_locked":true,"active_model":"server-default"}),
        );
        s.snapshot.transcript = serde_json::from_value(json!([
            {"role":"user","text":"test","memory_used":null},
            {"role":"assistant","text":"test","memory_used":[{"id":"one","text":"Use short replies."}]},
            {"role":"assistant","text":"test","memory_used":[{"id":"one","text":"Use short replies."}]}
        ])).unwrap();
        let mut rt = crate::app()
            .init(move || s)
            .headless_runtime((720.0, 510.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        assert!(rt.find("locked-model").is_none());
        assert!(rt.find("default-model").is_none());
        rt.click("Appearance");
        rt.click("Dark");
        assert_eq!(rt.state.doc("settings")["appearance"]["mode"], "dark");
        rt.click("General");
        assert!(rt.find("change-approval-mode").is_none());
        rt.click("Permissions");
        rt.click("permissions-integrations");
        assert!(rt.find("refresh-connections").is_none());
        rt.click("settings-subsection-back");
        rt.click("Memory");
        assert!(rt.find("memory-one").is_some());
        assert!(rt.find("memory-note").is_none());
    }
}
