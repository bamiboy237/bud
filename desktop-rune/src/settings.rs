use reqwest::Method;
use rune::{Align, Color, El, ScrollSpec, Side, col, el, row, tok::motion};
use serde_json::{Value, json};

use crate::{
    state::{ModelMenu, Page, State, Tab, items, string},
    theme::{
        BODY, CHECK, CHEVRON, LABEL, META, ROW_TITLE, TITLE, Theme, action, button, card, content,
        dot, floating, hairline, icon, inline, input, label, paragraph, toggle,
    },
};

const TABS: [(Tab, &str); 5] = [
    (Tab::General, "General"),
    (Tab::Appearance, "Appearance"),
    (Tab::Integrations, "Integrations"),
    (Tab::Memory, "Memory"),
    (Tab::Computers, "Computers"),
];

pub fn view(s: &State, t: Theme) -> El {
    let tabs = row()
        .key("settings-tabs")
        .gap(6.0)
        .w_full()
        .children(TABS.map(|(tab, name)| {
            let active = tab == s.tab;
            col()
                .key(name)
                .role("tab")
                .label(name)
                .a11y_selected(active)
                .focusable(true)
                .focus_ring(1.0, 0.0, t.accent)
                .cursor(rune::Cursor::Pointer)
                .radius(4.0)
                .hover_fill(t.fill)
                .press_fill(t.hover)
                .motion(motion::SNAPPY)
                .on_press(move |s: &mut State| s.select_tab(tab))
                .child(
                    label(name, LABEL, if active { t.ink } else { t.secondary })
                        .px(9.0)
                        .py(7.0),
                )
                .child(if active {
                    el().key("indicator")
                        .matched("settings-indicator")
                        .matched_motion(motion::SNAPPY)
                        .w_full()
                        .h(1.0)
                        .fill(t.ink)
                } else {
                    el().h(1.0)
                })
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
            .pt(35.0)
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

pub fn patch(s: &mut State, patch: Value) {
    s.mutate(
        Method::PATCH,
        "settings",
        Some(patch),
        Some("settings"),
        |_, _, tx| tx.animated(),
    );
}

fn general(s: &State, t: Theme) -> El {
    let doc = s.doc("settings");
    let name = string(doc, "owner_name");
    let name_hint = if name.is_empty() { "Your name" } else { name };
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
            inline("Save", t)
                .disabled(s.busy || !s.fields.contains_key("owner-name"))
                .on_press(save_name),
        );
    let strict = doc["approval_mode"] == "strict";
    col()
        .w_full()
        .gap(14.0)
        .child(group([pair("Owner name", "", name_control, t)], t))
        .child(group(
            [
                pair(
                    "Default model",
                    "",
                    model_trigger(s, ModelMenu::Settings, t),
                    t,
                ),
                pair(
                    "Strict approvals",
                    "Ask before actions that would otherwise run automatically.",
                    toggle("Strict approvals", strict, t)
                        .disabled(s.busy)
                        .on_press(move |s: &mut State| {
                            patch(
                                s,
                                json!({"approval_mode": if strict {"auto"} else {"strict"}}),
                            )
                        }),
                    t,
                ),
                pair(
                    "Model access",
                    "",
                    inline("Manage", t).on_press(|s: &mut State| {
                        s.onboarding_open = true;
                        s.load("onboarding");
                    }),
                    t,
                ),
            ],
            t,
        ))
}

pub fn model_trigger(s: &State, menu: ModelMenu, t: Theme) -> El {
    inline(s.model(menu), t)
        .key(menu.key())
        .max_w(230.0)
        .label(format!("Model, {}", s.model(menu)))
        .a11y_selected(s.model_menu == Some(menu))
        .disabled(s.busy)
        .child(icon(CHEVRON, t.muted).size(12.0, 12.0))
        .on_press(move |s: &mut State| {
            s.model_menu = (s.model_menu != Some(menu)).then_some(menu);
            if s.model_menu.is_some() {
                s.load("models");
            }
        })
}

pub fn model_popover(s: &State, menu: ModelMenu, t: Theme) -> El {
    let option = |title: &str, id: &str, enabled: bool| {
        let id = id.to_owned();
        let active = title == s.model(menu);
        action(title, t)
            .h(30.0)
            .w_full()
            .px(9.0)
            .a11y_selected(active)
            .disabled(!enabled)
            .child(label(title, LABEL, t.row_ink).grow(1.0).truncate_fade())
            .child(if active { icon(CHECK, t.accent) } else { el() })
            .on_press(move |s: &mut State| s.select_model(menu, id.clone()))
    };
    let mut list = col().gap(2.0);
    if menu == ModelMenu::Settings {
        list = list.child(option("Auto", "", true));
    }
    let models = items(s.doc("models"));
    for model in models {
        let id = string(model, "id");
        list = list.child(option(id, id, model["configured"] == true));
    }
    if models.is_empty() {
        list = list.child(
            label(
                if s.doc("models").is_null() {
                    "Loading models…"
                } else {
                    "No models available"
                },
                META,
                t.secondary,
            )
            .px(9.0)
            .py(7.0),
        );
    }
    let (side, align) = match menu {
        ModelMenu::Settings => (Side::Bottom, Align::End),
        ModelMenu::Composer => (Side::Top, Align::Start),
    };
    floating(t)
        .key("model-popover")
        .w(224.0)
        .padding(5.0)
        .anchored(menu.key(), side, align, 6.0)
        .role("dialog")
        .modal(true, |s: &mut State| s.model_menu = None)
        .focus_return(menu.key())
        .child(col().max_h(254.0).scroll(ScrollSpec::default()).child(list))
}

fn appearance(s: &State, t: Theme) -> El {
    let current = &s.doc("settings")["appearance"];
    let theme = current["theme"].as_str().unwrap_or("studio");
    let mode = current["mode"].as_str().unwrap_or("light");
    let system_dark = t.canvas.luminance() < 0.5;
    let preview = |name: &str, key: &str, value: &'static str, swatch: El, active| {
        let key = key.to_owned();
        action(name, t)
            .a11y_selected(active)
            .disabled(s.busy)
            .radius(8.0)
            .fill(t.canvas)
            .border(
                1.0,
                if active {
                    t.secondary.alpha(0.65)
                } else {
                    t.rule
                },
            )
            .press_scale(0.98)
            .child(
                col()
                    .w(102.0)
                    .padding(7.0)
                    .gap(5.0)
                    .items_center()
                    .child(swatch)
                    .child(label(name, META, if active { t.ink } else { t.secondary })),
            )
            .child(if active {
                el().size(15.0, 15.0)
                    .absolute(92.0, -4.0)
                    .radius(8.0)
                    .fill(t.accent)
                    .center()
                    .child(icon(CHECK, Color::WHITE).size(11.0, 11.0))
            } else {
                el().absolute(0.0, 0.0)
            })
            .on_press(move |s: &mut State| patch(s, json!({"appearance": {(&key): value}})))
    };
    let sample = |theme, mode| {
        miniature(Theme::new(
            &json!({"theme": theme, "mode": mode}),
            system_dark,
        ))
    };
    let themes = row().gap(9.0).children(
        [("Studio", "studio"), ("Stone", "stone"), ("Paper", "paper")].map(|(name, preset)| {
            preview(name, "theme", preset, sample(preset, mode), theme == preset)
        }),
    );
    let modes = row().gap(9.0).children(
        [("System", "system"), ("Light", "light"), ("Dark", "dark")].map(|(name, value)| {
            let window = if value == "system" {
                row()
                    .size(88.0, 43.0)
                    .clip_rounded(4.0)
                    .child(
                        el().size(44.0, 43.0)
                            .clip_rounded(0.0)
                            .child(sample(theme, "light").absolute(0.0, 0.0)),
                    )
                    .child(
                        el().size(44.0, 43.0)
                            .clip_rounded(0.0)
                            .child(sample(theme, "dark").absolute(-44.0, 0.0)),
                    )
            } else {
                sample(theme, value)
            };
            preview(name, "mode", value, window, mode == value)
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

fn miniature(t: Theme) -> El {
    row()
        .size(88.0, 43.0)
        .shrink_by(0.0)
        .clip_rounded(4.0)
        .fill(t.rail)
        .border(1.0, t.card_border)
        .child(
            col()
                .w(13.0)
                .h_full()
                .gap(4.0)
                .pt(6.0)
                .items_center()
                .children(
                    [t.accent.alpha(0.82), t.rail_icon, t.rail_icon].map(|color| dot(color, 3.0)),
                ),
        )
        .child(
            col()
                .my(2.0)
                .mr(2.0)
                .grow(1.0)
                .px(7.0)
                .py(5.0)
                .fill(t.canvas)
                .radius(3.0)
                .gap(3.0)
                .child(
                    el().size(24.0, 2.0)
                        .radius(1.0)
                        .fill(t.secondary.alpha(0.5)),
                )
                .child(
                    el().w_full()
                        .h(9.0)
                        .radius(2.0)
                        .border(1.0, t.card_border)
                        .fill(t.card),
                )
                .child(
                    el().w_full()
                        .h(5.0)
                        .radius(2.0)
                        .fill(t.composer)
                        .border(1.0, t.composer_border),
                ),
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
            "owner_name":"King","approval_mode":"strict","default_model":"gpt-6-luna",
            "appearance":{"theme":"stone","mode":"dark"}
        }),
    );
}

pub fn preview_appearance(s: &mut State) {
    preview(s);
    s.tab = Tab::Appearance;
    s.docs.get_mut("settings").expect("sample settings")["appearance"]["mode"] = json!("system");
}
