use reqwest::Method;
use rune::{Color, El, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    state::{Page, State, Tab, items, string},
    theme::{
        BODY, CHECK, ICON_BACK, ICON_REFRESH, LABEL, META, ROW_TITLE, Theme, WORKSPACE_TOP, action,
        button, dot, ghost_icon, input, label, paragraph, toggle, workspace_frame,
    },
};

const TABS: [(Tab, &str); 4] = [
    (Tab::General, "General"),
    (Tab::Appearance, "Appearance"),
    (Tab::Permissions, "Permissions"),
    (Tab::Memory, "Memory"),
];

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
        .max_w(430.0)
        .children(TABS.map(|(tab, name)| {
            let active = tab == selected;
            action(name, t)
                .role("tab")
                .a11y_selected(active)
                .focus_selected(active)
                .press_on_return()
                .center()
                .shrink_by(0.0)
                .h(28.0)
                .px(10.0)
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
            subsection("Connected apps", integrations(s, t), t).key("integrations-tab")
        }
        Tab::Memory => memory(s, t).key("memory-tab"),
        Tab::Computers => subsection("Computers", computers(s, t), t).key("computers-tab"),
    };
    workspace_frame().min_h(0.0).grow(1.0).child(
        col()
            .key("settings-grid")
            .w_full()
            .max_w(592.0)
            .min_h(0.0)
            .grow(1.0)
            .pt(WORKSPACE_TOP)
            .child(col().w_full().shrink_by(0.0).items_start().child(tabs))
            .child(crate::scroll(
                col().w_full().pt(16.0).child(pane.max_w(424.0)),
            )),
    )
}

fn resource_name(resource: &str) -> &str {
    match resource {
        "grants" => "permissions",
        "connections" => "connected apps",
        "macs" => "paired computers",
        "onboarding" => "accounts and API keys",
        _ => resource,
    }
}

fn refresh(resource: &'static str, t: Theme) -> El {
    ghost_icon(
        format!("refresh-{resource}"),
        format!("Refresh {}", resource_name(resource)),
        ICON_REFRESH,
        t,
    )
    .press_on_return()
    .on_press(move |s: &mut State| {
        s.error = None;
        s.load(resource);
    })
}

pub fn loading(s: &State, resource: &'static str, t: Theme) -> El {
    let title = if s.error.is_some() {
        "Unavailable"
    } else {
        "Loading…"
    };
    row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(label(title, BODY, t.secondary))
        .child(refresh(resource, t))
}

fn pair(title: &str, detail: &str, control: El, t: Theme) -> El {
    let mut left = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(label(title, LABEL, t.row_ink).w_full().wrap_anywhere());
    if !detail.is_empty() {
        left = left.child(label(detail, META, t.secondary).w_full().wrap_anywhere());
    }
    row()
        .key(title.to_owned())
        .w_full()
        .gap(8.0)
        .min_h(32.0)
        .items_center()
        .child(left)
        .child(control.shrink_by(0.0))
}

// The label is the control, not a separate label with a tiny arrow hit area.
fn navigation_row(key: &str, title: &str, t: Theme) -> El {
    action(title, t)
        .key(key.to_owned())
        .press_on_return()
        .w_full()
        .h(32.0)
        .px(8.0)
        .fill(t.well)
        .child(label(title, LABEL, t.row_ink).max_w(408.0))
}

fn group(rows: impl IntoIterator<Item = El>) -> El {
    col().w_full().gap(4.0).children(rows)
}

fn heading(title: &str, t: Theme) -> El {
    label(title, LABEL, t.ink)
}

fn section(title: &str, rows: impl IntoIterator<Item = El>, t: Theme) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(label(title, META, t.secondary))
        .child(group(rows))
}

fn subsection(title: &str, body: El, t: Theme) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(4.0)
                .child(
                    ghost_icon(
                        "settings-subsection-back",
                        "Back to Permissions",
                        ICON_BACK,
                        t,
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
                .child(heading(title, t).wrap_anywhere()),
        )
        .child(body)
}

pub fn patch(s: &mut State, patch: Value) {
    s.patch_preferences(patch);
}

fn general(s: &State, t: Theme) -> El {
    let doc = s.doc("settings");
    let name = string(doc, "owner_name");
    let name_hint = if name.is_empty() { "Your name" } else { name };
    let save_name = |s: &mut State| {
        let name = s.field("owner-name").to_owned();
        if name.is_empty() || name == string(s.doc("settings"), "owner_name") {
            return;
        }
        patch(s, json!({"owner_name": name}));
        s.clear_fields(&["owner-name"]);
    };
    let name_control = row()
        .gap(4.0)
        .items_center()
        .child(
            input(s, "owner-name", name_hint, t)
                .label("Owner name")
                .w(144.0)
                .h(28.0)
                .fill(t.card)
                .single_line()
                .on_submit(move |s: &mut State, _| save_name(s)),
        )
        .child(
            ghost_icon("save-owner", "Save owner name", CHECK, t)
                .disabled(s.field("owner-name").is_empty() || s.field("owner-name") == name)
                .on_press(save_name),
        );
    let mode = string(s.doc("runtime"), "approval_mode");
    let approval = if matches!(mode, "strict" | "auto") {
        let strict = mode == "strict";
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
            .on_press(move |s: &mut State| s.set_approval_mode(!strict))
    } else {
        loading(s, "runtime", t)
    };
    col()
        .w_full()
        .gap(16.0)
        .child(section(
            "Identity",
            [pair("Owner name", "", name_control, t)],
            t,
        ))
        .child(section(
            "Approvals & models",
            [
                pair("Strict approvals", "", approval, t),
                navigation_row("manage-accounts", "Accounts and API keys", t).on_press(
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
    let pane = col().w_full().gap(16.0).child(section(
        "Connections",
        [
            navigation_row("permissions-integrations", "Connected apps", t).on_press(
                |s: &mut State, tx: &mut Tx| {
                    s.select_tab(Tab::Integrations);
                    tx.focus("settings-subsection-back", tx.focus_visible());
                    tx.animated();
                },
            ),
            navigation_row("permissions-computers", "Computers", t).on_press(
                |s: &mut State, tx: &mut Tx| {
                    s.select_tab(Tab::Computers);
                    tx.focus("settings-subsection-back", tx.focus_visible());
                    tx.animated();
                },
            ),
        ],
        t,
    ));
    if doc.is_null() {
        return pane.child(section(
            "Allowed without asking",
            [loading(s, "grants", t).px(2.0).py(4.0)],
            t,
        ));
    }
    let tools = items(&doc["tools"]);
    if tools.is_empty() {
        return pane.child(section(
            "Allowed without asking",
            [label("No standing permissions.", BODY, t.secondary)
                .px(2.0)
                .py(4.0)],
            t,
        ));
    }
    pane.child(section(
        "Allowed without asking",
        tools.iter().filter_map(Value::as_str).map(|tool| {
            let path = format!("grants/{tool}");
            pair(
                tool,
                "",
                button("Revoke", t, false)
                    .key(format!("revoke-{tool}"))
                    .label(format!("Revoke permission for {tool}"))
                    .disabled(s.busy)
                    .on_press(move |s: &mut State| {
                        s.mutate(Method::DELETE, &path, None, Some("grants"), |_, _, _| {})
                    }),
                t,
            )
        }),
        t,
    ))
}

fn appearance(s: &State, t: Theme) -> El {
    let current = &s.doc("settings")["appearance"];
    let preset = current["theme"].as_str().unwrap_or("studio");
    let mode = current["mode"].as_str().unwrap_or("light");
    let preference_row = |title, key, selected, options| {
        row()
            .w_full()
            .items_center()
            .gap(12.0)
            .min_h(32.0)
            .child(
                label(title, LABEL, t.row_ink)
                    .w(100.0)
                    .min_w(0.0)
                    .wrap_anywhere(),
            )
            .child(
                preference_options(title, key, selected, options, t)
                    .key(format!("appearance-{key}"))
                    .shrink_by(0.0),
            )
    };
    group([
        preference_row(
            "Color mode",
            "mode",
            mode,
            [("System", "system"), ("Light", "light"), ("Dark", "dark")],
        ),
        preference_row(
            "Theme",
            "theme",
            preset,
            [("Studio", "studio"), ("Stone", "stone"), ("Paper", "paper")],
        ),
    ])
    .max_w(424.0)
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
                .h(28.0)
                .px(8.0)
                .fill(if active { t.hover } else { Color::TRANSPARENT })
                .child(label(name, META, if active { t.ink } else { t.secondary }))
                .on_press(move |s: &mut State| patch(s, json!({"appearance": {(key): value}})))
        }))
}

fn integrations(s: &State, t: Theme) -> El {
    if s.doc("runtime")["mode"] == "simulate" {
        return paragraph(
            "Connected apps aren’t available in simulation mode.",
            t.secondary,
        );
    }
    let doc = s.doc("connections");
    let mut pane = col().key("connected-apps-content").w_full().gap(12.0);
    let rows = [("gmail", "Gmail"), ("calendar", "Google Calendar")].map(|(toolkit, name)| {
        let status = string(&doc["statuses"], toolkit);
        let control = if doc.is_null() {
            label(
                if s.error.is_some() {
                    "Unavailable"
                } else {
                    "Checking…"
                },
                META,
                t.secondary,
            )
        } else if status == "ACTIVE" {
            label("Connected", META, t.good)
        } else if matches!(status, "" | "UNAVAILABLE") {
            label("Unavailable", META, t.secondary)
        } else {
            let resume = status == "CONNECT_REQUESTED";
            let verb = if resume { "Continue" } else { "Connect" };
            ghost_icon(
                format!("connect-{toolkit}"),
                format!("{verb} {name} sign-in"),
                crate::theme::ICON_OPEN,
                t,
            )
            .press_on_return()
            .disabled(s.busy)
            .on_press(move |s: &mut State| {
                if s.busy {
                    return;
                }
                s.mutate(
                    Method::POST,
                    format!("connections/{toolkit}/connect"),
                    Some(json!({"resume":resume, "refresh":resume})),
                    None,
                    |s, doc, tx| {
                        crate::onboarding::open_link(s, tx, string(&doc, "url"));
                        s.load("connections");
                    },
                )
            })
        };
        pair(
            name,
            if status == "CONNECT_REQUESTED" {
                "Waiting for sign-in"
            } else {
                ""
            },
            control,
            t,
        )
        .min_h(42.0)
    });
    pane = pane
        .child(
            row()
                .items_center()
                .w_full()
                .child(label("Accounts", META, t.secondary).grow(1.0))
                .child(refresh("connections", t)),
        )
        .child(group(rows));
    if doc["restart_required"] == true {
        pane = pane.child(paragraph(
            "Restart Bud to use the updated accounts.",
            t.secondary,
        ));
    }

    pane.child(crate::onboarding::providers(s, t, "integration"))
}

fn memory(s: &State, t: Theme) -> El {
    let mut seen = std::collections::HashSet::new();
    let rows = s
        .snapshot
        .transcript
        .iter()
        .rev()
        .flat_map(|turn| &turn.memory_used)
        .filter_map(|entry| {
            let id = string(entry, "id");
            let text = string(entry, "text").trim();
            if id.is_empty() || text.is_empty() || !seen.insert(id) {
                return None;
            }
            let detail = ["scope", "source"]
                .map(|key| string(entry, key))
                .into_iter()
                .filter(|value| !value.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let mut note = col()
                .key(format!("memory-{id}"))
                .w_full()
                .gap(4.0)
                .py(4.0)
                .child(paragraph(text, t.ink).wrap_anywhere());
            if !detail.is_empty() {
                note = note.child(label(detail, META, t.secondary).w_full().wrap_anywhere());
            }
            Some(note)
        });
    let notes = group(rows);
    if seen.is_empty() {
        return col().w_full().child(
            label("No memories used in this conversation.", BODY, t.secondary).key("memory-empty"),
        );
    }
    col()
        .w_full()
        .gap(8.0)
        .child(label("Used in this conversation", ROW_TITLE, t.ink))
        .child(notes)
}

fn computers(s: &State, t: Theme) -> El {
    let doc = s.doc("macs");
    if doc.is_null() {
        return loading(s, "macs", t);
    }
    let machines = items(&doc["macs"]);
    let pane = col().w_full().gap(8.0).child(
        row()
            .w_full()
            .items_center()
            .child(
                label(
                    if machines.is_empty() {
                        "No paired computers."
                    } else {
                        "Devices"
                    },
                    ROW_TITLE,
                    t.ink,
                )
                .grow(1.0),
            )
            .child(refresh("macs", t)),
    );
    if machines.is_empty() {
        return pane;
    }
    pane.child(group(machines.iter().map(|machine| {
        let connected = machine["online"] == true;
        pair(
            string(machine, "name"),
            "",
            row()
                .items_center()
                .gap(7.0)
                .child(dot(if connected { t.good } else { t.muted }, 6.0))
                .child(label(
                    if connected { "Online" } else { "Offline" },
                    META,
                    t.secondary,
                )),
            t,
        )
        .key(string(machine, "id"))
    })))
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

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Env;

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
            assert!((mode_x - theme_x).abs() < 0.5);
            assert!((mode_x - pane_x - 112.).abs() < 0.5);
            assert!(mode_x + mode_w.max(theme_w) <= pane_x + pane_w + 0.5);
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
            assert!(pane_w <= 424.1 && x + pane_w <= width);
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
            assert!((left - row_x).abs() < 0.5 && (width - 592.0).abs() < 0.5);
            assert!((h - 32.0).abs() < 0.5 && (next_h - 32.0).abs() < 0.5);
            assert!((following - y - h - 4.0).abs() < 0.5);
            assert!((hit_w - 424.0).abs() < 0.5 && (hit_h - 32.0).abs() < 0.5);
            rt.click("Appearance");
            rt.click("Dark");
            assert!(rt.find("settings-tabs").is_some());
        }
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
        rt.click("Memory");
        assert!(rt.find("memory-one").is_some());
        assert!(rt.find("memory-note").is_none());
    }
}
