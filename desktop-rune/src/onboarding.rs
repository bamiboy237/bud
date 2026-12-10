use reqwest::Method;
use rune::{El, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    state::{State, string},
    theme::{
        BODY, HERO, LABEL, META, Theme, button, content, hairline, input, label, paragraph, space,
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
        "Model access"
    };
    let mut pane = content(520.0).pt(62.0).gap(18.0).child(
        row()
            .items_center()
            .child(label(title, HERO, t.ink))
            .child(space())
            .child(if s.needs_onboarding {
                rune::el()
            } else {
                button("Done", t, false).on_press(|s: &mut State| s.onboarding_open = false)
            }),
    );
    if doc.is_null() {
        return crate::scroll(
            pane.key("loading")
                .child(label("Loading model access…", BODY, t.secondary))
                .child(button("Refresh", t, false).on_press(|s: &mut State| s.load("onboarding"))),
        );
    }
    if s.needs_onboarding {
        pane = pane.child(paragraph(
            "Sign in with ChatGPT or add a model provider API key.",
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
        "waiting" => "Finish signing in in your browser.",
        "connected" => "Connected",
        _ => "Use your ChatGPT account.",
    };
    let mut card = col()
        .w_full()
        .padding(15.0)
        .gap(10.0)
        .radius(10.0)
        .fill(t.card)
        .border(1.0, t.rule)
        .child(
            row()
                .items_center()
                .gap(10.0)
                .child(
                    col()
                        .gap(3.0)
                        .grow(1.0)
                        .child(label("ChatGPT", LABEL, t.ink))
                        .child(label(login_detail, META, t.secondary)),
                )
                .child(actions),
        );
    if let Some(error) = login["error"].as_str() {
        card = card.child(paragraph(error, t.error));
    }
    pane = pane
        .child(card)
        .child(label("API keys", LABEL, t.ink))
        .child(hairline(t));
    if let Some(keys) = doc["keys"].as_object() {
        pane = pane.children(
            keys.iter()
                .filter(|(_, spec)| spec["group"] == "model")
                .map(|(key, spec)| provider(s, t, key, spec)),
        );
    }
    crate::scroll(pane.key("model-access"))
}

fn login_action(s: &mut State, action: &'static str) {
    s.mutate(
        Method::POST,
        format!("onboarding/chatgpt/{action}"),
        None,
        Some("onboarding"),
        move |s, doc, tx| {
            if action == "start" {
                open_link(s, tx, string(&doc["chatgpt"], "url"));
            }
            s.load("models");
        },
    );
}

pub fn provider(s: &State, t: Theme, key: &str, spec: &Value) -> El {
    let key = key.to_owned();
    let configured = spec["configured"] == true;
    let hint = if configured { "Replace key" } else { "API key" };
    row()
        .key(format!("provider-{key}"))
        .w_full()
        .gap(9.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .gap(3.0)
                .child(label(string(spec, "label"), LABEL, t.ink))
                .child(label(
                    if configured {
                        "Configured"
                    } else {
                        string(spec, "description")
                    },
                    META,
                    t.secondary,
                )),
        )
        .child(
            input(s, key.clone(), hint, t)
                .w(178.0)
                .single_line()
                .secure()
                .max_len(1024),
        )
        .child(
            button("Save", t, false)
                .disabled(s.busy || s.field(&key).is_empty())
                .on_press(move |s: &mut State| {
                    let body = json!({"keys": {(&key): s.field(&key)}});
                    let saved = key.clone();
                    s.mutate(
                        Method::POST,
                        "onboarding/keys",
                        Some(body),
                        Some("onboarding"),
                        move |s, _, _| {
                            s.clear_fields(&[&saved]);
                            s.load("models");
                        },
                    );
                }),
        )
}
