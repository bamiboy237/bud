use reqwest::Method;
use rune::{Color, El, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    settings::{DETAIL, ROW, group, icon_control, navigation_row, pair, section, tool_app_row},
    state::{State, items, string},
    theme::{
        ICON_CLOSE, ICON_FORWARD, ICON_PLUS, ICON_REFRESH, LABEL, Theme, action, button, input,
        label, paragraph, space,
    },
};

const FIELDS: [&str; 3] = ["tool-source-name", "tool-source-url", "tool-source-token"];
pub fn clear_editor(s: &mut State) {
    s.clear_fields(&FIELDS);
    for flag in ["add-executor", "add-mcp", "choose-tool-source"] {
        s.flags.remove(flag);
    }
    s.settings_errors.remove("tool-source-form");
    s.flags
        .retain(|flag| !flag.starts_with("confirm-source-") && !flag.starts_with("confirm-app-"));
}

fn open_editor(s: &mut State, tx: &mut Tx, executor: bool) {
    clear_editor(s);
    s.flags
        .insert(if executor { "add-executor" } else { "add-mcp" }.into());
    if executor {
        s.fields
            .insert(FIELDS[0].into(), rune::TextEdit::new("Executor"));
        s.fields.insert(
            FIELDS[1].into(),
            rune::TextEdit::new("https://mcp.executor.sh/mcp"),
        );
    }
    tx.focus(FIELDS[0], true);
}

fn save(s: &mut State) {
    if s.busy || s.field(FIELDS[0]).is_empty() || s.field(FIELDS[1]).is_empty() {
        return;
    }
    let body = json!({
        "kind": if s.flags.contains("add-executor") {"executor"} else {"mcp"},
        "name": s.field(FIELDS[0]), "url": s.field(FIELDS[1]),
        "token": if s.field(FIELDS[2]).is_empty() {Value::Null} else {json!(s.field(FIELDS[2]))}
    });
    s.mutate_scoped(
        Method::POST,
        "tool-sources",
        Some(body),
        None,
        Some("tool-source-form".into()),
        |s, doc, tx| {
            s.docs.insert("tool-sources", doc);
            clear_editor(s);
            if s.page == crate::state::Page::Settings && s.tab == crate::state::Tab::Integrations {
                s.flags.insert("tools-installed".into());
                tx.focus("add-tool-source", true);
            }
        },
    );
}

fn form(s: &State, t: Theme) -> El {
    let executor = s.flags.contains("add-executor");
    let mut token = input(s, FIELDS[2], "Access token (optional)", t)
        .single_line()
        .secure()
        .w_full()
        .radius(6.0)
        .label("Access token")
        .disabled(s.busy);
    let clear = |s: &mut State, tx: &mut Tx| {
        clear_editor(s);
        tx.focus("add-tool-source", true);
    };
    // Secure input has its own text edit state, and is cleared when the form exits.
    token = token.on_submit(|s, _| save(s));
    col()
        .key("tool-source-form")
        .w_full()
        .gap(8.0)
        .px(16.0)
        .py(12.0)
        .child(label(
            if executor {
                "Connect Executor"
            } else {
                "Add MCP server"
            },
            ROW,
            t.ink,
        ))
        .child(
            input(s, FIELDS[0], "Name", t)
                .single_line()
                .w_full()
                .radius(6.0)
                .label("Source name")
                .disabled(s.busy),
        )
        .child(
            input(s, FIELDS[1], "MCP endpoint URL", t)
                .single_line()
                .w_full()
                .radius(6.0)
                .label("MCP endpoint URL")
                .disabled(s.busy),
        )
        .child(token)
        .children(
            s.settings_errors
                .get("tool-source-form")
                .map(|error| label(error, DETAIL, t.error).w_full().wrap_anywhere()),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(if s.settings_pending.contains("tool-source-form") {
                    label("Checking server…", DETAIL, t.secondary)
                } else {
                    rune::el()
                })
                .child(space())
                .child(
                    icon_control(s, t, "cancel-tool-source", "Cancel", "x", ICON_CLOSE)
                        .disabled(s.busy)
                        .on_press(clear),
                )
                .child(
                    button("Connect", t, true)
                        .radius(6.0)
                        .disabled(
                            s.busy
                                || s.field(FIELDS[0]).is_empty()
                                || s.field(FIELDS[1]).is_empty(),
                        )
                        .on_press(save),
                ),
        )
        .on_key_preview(move |s: &mut State, event, tx| {
            if event.key == rune::Key::Escape && !s.busy {
                clear(s, tx);
                true
            } else {
                false
            }
        })
}

fn remote_rows(s: &State, t: Theme) -> Vec<El> {
    items(&s.doc("tool-sources")["sources"])
        .iter()
        .filter_map(|source| {
            let id = string(source, "id");
            if id.is_empty() {
                return None;
            }
            let name = string(source, "name");
            let count = source["tool_count"].as_u64().unwrap_or(0);
            let kind = if source["kind"] == "executor" {
                "Executor"
            } else {
                "MCP"
            };
            let count_label = format!("{count} {}", if count == 1 { "tool" } else { "tools" });
            let detail = if name.eq_ignore_ascii_case(kind) {
                count_label
            } else {
                format!("{kind} · {count_label}")
            };
            let key = format!("source-details-{id}");
            let expand = key.clone();
            let opened = s.flags.contains(&key);
            let disclosure_clip = if opened {
                "chevron-down"
            } else {
                "chevron-right"
            };
            let next_clip = if opened {
                "chevron-right"
            } else {
                "chevron-down"
            };
            let remove = id.to_owned();
            let cancel = remove.clone();
            let remove_for_focus = remove.clone();
            let flag = format!("confirm-source-{id}");
            let confirm = flag.clone();
            let mut item = col().key(format!("source-{id}")).w_full().child(pair(
                name,
                &detail,
                row()
                    .gap(4.0)
                    .items_center()
                    .child(
                        icon_control(
                            s,
                            t,
                            key.clone(),
                            format!("{} {name} tools", if opened { "Hide" } else { "Show" }),
                            disclosure_clip,
                            if opened {
                                crate::theme::CHEVRON
                            } else {
                                ICON_FORWARD
                            },
                        )
                        .expanded(opened)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            if !s.flags.remove(&expand) {
                                s.flags.insert(expand.clone());
                            }
                            crate::settings::cue(s, tx, expand.clone(), next_clip);
                        }),
                    )
                    .child(if s.flags.contains(&flag) {
                        rune::el()
                            .size(32.0, 32.0)
                            .key(format!("remove-source-slot-{id}"))
                    } else {
                        icon_control(
                            s,
                            t,
                            format!("remove-source-{id}"),
                            format!("Remove {name} source"),
                            "trash-2",
                            ICON_CLOSE,
                        )
                        .disabled(s.busy)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            s.flags.insert(confirm.clone());
                            tx.focus(format!("cancel-remove-{}", remove_for_focus), true);
                        })
                    }),
                t,
            ));
            if s.flags.contains(&key) {
                item = item.child(
                    col()
                        .key(format!("tools-{id}"))
                        .w_full()
                        .px(16.0)
                        .pb(12.0)
                        .gap(8.0)
                        .children(items(&source["tools"]).iter().map(|tool| {
                            label(string(tool, "name"), DETAIL, t.secondary)
                                .w_full()
                                .wrap_anywhere()
                        })),
                );
            }
            if s.flags.contains(&flag) {
                item = item.child(
                    row()
                        .key(flag.clone())
                        .w_full()
                        .px(16.0)
                        .pb(8.0)
                        .gap(8.0)
                        .items_center()
                        .child(label("Remove this tool source?", DETAIL, t.secondary).grow(1.0))
                        .child(
                            icon_control(
                                s,
                                t,
                                format!("cancel-remove-{id}"),
                                "Cancel removal",
                                "x",
                                ICON_CLOSE,
                            )
                            .on_press(
                                move |s: &mut State, tx: &mut Tx| {
                                    s.flags.remove(&format!("confirm-source-{cancel}"));
                                    tx.focus(format!("remove-source-{cancel}"), true);
                                },
                            ),
                        )
                        .child(
                            button("Remove", t, false)
                                .key(format!("confirm-remove-{id}"))
                                .radius(6.0)
                                .disabled(s.busy)
                                .on_press(move |s: &mut State| {
                                    s.flags.remove(&format!("confirm-source-{remove}"));
                                    s.mutate_scoped(
                                        Method::DELETE,
                                        format!("tool-sources/{remove}"),
                                        None,
                                        None,
                                        Some(format!("source-{remove}")),
                                        |s, doc, _| {
                                            s.docs.insert("tool-sources", doc);
                                        },
                                    );
                                }),
                        ),
                );
            }
            if let Some(error) = s.settings_errors.get(&format!("source-{id}")) {
                item = item.child(
                    label(error, DETAIL, t.error)
                        .key(format!("source-error-{id}"))
                        .w_full()
                        .px(16.0)
                        .pb(8.0)
                        .wrap_anywhere(),
                );
            }
            Some(item)
        })
        .collect()
}

pub(crate) fn load_catalog(s: &mut State) {
    if s.settings_pending.contains("connections/catalog") || s.busy {
        return;
    }
    if !s.field("tool-catalog-search").is_empty() {
        search(s);
    } else if s.api.is_some() && s.handle.is_some() {
        s.settings_pending.insert("connections/catalog".into());
        s.load("connections/catalog");
    }
}

fn search(s: &mut State) {
    if s.busy || s.settings_pending.contains("connections/catalog") {
        return;
    }
    let query = s.field("tool-catalog-search").to_owned();
    s.mutate_scoped(
        Method::POST,
        "connections/catalog",
        Some(json!({"query":query})),
        None,
        Some("connections/catalog".into()),
        |s, doc, _| {
            s.store("connections/catalog", doc);
        },
    );
}

pub fn view(s: &State, t: Theme) -> El {
    if s.doc("runtime")["mode"] == "simulate" {
        return paragraph(
            "Connected apps aren’t available in simulation mode.",
            t.secondary,
        );
    }
    let doc = s.doc("connections");
    let installed = s.flags.contains("tools-installed");
    let control = row()
        .key("tool-catalog-tabs")
        .w_full()
        .pr(16.0)
        .gap(8.0)
        .items_center()
        .child(row().gap(2.0).role("tablist").children(
            [("Browse", false), ("Installed", true)].map(|(name, value)| {
                action(name, t)
                    .key(format!("tools-tab-{name}"))
                    .role("tab")
                    .a11y_selected(value == installed)
                    .radius(6.0)
                    .h(32.0)
                    .px(12.0)
                    .fill(if value == installed {
                        t.hover
                    } else {
                        Color::TRANSPARENT
                    })
                    .child(label(
                        name,
                        LABEL,
                        if value == installed {
                            t.ink
                        } else {
                            t.secondary
                        },
                    ))
                    .disabled(s.busy)
                    .on_press(move |s: &mut State| {
                        let already_selected = value == s.flags.contains("tools-installed");
                        clear_editor(s);
                        // A key belongs to Browse. Never leave an unsaved secret in a
                        // hidden editor when navigating to Installed.
                        if matches!(&s.setup_step, crate::onboarding::SetupStep::Key(_)) {
                            crate::onboarding::reset_step(s);
                        }
                        // Selecting the current tab exits any editor but does not
                        // duplicate the explicit refresh/search action.
                        if already_selected {
                            return;
                        }
                        if value {
                            s.flags.insert("tools-installed".into());
                        } else {
                            s.flags.remove("tools-installed");
                            load_catalog(s);
                        }
                    })
            }),
        ))
        .child(space())
        .child(
            icon_control(
                s,
                t,
                "refresh-connections",
                if installed {
                    "Refresh apps and tool sources"
                } else {
                    "Refresh apps"
                },
                "refresh-cw",
                ICON_REFRESH,
            )
            .disabled(
                s.busy
                    || ["connections", "connections/catalog", "tool-sources"]
                        .iter()
                        .any(|key| s.settings_pending.contains(*key)),
            )
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.settings_errors.remove("connections");
                s.settings_pending.insert("connections".into());
                crate::settings::cue(s, tx, "refresh-connections", "refresh-cw");
                s.load("connections");
                if installed {
                    s.settings_errors.remove("tool-sources");
                    s.settings_pending.insert("tool-sources".into());
                    s.load("tool-sources");
                } else {
                    search(s);
                }
            }),
        )
        .child(
            icon_control(
                s,
                t,
                "add-tool-source",
                "Add tool source",
                "plus",
                ICON_PLUS,
            )
            .disabled(s.busy)
            .on_press(|s: &mut State, tx: &mut Tx| {
                if !s.flags.remove("choose-tool-source") {
                    clear_editor(s);
                    if matches!(&s.setup_step, crate::onboarding::SetupStep::Key(_)) {
                        crate::onboarding::reset_step(s);
                    }
                    s.flags.insert("choose-tool-source".into());
                    crate::settings::cue(s, tx, "add-tool-source", "plus");
                }
            }),
        );
    let mut pane = col()
        .key("connected-apps-content")
        .w_full()
        .gap(16.0)
        .child(control);
    if s.flags.contains("choose-tool-source") {
        return pane.child(
            section(
                "Add source",
                [
                    navigation_row(s, "add-composio", "Composio", t).on_press(
                        |s: &mut State, tx: &mut Tx| {
                            clear_editor(s);
                            crate::onboarding::reset_step(s);
                            s.setup_step =
                                crate::onboarding::SetupStep::Key("COMPOSIO_API_KEY".into());
                            // Route to the canonical Integration keys section in Browse;
                            // the chooser doesn't create a second credential editor.
                            s.flags.remove("tools-installed");
                            tx.focus("COMPOSIO_API_KEY", true);
                        },
                    ),
                    navigation_row(s, "add-executor", "Executor", t)
                        .on_press(|s: &mut State, tx: &mut Tx| open_editor(s, tx, true)),
                    navigation_row(s, "add-custom-mcp", "Custom MCP server", t)
                        .on_press(|s: &mut State, tx: &mut Tx| open_editor(s, tx, false)),
                ],
                t,
            )
            .key("choose-tool-source"),
        );
    } else if s.flags.contains("add-executor") || s.flags.contains("add-mcp") {
        return pane.child(group([form(s, t)], t));
    }
    if !installed {
        pane = pane.child(
            row()
                .w_full()
                .pr(16.0)
                .gap(8.0)
                .items_center()
                .child(
                    input(s, "tool-catalog-search", "Search apps", t)
                        .label("Search apps")
                        .single_line()
                        .radius(6.0)
                        .grow(1.0)
                        .w(0.0)
                        .min_w(0.0)
                        .disabled(s.busy || s.settings_pending.contains("connections/catalog"))
                        .on_submit(|s, _| search(s)),
                )
                .child(
                    icon_control(
                        s,
                        t,
                        "search-tool-catalog",
                        "Search apps",
                        "search",
                        ICON_FORWARD,
                    )
                    .disabled(s.busy || s.settings_pending.contains("connections/catalog"))
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        crate::settings::cue(s, tx, "search-tool-catalog", "search");
                        search(s);
                    }),
                ),
        );
    }
    for resource in ["connections", "connections/catalog"] {
        if (installed && resource == "connections/catalog") || s.settings_pending.contains(resource)
        {
            continue;
        }
        if let Some(error) = s.settings_errors.get(resource) {
            pane = pane.child(
                label(error, DETAIL, t.error)
                    .key(format!("resource-error-{resource}"))
                    .w_full()
                    .wrap_anywhere(),
            );
        }
    }
    let catalog_doc = s.doc("connections/catalog");
    let catalog = items(&catalog_doc["apps"]);
    let query = string(catalog_doc, "query");
    let mut apps = Vec::<(String, (String, String))>::new();
    let mut seen = std::collections::HashSet::new();
    for entry in catalog {
        let id = string(entry, "toolkit");
        let id = if id == "googlecalendar" {
            "calendar"
        } else {
            id
        };
        if !id.is_empty() && seen.insert(id.to_owned()) {
            apps.push((
                id.into(),
                (
                    string(entry, "name").into(),
                    string(entry, "description").into(),
                ),
            ));
        }
    }
    if query.is_empty() || installed {
        for (id, name) in [("gmail", "Gmail"), ("calendar", "Google Calendar")] {
            if seen.insert(id.into()) {
                apps.push((id.into(), (name.into(), String::new())));
            }
        }
        if let Some(statuses) = doc["statuses"].as_object() {
            for id in statuses.keys() {
                let id = if id == "googlecalendar" {
                    "calendar"
                } else {
                    id
                };
                if seen.insert(id.into()) {
                    let name = id
                        .split('_')
                        .map(|word| {
                            let mut chars = word.chars();
                            chars.next().map_or_else(String::new, |ch| {
                                ch.to_uppercase().collect::<String>() + chars.as_str()
                            })
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    apps.push((id.into(), (name, String::new())));
                }
            }
        }
    }
    let sources = remote_rows(s, t);
    if installed && !sources.is_empty() {
        pane = pane.child(section("Tool sources", sources, t).key("installed-tool-sources"));
    }
    let rows: Vec<_> = apps
        .into_iter()
        .filter(|(id, _)| {
            !installed || {
                let status = string(&doc["statuses"], id);
                !matches!(
                    status,
                    "" | "NOT_CONNECTED" | "DISCONNECTED" | "UNAVAILABLE"
                ) || s.settings_errors.contains_key(&format!("connection-{id}"))
            }
        })
        .map(|(id, (name, description))| tool_app_row(s, t, doc, id, name, &description))
        .collect();
    if rows.is_empty() {
        pane = pane.child(
            label(
                if installed {
                    "No installed apps"
                } else {
                    "No matching apps"
                },
                ROW,
                t.secondary,
            )
            .px(16.0)
            .py(12.0),
        );
    } else {
        pane = pane.child(section("Apps", rows, t).key("accounts-group"));
    }
    if installed
        && !s.settings_pending.contains("tool-sources")
        && let Some(error) = s.settings_errors.get("tool-sources")
    {
        pane = pane.child(label(error, DETAIL, t.error).wrap_anywhere());
    }
    if doc["restart_required"] == true {
        pane = pane.child(paragraph(
            "Restart Bud to use the updated accounts.",
            t.secondary,
        ));
    }
    // OpenCode's provider list excludes connected rows from available providers;
    // T3's SettingsGroup owns a single settings section for each capability.
    // Browse is the canonical location for configuring Integration keys.
    // Installed is only the existing connections and their tool sources.
    if installed {
        pane
    } else {
        pane.child(crate::onboarding::providers(s, t, "integration"))
    }
}

#[cfg(debug_assertions)]
pub(crate) fn preview_source(s: &mut State, dark: bool, expanded: bool, confirm: bool) {
    crate::settings::gate_preview(s, "integrations", dark);
    s.docs.insert(
        "connections",
        json!({"statuses":{"gmail":"ACTIVE","calendar":"CONNECT_REQUESTED"}}),
    );
    s.settings_errors.remove("connection-gmail");
    s.docs.insert("tool-sources", json!({"sources":[{"id":"fixture-source","name":"Executor","kind":"executor","url":"http://127.0.0.1:4312/mcp","tool_count":1,"tools":[{"name":"search","description":"Find tools"}]}]}));
    s.flags.insert("tools-installed".into());
    if expanded {
        s.flags.insert("source-details-fixture-source".into());
    }
    if confirm {
        s.flags.insert("confirm-source-fixture-source".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Env;
    fn runtime() -> rune::Runtime<State> {
        let mut rt=crate::app().init(||{
            let mut s=State::default();
            crate::settings::preview_integrations(&mut s);
            s.docs.insert("connections/catalog",json!({"configured":true,"apps":[
                {"toolkit":"figma","name":"Figma","description":"Design files"},
                {"toolkit":"slack","name":"Slack","description":"Messages"}
            ]}));
            s.docs.insert("tool-sources",json!({"sources":[{"id":"fixture-source","name":"Executor","kind":"executor","url":"http://127.0.0.1:4312/mcp","tool_count":1,"tools":[{"name":"search","description":"Find tools"}]}]}));
            s
        }).headless_runtime((720.,510.),Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        rt
    }
    #[test]
    fn browse_installed_and_source_disclosure_are_real_states() {
        let mut rt = runtime();
        assert!(rt.find("connect-figma").is_some());
        assert!(rt.find("connect-slack").is_some());
        rt.click("tools-tab-Installed");
        rt.frame(0.);
        assert!(rt.find("connect-figma").is_none());
        assert!(rt.find("source-fixture-source").is_some());
        rt.click("source-details-fixture-source");
        rt.frame(0.);
        assert!(rt.find("tools-fixture-source").is_some());
        rt.click("remove-source-fixture-source");
        rt.frame(0.);
        assert!(
            rt.find("confirm-source-fixture-source").is_some(),
            "flags={:?}; remove={:?}; source={:?}; confirm={:?}",
            rt.state.flags,
            rt.presented("remove-source-fixture-source"),
            rt.presented("source-fixture-source"),
            rt.presented("confirm-source-fixture-source")
        );
    }
    #[test]
    fn integration_keys_have_one_canonical_location_and_add_composio_reuses_it() {
        let mut rt = runtime();
        rt.update(|s, _| {
            s.docs.remove("connections/catalog");
        });
        rt.frame(0.);
        assert!(rt.find("integration-key-list").is_some());
        rt.click("select-COMPOSIO_API_KEY");
        rt.paste("unsaved-fixture-only");
        rt.frame(0.);
        assert_eq!(rt.state.field("COMPOSIO_API_KEY"), "unsaved-fixture-only");
        rt.click("tools-tab-Installed");
        rt.frame(0.);
        assert!(rt.find("integration-key-list").is_none());
        assert!(rt.state.field("COMPOSIO_API_KEY").is_empty());
        rt.click("add-tool-source");
        rt.frame(0.);
        rt.click("add-composio");
        rt.frame(0.);
        assert!(!rt.state.flags.contains("tools-installed"));
        assert!(rt.find("integration-key-list").is_some());
        assert!(rt.find("COMPOSIO_API_KEY").is_some());
        assert_eq!(rt.presented_focus_key(), Some("COMPOSIO_API_KEY"));
        rt.click("Cancel");
        rt.frame(0.);
        assert!(rt.find("select-COMPOSIO_API_KEY").is_some());
        assert!(rt.find("COMPOSIO_API_KEY").is_none());
        assert!(rt.state.field("COMPOSIO_API_KEY").is_empty());
        assert!(rt.duplicate_keys().is_empty());
    }

    #[test]
    fn source_disclosure_keeps_the_hit_targets_stable_and_cancel_restores_focus() {
        for reduced in [false, true] {
            let mut rt = runtime();
            rt.set_system_reduced_motion(reduced);
            rt.click("tools-tab-Installed");
            rt.frame(0.);
            let arrow = "source-details-fixture-source";
            let remove = "remove-source-fixture-source";
            let rect = rt.presented(arrow).unwrap().0;
            let remove_rect = rt.presented(remove).unwrap().0;
            for _ in 0..3 {
                rt.click(arrow);
                rt.frame(0.016);
                assert!(rt.find("tools-fixture-source").is_some());
                assert_eq!(rt.presented(arrow).unwrap().0, rect);
                assert_eq!(rt.presented(remove).unwrap().0, remove_rect);
                if reduced {
                    assert!(
                        rt.elements()
                            .iter()
                            .all(|e| e.key.as_deref() != Some("settings-motion"))
                    );
                } else {
                    assert!(rt.state.settings_motion.contains_key(arrow));
                }
                rt.click(arrow);
                rt.frame(0.016);
                assert!(rt.find("tools-fixture-source").is_none());
            }
            rt.click(remove);
            rt.frame(0.);
            assert_eq!(
                rt.presented_focus_key(),
                Some("cancel-remove-fixture-source")
            );
            assert!(rt.find(remove).is_none());
            assert_eq!(
                rt.presented("remove-source-slot-fixture-source").unwrap().0,
                remove_rect
            );
            rt.click("cancel-remove-fixture-source");
            rt.frame(0.);
            assert_eq!(rt.presented_focus_key(), Some(remove));
            assert!(rt.find("confirm-source-fixture-source").is_none());
            assert!(rt.find("source-fixture-source").is_some());
        }
    }
    #[test]
    fn disconnect_failure_retries_the_disconnect_not_sign_in() {
        let mut rt = runtime();
        rt.update(|s, _| {
            s.docs.get_mut("connections").unwrap()["statuses"]["gmail"] = json!("ACTIVE");
            s.settings_errors.insert(
                "disconnect-connection-gmail".into(),
                "Couldn’t disconnect Gmail. Try again.".into(),
            );
        });
        rt.frame(0.);
        assert!(rt.find("error-gmail").is_some());
        assert!(rt.find("connect-gmail").is_none());
        let target = rt.presented("disconnect-gmail").unwrap().0;
        rt.click("disconnect-gmail");
        rt.frame(0.);
        assert!(rt.find("confirm-gmail").is_some());
        assert_eq!(rt.presented_focus_key(), Some("cancel-disconnect-gmail"));
        assert_eq!(rt.presented("disconnect-slot-gmail").unwrap().0, target);
        rt.click("cancel-disconnect-gmail");
        rt.frame(0.);
        assert_eq!(rt.presented_focus_key(), Some("disconnect-gmail"));
        rt.update(|s, _| {
            s.settings_pending
                .insert("disconnect-connection-gmail".into());
        });
        rt.frame(0.);
        assert!(rt.find("error-gmail").is_none());
        assert!(rt.find("connect-gmail").is_none());
        assert_eq!(rt.presented("disconnect-pending-gmail").unwrap().0, target);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("Disconnecting…"))
        );
        rt.update(|s, _| {
            s.settings_pending.remove("disconnect-connection-gmail");
            s.docs.get_mut("connections").unwrap()["statuses"]["gmail"] = json!("DISCONNECTED");
        });
        rt.frame(0.);
        assert!(rt.find("error-gmail").is_none());
        assert!(rt.find("disconnect-gmail").is_none());
        assert!(rt.find("connect-gmail").is_some());
    }

    #[test]
    fn add_source_editor_is_secure_and_cancelled_on_exit() {
        let mut rt = runtime();
        rt.click("add-tool-source");
        rt.frame(0.);
        assert!(rt.find("add-composio").is_some());
        rt.click("add-executor");
        rt.frame(0.);
        assert_eq!(rt.state.field(FIELDS[1]), "https://mcp.executor.sh/mcp");
        rt.click(FIELDS[2]);
        rt.paste("fixture-secret-only");
        rt.frame(0.);
        assert_eq!(rt.state.field(FIELDS[2]), "fixture-secret-only");
        assert!(rt.elements().iter().all(|e| {
            !e.text
                .as_deref()
                .is_some_and(|s| s.contains("fixture-secret-only"))
        }));
        rt.click("cancel-tool-source");
        rt.frame(0.);
        assert!(rt.state.field(FIELDS[2]).is_empty());
        rt.click("add-tool-source");
        rt.click("add-custom-mcp");
        rt.frame(0.);
        assert!(rt.state.field(FIELDS[1]).is_empty());
        rt.click("settings-subsection-back");
        rt.frame(0.);
        assert!(rt.find("tool-source-form").is_none());
        assert!(rt.state.field(FIELDS[2]).is_empty());
    }
}
