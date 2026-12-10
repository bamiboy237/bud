use reqwest::Method;
use rune::{Color, Cursor, El, col, el, row};
use serde_json::{Value, json};

use crate::{
    state::{Page, State, Tab, items, string},
    theme::{
        BODY, LABEL, META, ROW_TITLE, TITLE, Theme, button, card, content, control, dot, hairline,
        input, label, paragraph, space,
    },
};

const TABS: [(Tab, &str); 5] = [
    (Tab::General, "General"),
    (Tab::Appearance, "Appearance"),
    (Tab::Integrations, "Integrations"),
    (Tab::Memory, "Memory"),
    (Tab::Computers, "Computers"),
];
const CHEVRON: &str = "M5 8l5 5 5-5";

pub fn view(s: &State, t: Theme) -> El {
    let tabs = row()
        .key("settings-tabs")
        .gap(22.0)
        .w_full()
        .children(TABS.map(|(tab, name)| {
            let active = tab == s.tab;
            col()
                .key(name)
                .role("tab")
                .label(name)
                .a11y_selected(active)
                .focusable(true)
                .focus_ring(1.0, 2.0, t.accent)
                .cursor(Cursor::Pointer)
                .gap(9.0)
                .child(label(
                    name,
                    LABEL,
                    if active { t.secondary } else { t.muted },
                ))
                .child(
                    el().w_full()
                        .h(1.0)
                        .fill(if active { t.ink } else { Color::TRANSPARENT }),
                )
                .on_press(move |s: &mut State| s.select_tab(tab))
        }));
    let pane = match s.tab {
        Tab::General => general(s, t).key("general-tab"),
        Tab::Appearance => appearance(s, t).key("appearance-tab"),
        Tab::Integrations => integrations(s, t).key("integrations-tab"),
        Tab::Memory => memory(s, t).key("memory-tab"),
        Tab::Computers => computers(s, t).key("computers-tab"),
    };
    crate::scroll(
        content(592.0)
            .pt(36.0)
            .gap(18.0)
            .child(label("Settings", TITLE, t.ink))
            .child(col().child(tabs).child(hairline(t)))
            .child(pane),
    )
}

fn pair(title: &str, detail: &str, control: El, t: Theme) -> El {
    let mut left = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(label(title, ROW_TITLE, t.row_ink).w_full().wrap());
    if !detail.is_empty() {
        left = left.child(label(detail, META, t.muted).w_full().wrap());
    }
    row()
        .key(title.to_owned())
        .w_full()
        .gap(14.0)
        .px(16.0)
        .py(14.0)
        .items_center()
        .child(left)
        .child(control)
}

fn group(rows: impl IntoIterator<Item = El>, t: Theme) -> El {
    let mut group = card(t);
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            group = group.child(col().px(16.0).child(hairline(t)));
        }
        group = group.child(row);
    }
    group
}

fn patch(s: &mut State, patch: Value) {
    s.mutate(
        Method::PATCH,
        "settings",
        Some(patch),
        Some("settings"),
        |_, _, _| {},
    );
}

fn general(s: &State, t: Theme) -> El {
    let doc = s.doc("settings");
    let name = string(doc, "owner_name");
    let name_hint = if name.is_empty() { "Your name" } else { name };
    let model = if let Some(model) = doc["default_model"].as_str() {
        model
    } else {
        s.doc("onboarding")["active_model"]
            .as_str()
            .unwrap_or("Automatic")
    };

    let save_name = |s: &mut State| {
        let Some(edit) = s.fields.get("owner-name") else {
            return;
        };
        s.mutate(
            Method::PATCH,
            "settings",
            Some(json!({"owner_name": edit.text.trim()})),
            Some("settings"),
            |s, _, _| {
                s.clear_fields(&["owner-name"]);
                s.load("home");
            },
        );
    };
    let name_control = row()
        .gap(7.0)
        .items_center()
        .child(
            input(s, "owner-name", name_hint, t)
                .label("Owner name")
                .w(156.0)
                .single_line()
                .on_submit(move |s: &mut State, _| save_name(s)),
        )
        .child(
            button("Save", t, false)
                .disabled(s.busy || !s.fields.contains_key("owner-name"))
                .on_press(save_name),
        );
    let mode_control = row()
        .h(30.0)
        .padding(2.0)
        .gap(2.0)
        .radius(7.0)
        .fill(t.fill)
        .border(1.0, t.strong_rule)
        .children(
            [("Auto", "auto"), ("Strict", "strict")].map(|(name, mode)| {
                let active = doc["approval_mode"] == mode;
                button(name, t, active)
                    .h(26.0)
                    .radius(5.0)
                    .border(0.0, Color::TRANSPARENT)
                    .fill(if active { t.ink } else { Color::TRANSPARENT })
                    .a11y_selected(active)
                    .disabled(s.busy)
                    .on_press(move |s: &mut State| patch(s, json!({"approval_mode": mode})))
            }),
        );
    let mut rows = vec![
        pair(
            "Owner name",
            "The name Bud uses when it greets you.",
            name_control,
            t,
        ),
        pair(
            "Approval mode",
            "Choose how Bud asks before it takes action.",
            mode_control,
            t,
        ),
        pair(
            "Default model",
            "",
            control(model, t, false, Some(CHEVRON))
                .on_press(|s: &mut State| s.model_open = !s.model_open),
            t,
        ),
    ];
    if s.model_open {
        let mut choices = col().w_full().px(16.0).py(8.0).gap(4.0).child(model_option(
            s,
            t,
            "Automatic",
            "",
            true,
        ));
        choices = choices.children(items(s.doc("models")).iter().map(|model| {
            let id = string(model, "id");
            model_option(s, t, id, id, model["configured"] == true)
        }));
        rows.push(choices);
    }
    rows.push(pair(
        "Model access",
        "Manage ChatGPT sign-in and provider keys.",
        button("Manage", t, false).on_press(|s: &mut State| {
            s.onboarding_open = true;
            s.load("onboarding");
        }),
        t,
    ));
    group(rows, t)
}

fn model_option(s: &State, t: Theme, title: &str, id: &str, configured: bool) -> El {
    let id = id.to_owned();
    row()
        .key(title.to_owned())
        .w_full()
        .gap(10.0)
        .items_center()
        .px(9.0)
        .h(31.0)
        .radius(5.0)
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .focus_ring(1.0, 0.0, t.accent)
        .hover_fill(t.hover)
        .disabled(s.busy || !configured)
        .child(label(title, LABEL, t.ink))
        .child(space())
        .child(label(
            if configured { "" } else { "Set up provider" },
            META,
            t.secondary,
        ))
        .on_press(move |s: &mut State| {
            let model = (!id.is_empty()).then_some(&id);
            s.mutate(
                Method::PATCH,
                "settings",
                Some(json!({"default_model":model})),
                Some("settings"),
                |s, _, _| s.model_open = false,
            );
        })
}

fn appearance(s: &State, t: Theme) -> El {
    let current = &s.doc("settings")["appearance"];
    let themes = row().gap(9.0).children(
        [("Stone", "stone"), ("Studio", "studio"), ("Paper", "paper")].map(|(name, preset)| {
            let swatch = Theme::new(
                &json!({"theme":preset,"mode":current["mode"]}),
                t.canvas.luminance() < 0.5,
            );
            let active = current["theme"] == preset;
            col()
                .key(name)
                .role("button")
                .label(name)
                .a11y_selected(active)
                .focusable(true)
                .focus_ring(1.0, 2.0, t.accent)
                .cursor(Cursor::Pointer)
                .disabled(s.busy)
                .gap(6.0)
                .padding(6.0)
                .radius(7.0)
                .border(1.0, if active { t.accent } else { t.rule })
                .hover_fill(t.hover)
                .child(
                    row()
                        .size(62.0, 30.0)
                        .clip_rounded(3.0)
                        .fill(swatch.canvas)
                        .border(1.0, t.rule)
                        .child(el().w(14.0).h_full().fill(swatch.rail))
                        .child(
                            el().size(28.0, 12.0)
                                .ml(7.0)
                                .mt(8.0)
                                .radius(3.0)
                                .fill(swatch.card)
                                .border(1.0, swatch.rule),
                        ),
                )
                .child(label(name, META, t.ink))
                .on_press(move |s: &mut State| patch(s, json!({"appearance":{"theme":preset}})))
        }),
    );
    let modes = row().gap(4.0).children(
        [("Light", "light"), ("Dark", "dark"), ("System", "system")].map(|(name, mode)| {
            button(name, t, current["mode"] == mode)
                .a11y_selected(current["mode"] == mode)
                .disabled(s.busy)
                .on_press(move |s: &mut State| patch(s, json!({"appearance":{"mode":mode}})))
        }),
    );
    group(
        [
            pair("Theme", "", themes, t),
            pair("Color mode", "", modes, t),
        ],
        t,
    )
}

fn integrations(s: &State, t: Theme) -> El {
    let doc = s.doc("connections");
    if doc.is_null() {
        return col()
            .w_full()
            .child(label("Loading integrations…", BODY, t.secondary))
            .child(button("Refresh", t, false).on_press(|s: &mut State| s.load("connections")));
    }
    let rows = [("gmail", "Gmail"), ("calendar", "Google Calendar")].map(|(toolkit, name)| {
        let status = string(&doc["statuses"], toolkit);
        let detail = match status {
            "ACTIVE" => "Connected",
            "CONNECT_REQUESTED" => "Waiting for sign-in",
            "UNAVAILABLE" => "Unavailable",
            _ => "Not connected",
        };
        let control = if status == "ACTIVE" {
            row()
                .items_center()
                .gap(7.0)
                .child(dot(t.good, 6.0))
                .child(label("Connected", META, t.secondary))
        } else {
            let resume = status == "CONNECT_REQUESTED";
            button(if resume { "Continue" } else { "Connect" }, t, false)
                .disabled(s.busy)
                .on_press(move |s: &mut State| {
                    s.mutate(
                        Method::POST,
                        format!("connections/{toolkit}/connect"),
                        Some(json!({"resume":resume})),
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
            if status == "ACTIVE" { "" } else { detail },
            control,
            t,
        )
    });
    let mut pane = col().w_full().child(group(rows, t)).child(
        row()
            .pt(12.0)
            .justify_end()
            .child(button("Refresh", t, false).on_press(|s: &mut State| s.load("connections"))),
    );
    if let Some(keys) = s.doc("onboarding")["keys"].as_object() {
        pane = pane.child(label("Integration keys", LABEL, t.ink).pt(16.0).pb(10.0));
        for (key, spec) in keys
            .iter()
            .filter(|(_, spec)| spec["group"] == "integration")
        {
            pane = pane
                .child(crate::onboarding::provider(s, t, key, spec).py(8.0))
                .child(hairline(t));
        }
    }
    pane
}

fn memory(s: &State, t: Theme) -> El {
    let keys = ["memory-title", "memory-note"];
    let mut pane = col()
        .w_full()
        .gap(11.0)
        .child(input(s, keys[0], "Title", t).w_full().single_line())
        .child(
            input(s, keys[1], "What should Bud remember?", t)
                .w_full()
                .min_h(65.0),
        )
        .child(
            row().justify_end().child(
                button("Save note", t, true)
                    .disabled(s.busy || keys.iter().any(|key| s.field(key).is_empty()))
                    .on_press(move |s: &mut State| {
                        let note = json!({"title":s.field(keys[0]), "body":s.field(keys[1])});
                        s.mutate(
                            Method::POST,
                            "memory",
                            Some(note),
                            Some("memory"),
                            move |s, _, _| s.clear_fields(&keys),
                        );
                    }),
            ),
        );
    let doc = s.doc("memory");
    if doc.is_null() {
        pane = pane.child(label("Loading memory…", BODY, t.secondary));
    } else if items(&doc["items"]).is_empty() {
        pane = pane.child(label("No saved notes.", BODY, t.secondary));
    }
    pane.children(items(&doc["items"]).iter().map(|item| {
        let id = string(item, "id");
        let retracted = item["status"] == "retracted";
        let path = format!("memory/{id}");
        col()
            .key(id)
            .w_full()
            .gap(7.0)
            .child(hairline(t))
            .child(
                row()
                    .items_center()
                    .gap(9.0)
                    .child(
                        label(string(item, "title"), LABEL, t.ink)
                            .w_full()
                            .wrap()
                            .grow(1.0),
                    )
                    .child(if retracted {
                        label("Retracted", META, t.secondary)
                    } else {
                        button("Retract", t, false).disabled(s.busy).on_press(
                            move |s: &mut State| {
                                s.mutate(Method::DELETE, &path, None, Some("memory"), |_, _, _| {})
                            },
                        )
                    }),
            )
            .child(paragraph(string(item, "body"), t.secondary))
    }))
}

fn computers(s: &State, t: Theme) -> El {
    let doc = s.doc("computers");
    let mut pane = col().w_full();
    if doc.is_null() {
        pane = pane.child(label("Loading computers…", BODY, t.secondary));
    }
    let machines = items(&doc["machines"]);
    if machines.is_empty() {
        return pane;
    }
    pane.child(group(
        machines.iter().map(|machine| {
            let connected = machine["connected"] == true;
            pair(
                string(machine, "name"),
                string(machine, "subtitle"),
                row()
                    .items_center()
                    .gap(7.0)
                    .child(dot(if connected { t.good } else { t.muted }, 6.0))
                    .child(label(
                        if connected { "Connected" } else { "Offline" },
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
    s.docs.insert(
        "settings",
        json!({
            "owner_name":"King","approval_mode":"auto","default_model":"gpt-6-luna",
            "appearance":{"theme":"stone","mode":"dark"}
        }),
    );
}
