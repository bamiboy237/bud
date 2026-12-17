use reqwest::Method;
use rune::{El, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    state::{State, string},
    theme::{
        HERO, LABEL, META, TITLE, Theme, button, card, content, hairline, input, label, paragraph,
        space,
    },
};

pub fn open_link(s: &mut State, tx: &mut Tx, url: &str) {
    if !url.starts_with("https://") || tx.open_url_redacted(url).is_err() {
        s.error = Some("Could not open the sign-in page.".into());
    }
}

pub fn view(s: &State, t: Theme) -> El {
    let doc = s.doc("onboarding");
    let login = &doc["chatgpt"];
    let status = string(login, "status");
    let title = if s.needs_onboarding {
        "Set up Bud"
    } else {
        "Accounts and API keys"
    };
    let mut pane = content(if s.needs_onboarding { 560.0 } else { 720.0 })
        .pt(44.0)
        .gap(16.0)
        .child(
            row()
                .w_full()
                .items_center()
                .child(label(
                    title,
                    if s.needs_onboarding { HERO } else { TITLE },
                    t.ink,
                ))
                .child(space())
                .child(if s.needs_onboarding {
                    rune::el()
                } else {
                    button("Done", t, false)
                        .key("account-access-done")
                        .on_press(|s: &mut State, tx: &mut Tx| {
                            s.onboarding_open = false;
                            tx.focus("manage-accounts", true);
                        })
                }),
        );
    if doc.is_null() {
        return crate::scroll(pane.key("loading").child(crate::settings::loading(
            s,
            "onboarding",
            t,
        )));
    }
    if s.needs_onboarding {
        pane = pane.child(paragraph(
            "Sign in with ChatGPT or add an API key.",
            t.secondary,
        ));
    }

    let actions = match status {
        "waiting" => {
            let url = string(login, "url").to_owned();
            row()
                .gap(8.0)
                .child(
                    button("Cancel", t, false)
                        .disabled(s.busy)
                        .on_press(|s: &mut State| login_action(s, "cancel")),
                )
                .child(
                    button("Open sign-in", t, true)
                        .disabled(url.is_empty())
                        .on_press(move |s: &mut State, tx: &mut Tx| open_link(s, tx, &url)),
                )
        }
        "connected" => row().child(
            button("Sign out", t, false)
                .disabled(s.busy)
                .on_press(|s: &mut State| login_action(s, "logout")),
        ),
        _ => row().child(
            button("Sign in", t, true)
                .disabled(s.busy)
                .on_press(|s: &mut State| login_action(s, "start")),
        ),
    };
    let login_detail = match status {
        "waiting" => "Finish sign-in in your browser.",
        "connected" => "Connected",
        _ => "",
    };
    let mut account = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(label("ChatGPT", LABEL, t.ink));
    if !login_detail.is_empty() {
        account = account.child(label(login_detail, META, t.secondary).w_full().wrap());
    }
    let mut login_card = card(t).padding(t.space.xl).gap(10.0).child(
        row()
            .w_full()
            .items_center()
            .gap(10.0)
            .child(account)
            .child(actions.shrink_by(0.0)),
    );
    if login["error"]
        .as_str()
        .is_some_and(|error| !error.is_empty())
    {
        login_card = login_card.child(paragraph("Sign-in didn’t finish. Try again.", t.error));
    }
    crate::scroll(
        pane.key("account-access")
            .child(login_card)
            .child(providers(s, t, "model")),
    )
}

fn login_action(s: &mut State, action: &'static str) {
    s.mutate(
        Method::POST,
        format!("onboarding/chatgpt/{action}"),
        None,
        Some("onboarding"),
        move |s, doc, tx| {
            if action == "start" && doc["chatgpt"]["status"] == "waiting" {
                open_link(s, tx, string(&doc["chatgpt"], "url"));
            }
        },
    );
}

pub fn providers(s: &State, t: Theme, group: &str) -> El {
    let doc = s.doc("onboarding");
    if doc.is_null() {
        return crate::settings::loading(s, "onboarding", t);
    }
    let mut rows = card(t).px(t.space.xl);
    let mut empty = true;
    if let Some(keys) = doc["keys"].as_object() {
        for (key, spec) in keys.iter().filter(|(_, spec)| spec["group"] == group) {
            if !empty {
                rows = rows.child(hairline(t));
            }
            rows = rows.child(provider(s, t, key, spec));
            empty = false;
        }
    }
    if empty {
        return rune::el();
    }
    col()
        .w_full()
        .gap(12.0)
        .pt(8.0)
        .child(label("API keys", LABEL, t.ink))
        .child(rows)
}

fn save_key(s: &mut State, key: &str) {
    if s.field(key).is_empty() {
        return;
    }
    let integration = s.doc("onboarding")["keys"][key]["group"] == "integration";
    let saved = key.to_owned();
    s.mutate(
        Method::POST,
        "onboarding/keys",
        Some(json!({"keys": {(key): s.field(key)}})),
        Some("onboarding"),
        move |s, _, _| {
            s.clear_fields(&[&saved]);
            if integration {
                s.load("connections");
            }
        },
    );
}

fn provider(s: &State, t: Theme, key: &str, spec: &Value) -> El {
    let name = string(spec, "label");
    let submit_key = key.to_owned();
    let save = key.to_owned();
    let configured = spec["configured"] == true;
    let hint = if configured { "Replace key" } else { "API key" };
    row()
        .key(format!("provider-{key}"))
        .w_full()
        .py(t.space.lg)
        .gap(9.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(label(name, LABEL, t.ink).w_full().wrap_anywhere())
                .child(
                    label(
                        if configured {
                            "Configured"
                        } else {
                            string(spec, "description")
                        },
                        META,
                        t.secondary,
                    )
                    .w_full()
                    .wrap_anywhere(),
                ),
        )
        .child(
            input(s, key, hint, t)
                .label(format!("{name} API key"))
                .w(178.0)
                .shrink_by(0.0)
                .disabled(s.busy)
                .single_line()
                .secure()
                .max_len(1024)
                .on_submit(move |s: &mut State, _| save_key(s, &submit_key)),
        )
        .child(
            button("Save", t, false)
                .key(format!("save-{key}"))
                .label(format!("Save {name} API key"))
                .disabled(s.busy || s.field(key).is_empty())
                .on_press(move |s: &mut State| save_key(s, &save)),
        )
}
