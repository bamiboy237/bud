use reqwest::Method;
use rune::{Color, El, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    settings::{DETAIL, ROW, icon_control, navigation_row, tool_app_row},
    state::{State, items, string},
    theme::{
        ICON_CLOSE, ICON_FORWARD, ICON_PLUS, ICON_REFRESH, LABEL, Theme, action, button, input,
        label, paragraph, space,
    },
};

const FIELDS: [&str; 3] = ["tool-source-name", "tool-source-url", "tool-source-token"];

fn source_editor_open(s: &State) -> bool {
    s.flags.contains("add-executor") || s.flags.contains("add-mcp")
}

fn integrations_open(s: &State) -> bool {
    s.page == crate::state::Page::Settings && s.tab == crate::state::Tab::Integrations
}

fn source_can_save(s: &State) -> bool {
    source_editor_open(s)
        && !s.busy
        && !s.settings_pending.contains("tool-sources")
        && !FIELDS.iter().any(|field| s.field_is_composing(field))
        && !s.field(FIELDS[0]).is_empty()
        && !s.field(FIELDS[1]).is_empty()
}

// A read-only inventory load is not a mutation: reserve the loading state and
// coalesce duplicate loads without disabling the rest of the settings page.
pub(crate) fn reload_resource(s: &mut State, resource: &'static str) {
    if s.api.is_none() || s.handle.is_none() || s.settings_pending.contains(resource) {
        return;
    }
    s.settings_pending.insert(resource.into());
    s.settings_errors.remove(resource);
    // An inventory refresh can change the identity behind a destructive row.
    // Never let a previously armed confirmation survive that boundary.
    let confirmation = if resource == "connections" {
        "confirm-app-"
    } else {
        "confirm-source-"
    };
    s.flags.retain(|flag| !flag.starts_with(confirmation));
    s.load(resource);
}

pub(crate) fn confirm_only(s: &mut State, flag: String) {
    s.flags
        .retain(|f| !f.starts_with("confirm-source-") && !f.starts_with("confirm-app-"));
    s.flags.insert(flag);
}

pub(crate) fn restore_source_error_focus(s: &State, tx: &mut Tx, scope: Option<&str>) {
    if !integrations_open(s) {
        return;
    }
    if scope == Some("tool-source-form") && source_editor_open(s) {
        if matches!(
            tx.focused(),
            None | Some("Settings" | "settings-subsection-back")
        ) || tx.focus_within("tool-source-form")
        {
            let field = if s.field(FIELDS[2]).is_empty() {
                FIELDS[1]
            } else {
                FIELDS[2]
            };
            tx.focus(field, true);
        }
    } else if s.flags.contains("tools-installed")
        && let Some(id) = scope.and_then(|scope| scope.strip_prefix("source-"))
        && items(&s.doc("tool-sources")["sources"])
            .iter()
            .any(|src| src["id"] == id)
        && (matches!(
            tx.focused(),
            None | Some("Settings" | "settings-subsection-back")
        ) || tx.focus_within(&format!("source-{id}")))
    {
        tx.focus(format!("remove-source-{id}"), true);
    }
}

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

fn valid_endpoint(raw: &str) -> bool {
    // Local guidance only: the backend remains the authoritative URL validator.
    let Ok(url) = reqwest::Url::parse(raw) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && (url.scheme() == "https"
            || matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && !raw.chars().any(char::is_whitespace)
        && url.port() != Some(0)
}

fn save(s: &mut State, tx: &mut Tx) {
    if !source_can_save(s) {
        return;
    }
    if !valid_endpoint(s.field(FIELDS[1])) {
        s.settings_errors.insert(
            "tool-source-form".into(),
            "Use an HTTPS server URL, or HTTP on this computer’s loopback address.".into(),
        );
        tx.focus(FIELDS[1], true);
        return;
    }
    s.settings_errors.remove("tool-source-form");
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
            if integrations_open(s) {
                s.flags.insert("tools-installed".into());
                if matches!(
                    tx.focused(),
                    None | Some("Settings" | "settings-subsection-back")
                ) || tx.focus_within("tool-source-form")
                {
                    tx.focus("add-tool-source", true);
                }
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
    // Keep the unavailable pointer gesture attached to its original intent even
    // if the native input method commits on pointer blur before release.
    token = token.on_submit(save);
    let composing = FIELDS.iter().any(|field| s.field_is_composing(field));
    let ready = source_can_save(s);
    let submit = button("Connect", t, true)
        .key(if composing {
            "connect-source-composing"
        } else if ready {
            "connect-source"
        } else {
            "connect-source-disabled"
        })
        .radius(6.0)
        .preserve_focus_on_press(true)
        .press_on_return()
        .disabled(!ready);
    let submit = if ready { submit.on_press(save) } else { submit };
    col()
        .key("tool-source-form")
        .w_full()
        .gap(8.0)
        .px(16.0)
        .py(12.0)
        .child(
            label(
                if executor {
                    "Connect Executor"
                } else {
                    "Add MCP server"
                },
                ROW,
                t.ink,
            )
            .key("tool-source-heading"),
        )
        .child(
            input(s, FIELDS[0], "Name", t)
                .single_line()
                .w_full()
                .radius(6.0)
                .label("Source name")
                .max_len(80)
                .disabled(s.busy)
                .on_submit(|_: &mut State, tx| tx.focus(FIELDS[1], true)),
        )
        .child(
            input(s, FIELDS[1], "MCP endpoint URL", t)
                .single_line()
                .w_full()
                .radius(6.0)
                .label("MCP endpoint URL")
                .max_len(2048)
                .disabled(s.busy)
                .on_submit(|_: &mut State, tx| tx.focus(FIELDS[2], true)),
        )
        .child(token)
        .child(
            row()
                .key("tool-source-footer")
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    col()
                        .key("tool-source-status")
                        .grow(1.0)
                        .min_w(0.0)
                        .children(if s.settings_pending.contains("tool-source-form") {
                            Some(
                                label("Checking server…", DETAIL, t.secondary)
                                    .key("tool-source-progress"),
                            )
                        } else {
                            s.settings_errors.get("tool-source-form").map(|error| {
                                label(error, DETAIL, t.error)
                                    .key("tool-source-error")
                                    .w_full()
                                    .wrap_anywhere()
                                    .max_lines(3)
                                    .help_when_truncated(error)
                            })
                        }),
                )
                .child(
                    icon_control(s, t, "cancel-tool-source", "Cancel", "x", ICON_CLOSE)
                        .disabled(s.busy)
                        .on_press(clear),
                )
                .child(submit),
        )
        .on_key_preview(move |s: &mut State, event, tx| {
            if event.key == rune::Key::Escape
                && !s.busy
                && !FIELDS.iter().any(|field| s.field_is_composing(field))
            {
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
            let endpoint = string(source, "url");
            let pending = s.settings_pending.contains(&format!("source-{id}"));
            let detail = if pending {
                "Removing…".into()
            } else {
                count_label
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
            let mut item = col().key(format!("source-{id}")).w_full().child(
                row()
                    .key(format!("source-row-{id}"))
                    .w_full()
                    .min_h(56.0)
                    .px(16.0)
                    .py(6.0)
                    .gap(10.0)
                    .items_center()
                    .radius(8.0)
                    .hover_fill(t.hover)
                    .child(
                        row()
                            .size(32.0, 32.0)
                            .shrink_by(0.0)
                            .center()
                            .radius(8.0)
                            .fill(t.card)
                            .border(0.5, t.card_border)
                            .child(crate::theme::catalog_icon("server", 16.0, t.secondary)),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(label(name, ROW, t.row_ink).w_full().truncate().help(
                                if endpoint.is_empty() {
                                    format!("{name}\n{kind} source")
                                } else {
                                    format!("{name}\n{kind} source\n{endpoint}")
                                },
                            ))
                            .child(
                                label(&detail, DETAIL, t.secondary)
                                    .w_full()
                                    .truncate()
                                    .help_when_truncated(&detail),
                            ),
                    )
                    .child(
                        row()
                            .gap(4.0)
                            .items_center()
                            .shrink_by(0.0)
                            .child(if items(&source["tools"]).is_empty() {
                                rune::el()
                                    .size(32.0, 32.0)
                                    .key(format!("source-details-slot-{id}"))
                                    .a11y_hidden()
                            } else {
                                icon_control(
                                    s,
                                    t,
                                    key.clone(),
                                    format!(
                                        "{} {name} tools",
                                        if opened { "Hide" } else { "Show" }
                                    ),
                                    disclosure_clip,
                                    if opened {
                                        crate::theme::CHEVRON
                                    } else {
                                        ICON_FORWARD
                                    },
                                )
                                .expanded(opened)
                                .on_press(
                                    move |s: &mut State, tx: &mut Tx| {
                                        if !s.flags.remove(&expand) {
                                            s.flags.insert(expand.clone());
                                        }
                                        crate::settings::cue(s, tx, expand.clone(), next_clip);
                                    },
                                )
                            })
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
                                .disabled(s.busy || s.settings_pending.contains("tool-sources"))
                                .on_press(
                                    move |s: &mut State, tx: &mut Tx| {
                                        if s.busy || s.settings_pending.contains("tool-sources") {
                                            return;
                                        }
                                        confirm_only(s, confirm.clone());
                                        tx.focus(
                                            format!("cancel-remove-{}", remove_for_focus),
                                            true,
                                        );
                                    },
                                )
                            }),
                    ),
            );
            if s.flags.contains(&flag) {
                let escape_id = id.to_owned();
                item = item.child(
                    row()
                        .key(flag.clone())
                        .w_full()
                        .px(16.0)
                        .pb(8.0)
                        .gap(8.0)
                        .items_center()
                        .child(
                            label("Remove this tool source?", DETAIL, t.secondary)
                                .grow(1.0)
                                .min_w(0.0)
                                .wrap_anywhere(),
                        )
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
                                .press_on_return()
                                .disabled(s.busy || s.settings_pending.contains("tool-sources"))
                                .on_press(move |s: &mut State| {
                                    if s.busy
                                        || s.settings_pending.contains("tool-sources")
                                        || !s.flags.remove(&format!("confirm-source-{remove}"))
                                    {
                                        return;
                                    }
                                    let removed = remove.clone();
                                    s.mutate_scoped(
                                        Method::DELETE,
                                        format!("tool-sources/{remove}"),
                                        None,
                                        None,
                                        Some(format!("source-{remove}")),
                                        move |s, doc, tx| {
                                            s.docs.insert("tool-sources", doc);
                                            s.flags.remove(&format!("source-details-{removed}"));
                                            if integrations_open(s)
                                                && s.flags.contains("tools-installed")
                                                && (matches!(
                                                    tx.focused(),
                                                    None | Some(
                                                        "Settings" | "settings-subsection-back"
                                                    )
                                                ) || tx
                                                    .focus_within(&format!("source-{removed}")))
                                            {
                                                tx.focus("add-tool-source", true);
                                            }
                                        },
                                    );
                                }),
                        )
                        .on_key_preview(move |s: &mut State, event, tx| {
                            if event.key == rune::Key::Escape && !s.busy {
                                s.flags.remove(&format!("confirm-source-{escape_id}"));
                                tx.focus(format!("remove-source-{escape_id}"), true);
                                true
                            } else {
                                false
                            }
                        }),
                );
            }
            if s.flags.contains(&key) && !items(&source["tools"]).is_empty() {
                item = item.child(
                    col()
                        .key(format!("tools-{id}"))
                        .w_full()
                        .max_h(180.0)
                        .scroll(rune::ScrollSpec::default())
                        .child(col().w_full().pl(58.0).pr(16.0).pb(12.0).gap(6.0).children(
                            items(&source["tools"]).iter().map(|tool| {
                                let name = string(tool, "name");
                                let description = string(tool, "description");
                                let line = label(name, DETAIL, t.secondary)
                                    .key(format!("tool-{name}"))
                                    .w_full()
                                    .min_w(0.0)
                                    .wrap_anywhere()
                                    .max_lines(2);
                                if description.trim().is_empty() {
                                    line.help_when_truncated(name)
                                } else {
                                    line.help(format!("{name}\n{description}"))
                                }
                            }),
                        )),
                );
            }
            if !pending && let Some(error) = s.settings_errors.get(&format!("source-{id}")) {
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

const CATALOG: &str = "connections/catalog";
const CATALOG_KEY_CHANGED: &str = "catalog-key-changed";

pub(crate) fn load_catalog(s: &mut State) {
    let key = s.doc("onboarding")["keys"]["COMPOSIO_API_KEY"]["configured"].as_bool();
    let catalog = s.doc(CATALOG)["configured"].as_bool();
    if key
        .zip(catalog)
        .is_some_and(|(key, catalog)| key != catalog)
    {
        refresh_catalog_after_key_change(s);
    } else {
        search(s);
    }
}

// A verified API-key change invalidates any outstanding response from the old
// credential. Keep only the latest catalog; queue a single follow-up if necessary.
pub(crate) fn refresh_catalog_after_key_change(s: &mut State) {
    s.docs.remove(CATALOG);
    s.settings_errors.remove(CATALOG);
    if s.settings_pending.contains(CATALOG) {
        s.flags.insert(CATALOG_KEY_CHANGED.into());
    } else if integrations_open(s) && !s.flags.contains("tools-installed") {
        search(s);
    }
}

const CONNECTIONS_KEY_CHANGED: &str = "connections-key-changed";

pub(crate) fn refresh_connections_after_key_change(s: &mut State) {
    s.docs.remove("connections");
    s.settings_errors.retain(|key, _| {
        key != "connections"
            && !key.starts_with("connection-")
            && !key.starts_with("disconnect-connection-")
    });
    s.flags.retain(|key| !key.starts_with("confirm-app-"));
    if s.settings_pending.contains("connections") {
        s.flags.insert(CONNECTIONS_KEY_CHANGED.into());
    } else if integrations_open(s) {
        reload_resource(s, "connections");
    }
}

// Called after the old GET's pending flag is removed. It may neither claim a
// connection under the new credential nor display an error for the old one.
pub(crate) fn discard_stale_connections(s: &mut State) -> bool {
    if !s.flags.remove(CONNECTIONS_KEY_CHANGED) {
        return false;
    }
    if integrations_open(s) {
        reload_resource(s, "connections");
    }
    true
}

const CATALOG_QUEUED: &str = "catalog-search-queued";

fn search(s: &mut State) {
    if s.busy || s.field_is_composing("tool-catalog-search") {
        return;
    }
    if s.settings_pending.contains(CATALOG) {
        // Typing and clear stay responsive while the read-only request runs;
        // submission coalesces to the newest query instead of losing the intent.
        s.flags.insert(CATALOG_QUEUED.into());
        return;
    }
    let (Some(api), Some(handle)) = (s.api.clone(), s.handle.clone()) else {
        return;
    };
    let query = s.field("tool-catalog-search").to_owned();
    s.settings_errors.remove(CATALOG);
    s.settings_pending.insert(CATALOG.into());
    tokio::spawn(async move {
        let result = api
            .send::<Value>(Method::POST, CATALOG, Some(json!({"query":query})))
            .await;
        handle.update(move |s, _| finish_catalog(s, &query, result));
    });
}

fn finish_catalog(s: &mut State, requested: &str, result: Result<Value, String>) {
    s.settings_pending.remove(CATALOG);
    let key_changed = s.flags.remove(CATALOG_KEY_CHANGED);
    let queued = s.flags.remove(CATALOG_QUEUED);
    if key_changed || (queued && s.field("tool-catalog-search") != requested) {
        if integrations_open(s) && !s.flags.contains("tools-installed") {
            search(s);
        }
        return;
    }
    match result {
        Ok(doc) => {
            s.settings_errors.remove(CATALOG);
            s.store(CATALOG, doc);
        }
        Err(error) => {
            s.settings_errors.insert(CATALOG.into(), error);
        }
    }
}

fn flat_section(title: &str, rows: impl IntoIterator<Item = El>, t: Theme) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(label(title, DETAIL, t.secondary).px(16.0))
        .children(rows)
}

// One reserved list shell on first load, not a momentary empty list or fake
// disabled connection rows. Static silhouettes respect Reduce Motion.
fn loading_rows(title: &str, key: &str, t: Theme) -> El {
    col()
        .key(key)
        .w_full()
        .gap(4.0)
        .child(label(title, DETAIL, t.secondary).px(16.0))
        .children((0..2).map(|_| {
            row()
                .min_h(56.0)
                .w_full()
                .px(16.0)
                .gap(10.0)
                .items_center()
                .child(rune::el().size(32.0, 32.0).radius(8.0).fill(t.well))
                .child(
                    col()
                        .gap(6.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .child(rune::el().w(104.0).h(10.0).radius(3.0).fill(t.well))
                        .child(rune::el().w(72.0).h(8.0).radius(3.0).fill(t.well)),
                )
                .child(rune::el().size(16.0, 16.0).radius(4.0).fill(t.well).mr(8.0))
                .a11y_hidden()
        }))
}

fn app_name(id: &str, provided: &str) -> String {
    if !provided.trim().is_empty() {
        return provided.trim().to_owned();
    }
    match id {
        "gmail" => "Gmail".into(),
        "calendar" => "Google Calendar".into(),
        _ => id
            .split(['_', '-'])
            .filter(|word| !word.is_empty())
            .map(|word| {
                let mut chars = word.chars();
                chars.next().map_or_else(String::new, |ch| {
                    ch.to_uppercase().collect::<String>() + chars.as_str()
                })
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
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
    let catalog_doc = s.doc("connections/catalog");
    let key_configured = s.doc("onboarding")["keys"]["COMPOSIO_API_KEY"]["configured"].as_bool();
    let configured = key_configured != Some(false) && catalog_doc["configured"] != false;
    let search_pending = s.settings_pending.contains("connections/catalog");
    let choosing = s.flags.contains("choose-tool-source");
    let editing = source_editor_open(s);
    let search_visible = !installed && !choosing && !editing && configured;
    let disabled_search = s.busy;

    let search_box = row()
        .key("tool-catalog-search-box")
        .grow(1.0)
        .w(0.0)
        .min_w(0.0)
        .items_center()
        .gap(2.0)
        .h(34.0)
        .px(4.0)
        .radius(6.0)
        .fill(t.well)
        .border(1.0, t.strong_rule)
        .child(
            input(s, "tool-catalog-search", "Search apps", t)
                .label("Search apps")
                .single_line()
                .radius(4.0)
                .grow(1.0)
                .w(0.0)
                .min_w(0.0)
                .max_len(200)
                .px(6.0)
                .fill(Color::TRANSPARENT)
                .border(0.0, Color::TRANSPARENT)
                .disabled(disabled_search)
                .on_submit(|s, _| search(s)),
        )
        .child(
            if s.fields
                .get("tool-catalog-search")
                .is_none_or(|field| field.text.is_empty())
            {
                rune::el()
                    .size(32.0, 32.0)
                    .key("clear-search-slot")
                    .a11y_hidden()
            } else {
                icon_control(s, t, "clear-tool-catalog", "Clear search", "x", ICON_CLOSE)
                    .preserve_focus_on_press(true)
                    .disabled(disabled_search)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        s.clear_fields(&["tool-catalog-search"]);
                        search(s);
                        tx.focus("tool-catalog-search", true);
                    })
            },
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
            .preserve_focus_on_press(true)
            .disabled(disabled_search || s.field_is_composing("tool-catalog-search"))
            .on_press(|s: &mut State, tx: &mut Tx| {
                if s.field_is_composing("tool-catalog-search") {
                    return;
                }
                crate::settings::cue(s, tx, "search-tool-catalog", "search");
                search(s);
            }),
        );
    let control = row()
        .key("tool-catalog-tabs")
        .w_full()
        .pr(16.0)
        .gap(8.0)
        .items_center()
        .child(
            row()
                .gap(2.0)
                .role("tablist")
                .label("Connected app sections")
                .focus_group()
                .tab_always(true)
                .children(
                    [("Browse", false), ("Installed", true)].map(|(name, value)| {
                        action(name, t)
                            .key(format!("tools-tab-{name}"))
                            .role("tab")
                            .a11y_selected(value == installed)
                            .press_on_return()
                            .focus_selected(value == installed)
                            .preserve_focus_on_press(value == installed)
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
                                // The selected tab is not an implicit Cancel. Keep
                                // an unsaved editor until explicit dismissal or departure.
                                if value == s.flags.contains("tools-installed") {
                                    return;
                                }
                                clear_editor(s);
                                // A key belongs to Browse. Never leave an unsaved secret in a
                                // hidden editor when navigating to Installed.
                                if matches!(&s.setup_step, crate::onboarding::SetupStep::Key(_)) {
                                    crate::onboarding::reset_step(s);
                                }
                                if value {
                                    s.flags.insert("tools-installed".into());
                                } else {
                                    s.flags.remove("tools-installed");
                                    load_catalog(s);
                                }
                            })
                    }),
                ),
        )
        .child(if search_visible {
            search_box
        } else {
            space().key("catalog-toolbar-spacer")
        })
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
                reload_resource(s, "connections");
                reload_resource(s, "tool-sources");
                crate::settings::cue(s, tx, "refresh-connections", "refresh-cw");
                if !installed {
                    search(s);
                }
            }),
        )
        .child(if editing {
            rune::el()
                .size(32.0, 32.0)
                .key("add-tool-source-slot")
                .a11y_hidden()
        } else {
            icon_control(
                s,
                t,
                "add-tool-source",
                if choosing {
                    "Cancel adding source"
                } else {
                    "Add tool source"
                },
                if choosing { "x" } else { "plus" },
                if choosing { ICON_CLOSE } else { ICON_PLUS },
            )
            .expanded(choosing)
            .disabled(s.busy)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if choosing {
                    clear_editor(s);
                    crate::settings::cue(s, tx, "add-tool-source", "plus");
                    tx.focus("add-tool-source", tx.focus_visible());
                } else {
                    clear_editor(s);
                    if matches!(&s.setup_step, crate::onboarding::SetupStep::Key(_)) {
                        crate::onboarding::reset_step(s);
                    }
                    s.flags.insert("choose-tool-source".into());
                    crate::settings::cue(s, tx, "add-tool-source", "x");
                    tx.focus("add-composio", tx.focus_visible());
                }
            })
        });
    let mut pane = col()
        .key("connected-apps-content")
        .w_full()
        .gap(16.0)
        .child(control);
    if s.flags.contains("choose-tool-source") {
        return pane.child(
            flat_section(
                "Add source",
                [
                    navigation_row(s, "add-composio", "Composio", t)
                        .radius(8.0)
                        .on_press(|s: &mut State, tx: &mut Tx| {
                            clear_editor(s);
                            crate::onboarding::reset_step(s);
                            s.setup_step =
                                crate::onboarding::SetupStep::Key("COMPOSIO_API_KEY".into());
                            // Route to the canonical Integration keys section in Browse;
                            // the chooser doesn't create a second credential editor.
                            s.flags.remove("tools-installed");
                            tx.focus("COMPOSIO_API_KEY", true);
                            tx.scroll_into_view("key-form-COMPOSIO_API_KEY");
                        }),
                    navigation_row(s, "add-executor", "Executor", t)
                        .radius(8.0)
                        .on_press(|s: &mut State, tx: &mut Tx| open_editor(s, tx, true)),
                    navigation_row(s, "add-custom-mcp", "Custom MCP server", t)
                        .radius(8.0)
                        .on_press(|s: &mut State, tx: &mut Tx| open_editor(s, tx, false)),
                ],
                t,
            )
            .key("choose-tool-source")
            .on_key_preview(|s: &mut State, event, tx| {
                if event.key == rune::Key::Escape && !s.busy {
                    clear_editor(s);
                    tx.focus("add-tool-source", true);
                    true
                } else {
                    false
                }
            }),
        );
    } else if source_editor_open(s) {
        return pane.child(form(s, t));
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
                    .px(16.0)
                    .wrap_anywhere(),
            );
        }
    }
    // Avoid sending people into a sign-in flow that cannot work without a key.
    // Preserve the canonical key editor; the Installed tab still exposes remote MCP sources.
    if !installed && !configured {
        return pane
            .child(crate::onboarding::providers(s, t, "integration"))
            .child(
                label(
                    if key_configured == Some(true) {
                        if search_pending {
                            "Loading apps…"
                        } else {
                            "Refresh the app catalog."
                        }
                    } else {
                        "Add a Composio key to browse apps."
                    },
                    DETAIL,
                    t.secondary,
                )
                .key("catalog-unconfigured")
                .px(16.0)
                .w_full()
                .wrap_anywhere(),
            );
    }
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
                    app_name(id, string(entry, "name")),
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
                    let name = app_name(id, "");
                    apps.push((id.into(), (name, String::new())));
                }
            }
        }
    }
    let sources = remote_rows(s, t);
    let has_sources = !sources.is_empty();
    let sources_loading =
        installed && s.doc("tool-sources").is_null() && s.settings_pending.contains("tool-sources");
    if installed {
        if sources_loading {
            pane = pane.child(loading_rows(
                "Loading tool sources…",
                "loading-tool-sources",
                t,
            ));
        } else if has_sources {
            pane =
                pane.child(flat_section("Tool sources", sources, t).key("installed-tool-sources"));
        }
    }
    let connections_known = doc["statuses"].is_object();
    let apps_loading = (!connections_known && !s.settings_errors.contains_key("connections"))
        || (!installed && catalog_doc.is_null() && search_pending);
    let rows: Vec<_> = apps
        .into_iter()
        .filter(|(id, _)| {
            !installed || {
                let status = string(&doc["statuses"], id);
                !matches!(
                    status,
                    "" | "NOT_CONNECTED" | "DISCONNECTED" | "UNAVAILABLE"
                ) || s.settings_errors.contains_key(&format!("connection-{id}"))
                    || s.settings_pending.contains(&format!("connection-{id}"))
            }
        })
        .map(|(id, (name, description))| tool_app_row(s, t, doc, id, name, &description))
        .collect();
    if apps_loading {
        pane = pane.child(loading_rows("Loading apps…", "loading-apps", t));
    } else if !connections_known {
        // Resource-local errors above are the retry affordance's explanation.
        // Without an inventory, don't show false disconnected/empty status.
    } else if rows.is_empty() {
        if !installed
            || (!has_sources && !sources_loading && s.doc("tool-sources")["sources"].is_array())
        {
            pane = pane.child(
                label(
                    if installed {
                        "No connections yet"
                    } else if search_pending {
                        "Searching…"
                    } else if !query.is_empty() {
                        "No matching apps"
                    } else if s.settings_errors.contains_key("connections/catalog") {
                        "Apps unavailable"
                    } else {
                        "No apps available"
                    },
                    ROW,
                    t.secondary,
                )
                .px(16.0)
                .py(12.0),
            );
        }
    } else {
        let title = if installed {
            "Apps"
        } else if search_pending {
            "Searching…"
        } else if !catalog_doc.is_null() && s.settings_errors.contains_key(CATALOG) {
            "Previous results"
        } else if query.is_empty() {
            "Apps"
        } else {
            "Search results"
        };
        pane = pane.child(flat_section(title, rows, t).key("accounts-group"));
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
    fn text_present(rt: &rune::Runtime<State>, text: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(text))
    }

    #[test]
    fn first_load_and_error_never_claim_an_empty_or_connected_inventory() {
        let mut rt = runtime();
        rt.update(|s, _| {
            for path in ["connections", "tool-sources", CATALOG] {
                s.docs.remove(path);
                s.settings_pending.insert(path.into());
            }
        });
        rt.frame(0.);
        assert!(rt.find("loading-apps").is_some());
        assert!(rt.find("connect-gmail").is_none());
        rt.click("tools-tab-Installed");
        rt.frame(0.);
        assert!(rt.find("loading-apps").is_some());
        assert!(rt.find("loading-tool-sources").is_some());
        assert!(!text_present(&rt, "No connections yet"));
        rt.update(|s, _| {
            s.settings_pending.clear();
            s.settings_errors
                .insert("connections".into(), "Could not load apps.".into());
            s.settings_errors
                .insert("tool-sources".into(), "Could not load sources.".into());
        });
        rt.frame(0.);
        assert!(text_present(&rt, "Could not load apps."));
        assert!(text_present(&rt, "Could not load sources."));
        assert!(!text_present(&rt, "No connections yet"));
        rt.update(|s, _| {
            s.settings_errors.clear();
            s.docs.insert("connections", json!({"statuses":{}}));
            s.docs.insert("tool-sources", json!({"sources":[]}));
        });
        rt.frame(0.);
        assert!(text_present(&rt, "No connections yet"));
        assert!(rt.duplicate_keys().is_empty());
    }

    #[test]
    fn installed_rows_are_flat_and_only_one_removal_is_armed() {
        let mut rt = runtime();
        rt.update(|s, _| {
            s.docs.get_mut("connections").unwrap()["statuses"]["gmail"] = json!("ACTIVE");
        });
        rt.frame(0.);
        rt.click("tools-tab-Installed");
        rt.frame(0.);
        for key in ["accounts-group", "installed-tool-sources"] {
            let group = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap();
            assert_eq!(group.fill, rune::Color::TRANSPARENT);
            assert!(group.border_color.is_none());
        }
        rt.click("remove-source-fixture-source");
        rt.frame(0.);
        assert!(rt.find("confirm-source-fixture-source").is_some());
        rt.click("disconnect-gmail");
        rt.frame(0.);
        assert!(rt.find("confirm-source-fixture-source").is_none());
        assert!(rt.find("confirm-gmail").is_some());
        rt.click("cancel-disconnect-gmail");
        rt.frame(0.);
        rt.update(|s, _| {
            s.settings_errors
                .insert("connections".into(), "Could not refresh apps.".into());
        });
        rt.frame(0.);
        assert!(text_present(&rt, "Last known: connected"));
        assert!(
            rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some("Disconnect Gmail") && node.is_disabled())
        );
        rt.click("disconnect-gmail");
        rt.frame(0.);
        assert!(rt.find("confirm-gmail").is_none());
    }

    #[test]
    fn source_url_feedback_is_local_and_composition_never_submits() {
        let mut rt = runtime();
        rt.click("add-tool-source");
        rt.frame(0.);
        rt.click("add-custom-mcp");
        rt.frame(0.);
        rt.paste("New source");
        rt.frame(0.);
        rt.click(FIELDS[1]);
        rt.paste("http://example.com/mcp");
        rt.frame(0.);
        rt.click("connect-source");
        rt.frame(0.);
        assert!(
            rt.state
                .settings_errors
                .get("tool-source-form")
                .unwrap()
                .contains("HTTPS")
        );
        assert_eq!(rt.presented_focus_key(), Some(FIELDS[1]));
        assert!(!rt.state.busy);
        rt.update(|s, tx| {
            s.fields.insert(
                FIELDS[1].into(),
                rune::TextEdit::new("https://mcp.example.com/mcp"),
            );
            tx.focus(FIELDS[0], true);
        });
        rt.frame(0.);
        assert!(source_can_save(&rt.state));
        rt.ime(rune::Ime::Preedit("新".into(), None, Vec::new()));
        rt.frame(0.);
        assert!(rt.state.field_is_composing(FIELDS[0]));
        assert!(!source_can_save(&rt.state));
        assert!(rt.find("connect-source-composing").is_some());
        rt.click("connect-source-composing");
        rt.frame(0.);
        assert!(!rt.state.busy);
        assert!(valid_endpoint("https://mcp.example.com/mcp"));
        assert!(valid_endpoint("http://127.0.0.1:4312/mcp"));
        assert!(valid_endpoint("http://[::1]:4312/mcp"));
        for invalid in [
            "https://user:pw@example.com/mcp",
            "http://example.com",
            "https://example.com?q=token",
            "https://example.com#token",
            "ftp://example.com",
            "abc",
            "https://example.com/mcp endpoint",
        ] {
            assert!(!valid_endpoint(invalid), "{invalid}");
        }
    }

    #[test]
    fn queued_search_discards_older_results_and_uses_latest_query() {
        use std::io::Write;
        use std::net::{TcpListener, TcpStream};
        use std::time::{Duration, Instant};
        fn respond(mut stream: TcpStream, body: Value) {
            let payload = body.to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            )
            .unwrap();
        }
        fn pump_until(rt: &mut rune::Runtime<State>, ready: impl Fn(&State) -> bool) {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !ready(&rt.state) {
                assert!(Instant::now() < deadline, "request did not settle");
                rt.frame(0.05);
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let tokio = tokio::runtime::Runtime::new().unwrap();
        let _guard = tokio.enter();
        let app = crate::app();
        let handle = app.handle();
        let api = crate::api::Api::approval_fixture(listener.local_addr().unwrap());
        let mut rt = app.init(move || {
            let mut s = State::with_handle(handle);
            crate::settings::preview_integrations(&mut s);
            s.docs.insert(CATALOG, json!({"configured":true,"apps":[{"toolkit":"initial","name":"Initial results"}],"query":""}));
            s.api = Some(api);
            s
        }).headless_runtime((720.,510.),Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        let rect = rt.presented("tool-catalog-search").unwrap().0;
        rt.click("tool-catalog-search");
        rt.paste("calendar");
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.);
        let (first, payload) =
            crate::actions::take_test_post(&listener, "POST /connections/catalog HTTP/1.1");
        assert_eq!(payload, json!({"query":"calendar"}));
        rt.click("clear-tool-catalog");
        rt.frame(0.);
        assert_eq!(rt.presented_focus_key(), Some("tool-catalog-search"));
        rt.paste("design");
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.);
        assert!(rt.state.flags.contains(CATALOG_QUEUED));
        assert_eq!(rt.presented("tool-catalog-search").unwrap().0, rect);
        respond(
            first,
            json!({"configured":true,"query":"calendar","apps":[{"toolkit":"calendar"}]}),
        );
        pump_until(&mut rt, |s| !s.flags.contains(CATALOG_QUEUED));
        assert_eq!(rt.state.doc(CATALOG)["apps"][0]["toolkit"], "initial");
        let (second, payload) =
            crate::actions::take_test_post(&listener, "POST /connections/catalog HTTP/1.1");
        assert_eq!(payload, json!({"query":"design"}));
        respond(
            second,
            json!({"configured":true,"query":"design","apps":[{"toolkit":"figma","name":"Figma"}]}),
        );
        pump_until(&mut rt, |s| !s.settings_pending.contains(CATALOG));
        rt.frame(0.);
        assert_eq!(rt.state.doc(CATALOG)["query"], "design");
        assert!(rt.find("connect-figma").is_some());
        assert!(rt.find("connect-initial").is_none());
        assert_eq!(rt.presented("tool-catalog-search").unwrap().0, rect);
        assert_eq!(rt.presented_focus_key(), Some("tool-catalog-search"));
    }

    #[test]
    fn rejected_source_request_keeps_local_focus_and_navigation_clears_the_secret() {
        use std::io::Write;
        use std::net::TcpListener;
        use std::time::{Duration, Instant};
        for leave in [false, true] {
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
                    crate::settings::preview_integrations(&mut s);
                    s.api = Some(api);
                    s
                })
                .headless_runtime((720., 510.), Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.);
            rt.click("add-tool-source");
            rt.frame(0.);
            rt.click("add-custom-mcp");
            rt.frame(0.);
            for (field, sample) in [
                (FIELDS[0], "Local QA"),
                (FIELDS[1], "http://127.0.0.1:4312/mcp"),
                (FIELDS[2], "synthetic-secret-only"),
            ] {
                rt.click(field);
                rt.paste(sample);
                rt.frame(0.);
            }
            rt.click("connect-source");
            rt.frame(0.);
            let (mut stream, body) =
                crate::actions::take_test_post(&listener, "POST /tool-sources HTTP/1.1");
            assert_eq!(
                body,
                json!({"kind":"mcp","name":"Local QA","url":"http://127.0.0.1:4312/mcp","token":"synthetic-secret-only"})
            );
            assert!(rt.state.busy);
            assert!(text_present(&rt, "Checking server…"));
            assert!(
                rt.accessibility_tree()
                    .nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some("Cancel") && node.is_disabled())
            );
            if leave {
                rt.click("Home");
                rt.frame(0.);
                assert!(rt.state.page == crate::state::Page::Home);
                assert!(FIELDS.iter().all(|field| rt.state.field(field).is_empty()));
            }
            // A refused remote endpoint may include an arbitrary diagnostic. The UI never echoes it.
            let detail = json!({"detail":"synthetic-secret-only"}).to_string();
            write!(stream,"HTTP/1.1 422 Unprocessable Entity\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",detail.len(),detail).unwrap();
            drop(stream);
            let deadline = Instant::now() + Duration::from_secs(5);
            while rt.state.busy {
                assert!(Instant::now() < deadline);
                rt.frame(0.05);
                std::thread::sleep(Duration::from_millis(5));
            }
            rt.frame(0.);
            assert!(rt.elements().iter().all(|e| {
                !e.text
                    .as_deref()
                    .is_some_and(|v| v.contains("synthetic-secret-only"))
            }));
            if leave {
                assert!(rt.state.page == crate::state::Page::Home);
                assert!(rt.find("tool-source-form").is_none());
                assert!(FIELDS.iter().all(|field| rt.state.field(field).is_empty()));
                assert_ne!(rt.presented_focus_key(), Some(FIELDS[2]));
            } else {
                assert_eq!(rt.presented_focus_key(), Some(FIELDS[2]));
                assert_eq!(rt.state.field(FIELDS[2]), "synthetic-secret-only");
                assert!(text_present(
                    &rt,
                    "Couldn’t verify this tool source. Check its URL and access token."
                ));
                rt.click("cancel-tool-source");
                rt.frame(0.);
                assert!(FIELDS.iter().all(|field| rt.state.field(field).is_empty()));
                assert_eq!(rt.presented_focus_key(), Some("add-tool-source"));
            }
        }
    }

    #[test]
    fn verified_key_change_never_restores_an_inventory_from_the_old_credential() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::{TcpListener, TcpStream};
        use std::time::{Duration, Instant};
        fn take_get(listener: &TcpListener) -> TcpStream {
            let deadline = Instant::now() + Duration::from_secs(5);
            let (stream, _) = loop {
                match listener.accept() {
                    Ok(value) => break value,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("Expected local GET: {e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "GET /connections HTTP/1.1");
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
            }
            stream
        }
        fn response(mut stream: TcpStream, status: &str, body: Value) {
            let payload = body.to_string();
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            )
            .unwrap();
        }
        for old_ok in [true, false] {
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
                    crate::settings::preview_integrations(&mut s);
                    s.docs.insert(
                        "tool-sources",
                        json!({"sources":[{"id":"preserved-mcp","name":"Local"}]}),
                    );
                    s.docs.get_mut("connections").unwrap()["statuses"]["gmail"] = json!("ACTIVE");
                    s.settings_errors
                        .insert("connection-gmail".into(), "Old-key error".into());
                    s.api = Some(api);
                    s
                })
                .headless_runtime((720., 510.), Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.);
            rt.update(|s, _| reload_resource(s, "connections"));
            rt.frame(0.);
            let first = take_get(&listener);
            rt.update(|s, _| refresh_connections_after_key_change(s));
            rt.frame(0.);
            assert!(rt.state.flags.contains(CONNECTIONS_KEY_CHANGED));
            assert!(rt.state.doc("connections").is_null());
            assert!(!rt.state.settings_errors.contains_key("connection-gmail"));
            assert!(rt.find("loading-apps").is_some());
            assert!(rt.find("disconnect-gmail").is_none());
            assert_eq!(
                rt.state.doc("tool-sources")["sources"][0]["id"],
                "preserved-mcp"
            );
            response(
                first,
                if old_ok {
                    "200 OK"
                } else {
                    "503 Service Unavailable"
                },
                json!({"statuses":{"gmail":"ACTIVE"}}),
            );
            let deadline = Instant::now() + Duration::from_secs(5);
            while rt.state.flags.contains(CONNECTIONS_KEY_CHANGED) {
                assert!(Instant::now() < deadline);
                rt.frame(0.05);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(rt.state.doc("connections").is_null());
            assert!(!rt.state.settings_errors.contains_key("connections"));
            let second = take_get(&listener);
            response(
                second,
                "200 OK",
                json!({"statuses":{"gmail":"DISCONNECTED"}}),
            );
            while rt.state.settings_pending.contains("connections") {
                assert!(Instant::now() < deadline);
                rt.frame(0.05);
                std::thread::sleep(Duration::from_millis(5));
            }
            rt.frame(0.);
            assert_eq!(
                rt.state.doc("connections")["statuses"]["gmail"],
                "DISCONNECTED"
            );
            assert!(rt.find("connect-gmail").is_some());
            assert!(rt.find("disconnect-gmail").is_none());
        }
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
        rt.click("tools-tab-Browse");
        rt.frame(0.);
        assert_eq!(rt.state.field("COMPOSIO_API_KEY"), "unsaved-fixture-only");
        assert!(rt.find("COMPOSIO_API_KEY").is_some());
        assert_eq!(rt.presented_focus_key(), Some("COMPOSIO_API_KEY"));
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
    fn integration_key_rows_share_app_resting_surface_and_keep_hover_and_editor() {
        for size in [(720.0, 510.0), (1120.0, 780.0)] {
            for dark in [false, true] {
                let mut rt = crate::app()
                    .init(move || {
                        let mut s = State::default();
                        crate::settings::gate_preview(&mut s, "integrations", dark);
                        s
                    })
                    .headless_runtime(size, Env::default());
                rt.set_system_reduced_motion(true);
                rt.frame(0.0);
                let elements = rt.elements();
                let body = elements
                    .iter()
                    .find(|e| e.key.as_deref() == Some("integration-key-body"))
                    .unwrap();
                assert_eq!(body.fill, rune::Color::TRANSPARENT);
                assert!(body.border_color.is_none());
                assert!(!elements.iter().any(|e| {
                    e.path.contains("integration-key-list")
                        && e.key
                            .as_deref()
                            .is_some_and(|key| key.starts_with("settings-divider-"))
                }));
                let provider = elements
                    .iter()
                    .find(|e| {
                        e.key.as_deref() == Some("provider-label-and-action")
                            && e.path.contains("provider-COMPOSIO_API_KEY")
                    })
                    .unwrap();
                let gmail = elements
                    .iter()
                    .find(|e| e.key.as_deref() == Some("app-row-gmail"))
                    .unwrap();
                assert_eq!(provider.fill, gmail.fill);
                assert_eq!(provider.radius, gmail.radius);
                let ([app_x, _, app_w, _], _) = rt.presented("connect-gmail").unwrap();
                let ([provider_x, _, provider_w, _], _) =
                    rt.presented("select-COMPOSIO_API_KEY").unwrap();
                assert!((app_x + app_w - provider_x - provider_w).abs() < 1.0);
                let (x, y) = rt.find("select-COMPOSIO_API_KEY").unwrap();
                rt.pointer_move(x, y);
                rt.frame(0.0);
                rt.settle_all();
                let elements = rt.elements();
                let hovered = elements
                    .iter()
                    .find(|e| e.key.as_deref() == Some("select-COMPOSIO_API_KEY"))
                    .unwrap();
                assert!(
                    hovered.hover > 0.0 || hovered.fill != rune::Color::TRANSPARENT,
                    "the action lost its hover state"
                );
                rt.click("select-COMPOSIO_API_KEY");
                rt.frame(0.0);
                assert!(rt.find("key-form-COMPOSIO_API_KEY").is_some());
                assert_eq!(rt.presented_focus_key(), Some("COMPOSIO_API_KEY"));
            }
        }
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
        rt.click("tools-tab-Browse");
        rt.frame(0.);
        assert!(rt.find("tool-source-form").is_some());
        assert_eq!(rt.state.field(FIELDS[2]), "fixture-secret-only");
        assert_eq!(rt.presented_focus_key(), Some(FIELDS[2]));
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
    #[test]
    fn browse_keeps_catalog_identity_and_geometry_when_mark_loads() {
        let mut rt = runtime();
        for size in [(720., 510.), (1120., 780.)] {
            rt.set_viewport(size, 1.0);
            rt.frame(0.);
            let mark = rt.presented("app-mark-figma").unwrap().0;
            let copy = rt.presented("app-copy-figma").unwrap().0;
            let action = rt.presented("connect-figma").unwrap().0;
            rt.update(|s, _| crate::tool_logos::fixture_mark(s, "figma"));
            rt.frame(0.);
            assert!(rt.find("app-name-figma").is_some());
            assert!(rt.find("toolkit-logo-figma").is_some());
            assert_eq!(rt.presented("app-mark-figma").unwrap().0, mark);
            assert_eq!(rt.presented("app-copy-figma").unwrap().0, copy);
            assert_eq!(rt.presented("connect-figma").unwrap().0, action);
            assert_eq!(mark[2..], [32.0, 32.0]);
            assert!(rt.duplicate_keys().is_empty());
        }
    }

    #[test]
    fn catalog_clear_restores_field_focus_and_does_not_shift_search_target() {
        let mut rt = runtime();
        let search = rt.presented("search-tool-catalog").unwrap().0;
        let field = rt.presented("tool-catalog-search").unwrap().0;
        rt.click("tool-catalog-search");
        rt.paste("project management");
        rt.frame(0.);
        assert_eq!(rt.state.field("tool-catalog-search"), "project management");
        assert!(rt.find("clear-tool-catalog").is_some());
        assert_eq!(rt.presented("search-tool-catalog").unwrap().0, search);
        assert_eq!(rt.presented("tool-catalog-search").unwrap().0, field);
        rt.click("clear-tool-catalog");
        rt.frame(0.);
        assert!(rt.state.field("tool-catalog-search").is_empty());
        assert_eq!(rt.presented_focus_key(), Some("tool-catalog-search"));
        assert!(rt.find("clear-tool-catalog").is_none());
        assert_eq!(rt.presented("search-tool-catalog").unwrap().0, search);
    }

    #[test]
    fn key_change_discards_stale_catalog_success_and_failure() {
        for old in [
            Ok(json!({"configured":true,"apps":[{"toolkit":"gmail"}]})),
            Err("Old credential error".to_owned()),
        ] {
            let mut s = State::default();
            crate::settings::preview_integrations(&mut s);
            s.docs.insert(CATALOG, json!({"configured":true,"apps":[]}));
            s.settings_pending.insert(CATALOG.into());
            s.settings_errors.insert(CATALOG.into(), "Old error".into());
            refresh_catalog_after_key_change(&mut s);
            assert!(s.flags.contains(CATALOG_KEY_CHANGED));
            assert!(s.doc(CATALOG).is_null());
            assert!(!s.settings_errors.contains_key(CATALOG));
            finish_catalog(&mut s, "", old);
            assert!(!s.flags.contains(CATALOG_KEY_CHANGED));
            assert!(s.doc(CATALOG).is_null());
            assert!(!s.settings_errors.contains_key(CATALOG));
            assert!(!s.settings_pending.contains(CATALOG));
            finish_catalog(
                &mut s,
                "",
                Ok(json!({"configured":false,"apps":[],"query":""})),
            );
            assert_eq!(s.doc(CATALOG)["configured"], false);
        }
    }

    #[test]
    fn catalog_missing_key_does_not_offer_impossible_sign_in_and_preserves_mcp() {
        let mut rt = runtime();
        rt.update(|s, _| {
            s.docs.get_mut("onboarding").unwrap()["keys"]["COMPOSIO_API_KEY"]["configured"] =
                json!(false);
        });
        rt.frame(0.);
        assert!(rt.find("catalog-unconfigured").is_some());
        assert!(rt.find("select-COMPOSIO_API_KEY").is_some());
        assert!(rt.find("connect-figma").is_none());
        assert!(rt.find("tool-catalog-search").is_none());
        rt.click("tools-tab-Installed");
        rt.frame(0.);
        assert!(rt.find("source-fixture-source").is_some());
    }

    #[test]
    fn pending_and_retired_sign_ins_have_distinct_accessible_statuses() {
        let mut rt = runtime();
        for (status, text) in [
            ("CONNECT_REQUESTED", "Waiting for sign-in"),
            ("INITIATED", "Waiting for sign-in"),
            ("INITIALIZING", "Waiting for sign-in"),
            ("EXPIRED", "Sign-in expired"),
            ("REVOKED", "Access revoked"),
            ("DISABLED", "Disabled"),
            ("FAILED", "Sign-in failed"),
            ("INACTIVE", "Not active"),
        ] {
            rt.update(|s, _| {
                s.docs.get_mut("connections").unwrap()["statuses"]["gmail"] = json!(status);
            });
            rt.frame(0.);
            assert_eq!(
                rt.elements()
                    .into_iter()
                    .find(|part| part.key.as_deref() == Some("app-status-gmail"))
                    .unwrap()
                    .text
                    .as_deref(),
                Some(text)
            );
            let label = rt
                .elements()
                .into_iter()
                .find(|part| part.key.as_deref() == Some("connect-gmail"))
                .unwrap()
                .label
                .unwrap();
            if matches!(status, "CONNECT_REQUESTED" | "INITIATED" | "INITIALIZING") {
                assert_eq!(label, "Continue Gmail sign-in");
            } else {
                assert_eq!(label, "Connect Gmail sign-in");
            }
        }
    }

    #[test]
    fn chooser_and_inline_confirmations_escape_without_leaving_secrets_or_losing_focus() {
        let mut rt = runtime();
        let escape = || rune::KeyEvent {
            key: rune::Key::Escape,
            mods: Default::default(),
        };
        rt.click("add-tool-source");
        rt.frame(0.);
        assert_eq!(rt.presented_focus_key(), Some("add-composio"));
        rt.key(escape());
        rt.frame(0.);
        assert!(rt.find("choose-tool-source").is_none());
        assert_eq!(rt.presented_focus_key(), Some("add-tool-source"));
        rt.click("tools-tab-Installed");
        rt.frame(0.);
        rt.click("remove-source-fixture-source");
        rt.frame(0.);
        assert!(rt.find("confirm-source-fixture-source").is_some());
        rt.key(escape());
        rt.frame(0.);
        assert!(rt.find("confirm-source-fixture-source").is_none());
        assert_eq!(
            rt.presented_focus_key(),
            Some("remove-source-fixture-source")
        );
        rt.update(|s, _| {
            s.docs.get_mut("connections").unwrap()["statuses"]["gmail"] = json!("ACTIVE");
        });
        rt.frame(0.);
        rt.click("disconnect-gmail");
        rt.frame(0.);
        assert!(rt.find("confirm-gmail").is_some());
        rt.key(escape());
        rt.frame(0.);
        assert!(rt.find("confirm-gmail").is_none());
        assert_eq!(rt.presented_focus_key(), Some("disconnect-gmail"));
    }

    #[test]
    fn worst_case_catalog_keeps_control_and_name_lanes_inside_workspace() {
        let mut rt = runtime();
        for theme in ["studio", "paper", "stone"] {
            for mode in ["light", "dark"] {
                for size in [(720., 510.), (1120., 780.)] {
                    rt.set_viewport(size, 1.0);
                    rt.update(|s,_| {
                        s.docs.get_mut("settings").unwrap()["appearance"] = json!({"theme":theme,"mode":mode});
                        s.docs.insert(CATALOG,json!({"configured":true,"query":"research","apps":[
                            {"toolkit":"international","name":"International Research and Experimental Development Center 東京大学・国際研究部","description":"Collaborate with research teams on unpublished manuscripts, organize review checklists, coordinate resources, and manage cross-institutional research paperwork."},
                            {"toolkit":"unfamiliar_app","name":"","description":" "},
                            {"toolkit":"calendar","name":"Google Calendar","description":"Manage events"}
                        ]}));
                        s.settings_errors.insert("connection-calendar".into(),"Couldn’t complete this sign-in; the provider could not verify the connection. Check the connected account and retry. Please try again in a moment.".into());
                        crate::tool_logos::fixture_mark(s,"international");
                    });
                    rt.frame(0.);
                    let [x, _, w, _] = rt.presented("settings-grid").unwrap().0;
                    let action_x = rt.presented("connect-international").unwrap().0[0];
                    for toolkit in ["international", "unfamiliar_app", "calendar"] {
                        let [rx, _, rw, _] = rt.presented(&format!("app-row-{toolkit}")).unwrap().0;
                        let [cx, _, cw, _] =
                            rt.presented(&format!("app-copy-{toolkit}")).unwrap().0;
                        let [ax, _, aw, _] = rt.presented(&format!("connect-{toolkit}")).unwrap().0;
                        assert!(rx >= x && rx + rw <= x + w + 0.5);
                        assert!(cx + cw <= ax + 0.5, "{toolkit}");
                        assert!(ax + aw <= x + w);
                        assert_eq!(ax, action_x);
                    }
                    assert_eq!(
                        rt.elements()
                            .into_iter()
                            .find(|part| part.key.as_deref() == Some("app-name-unfamiliar_app"))
                            .unwrap()
                            .text
                            .as_deref(),
                        Some("Unfamiliar App")
                    );
                    assert!(rt.find("error-calendar").is_some());
                    assert!(rt.duplicate_keys().is_empty());
                }
            }
        }
    }

    #[test]
    fn add_composio_reveals_real_key_editor_under_full_catalog() {
        let mut rt = runtime();
        rt.update(|s,_| {
            let apps=(0..24).map(|i|json!({"toolkit":format!("app_{i}"),"name":format!("Application {i}"),"description":"Interact with app data"})).collect::<Vec<_>>();
            s.docs.insert(CATALOG,json!({"configured":true,"apps":apps,"query":""}));
        });
        rt.frame(0.);
        rt.click("add-tool-source");
        rt.frame(0.);
        rt.click("add-composio");
        rt.settle_all();
        rt.frame(0.);
        let editor = rt
            .elements()
            .into_iter()
            .find(|part| part.key.as_deref() == Some("COMPOSIO_API_KEY"))
            .unwrap();
        assert_eq!(rt.presented_focus_key(), Some("COMPOSIO_API_KEY"));
        assert!(
            editor.visible[3] >= editor.rect[3] - 0.5,
            "editor was not revealed: {:?}",
            editor.visible
        );
    }

    #[test]
    fn source_inventory_maximum_keeps_removal_visible_and_empty_disclosure_inert() {
        let mut rt = runtime();
        rt.update(|s,_| {
            let tools=(0..512).map(|i|json!({"name":format!("research_tool_{i:03}_international_team_resources"),"description":"Look up a research institution's archived project records."})).collect::<Vec<_>>();
            s.docs.insert("tool-sources",json!({"sources":[
                {"id":"fixture-source","name":"International Research and Experimental Development Center","kind":"mcp","tool_count":512,"tools":tools},
                {"id":"no-tools","name":"Empty source","kind":"mcp","tool_count":0,"tools":[]}
            ]}));
        });
        rt.click("tools-tab-Installed");
        rt.frame(0.);
        assert!(rt.find("source-details-no-tools").is_none());
        rt.click("source-details-fixture-source");
        rt.frame(0.);
        let tools = rt.presented("tools-fixture-source").unwrap().0;
        assert!(tools[3] <= 180.5);
        let start = rt.presented("remove-source-fixture-source").unwrap().0;
        rt.click("remove-source-fixture-source");
        rt.frame(0.);
        assert_eq!(
            rt.presented("remove-source-slot-fixture-source").unwrap().0,
            start
        );
        let confirm = rt
            .elements()
            .into_iter()
            .find(|part| part.key.as_deref() == Some("confirm-remove-fixture-source"))
            .unwrap();
        assert!(confirm.visible[3] >= confirm.rect[3] - 0.5);
        assert!(rt.duplicate_keys().is_empty());
    }

    #[test]
    #[ignore = "opt-in local native visual proof (fixture-only)"]
    fn capture_catalog_native_matrix() {
        let folder = std::env::var_os("BUD_CATALOG_QA_DIR").expect("set BUD_CATALOG_QA_DIR");
        let dir = std::path::Path::new(&folder);
        std::fs::create_dir_all(dir).unwrap();
        for size in [(720u32, 510u32), (1120, 780)] {
            for mode in ["light", "dark"] {
                // Real Rune app, data-only fixture; BUD_PREVIEW_LOGOS optionally supplies
                // previously fetched public brand assets and previews never initiate requests.
                let mut rt = crate::app().init(move || {
                    let mut s=State::default();
                    crate::settings::preview_integrations(&mut s);
                    s.docs.get_mut("settings").unwrap()["appearance"]["mode"]=json!(mode);
                    s.docs.get_mut("onboarding").unwrap()["keys"]["COMPOSIO_API_KEY"]["configured"]=json!(true);
                    s.docs.insert("connections",json!({"statuses":{"gmail":"ACTIVE","calendar":"CONNECT_REQUESTED"}}));
                    s.store(CATALOG,json!({"configured":true,"query":"","apps":[
                        {"toolkit":"gmail","name":"Gmail","description":"Read and manage mail"},
                        {"toolkit":"googlecalendar","name":"Google Calendar","description":"Create and manage events"},
                        {"toolkit":"figma","name":"Figma","description":"Design files and comments"},
                        {"toolkit":"slack","name":"Slack","description":"Search conversations and send messages"},
                        {"toolkit":"notion","name":"Notion","description":"Browse, create and edit pages"},
                        {"toolkit":"research_catalog","name":"International Research and Experimental Development Center","description":"Collaborate with cross-institutional research teams on unpublished manuscripts, organize review checklists, coordinate resources and manage paperwork."}
                    ]}));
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
                    std::fs::write(
                        dir.join(format!("catalog-{tag}-{mode}-{}.rgba", size.0)),
                        pixels,
                    )
                    .unwrap();
                };
                capture(&mut rt, "browse");
                let [x, y, w, h] = rt.presented("app-row-figma").unwrap().0;
                rt.pointer_move(x + w / 2., y + h / 2.);
                rt.frame(0.);
                capture(&mut rt, "hover");
                rt.pointer_move(0., 0.);
                rt.update(|s, _| {
                    s.fields
                        .insert("tool-catalog-search".into(), rune::TextEdit::new("design"));
                    let first = s.doc(CATALOG)["apps"][2].clone();
                    s.store(
                        CATALOG,
                        json!({"configured":true,"query":"design","apps":[first]}),
                    );
                });
                capture(&mut rt, "search");
                rt.update(|s, _| {
                    s.store(
                        CATALOG,
                        json!({"configured":true,"query":"design","apps":[]}),
                    );
                });
                capture(&mut rt, "empty");
                rt.update(|s,_| {
                    s.docs.get_mut("onboarding").unwrap()["keys"]["COMPOSIO_API_KEY"]["configured"]=json!(false);
                    s.store(CATALOG,json!({"configured":false,"query":"","apps":[]}));
                });
                capture(&mut rt, "missing-key");
            }
        }
    }
}
