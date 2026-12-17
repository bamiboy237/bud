use reqwest::Method;
use rune::{Anim, El, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    review_motion::reveal_without_exit,
    state::{Page, State, string},
    theme::{
        HERO, ICON_BACK, ICON_CLOSE, ICON_FORWARD, ICON_LOCK, LABEL, META, TITLE, Theme, action,
        button, content, ghost_icon, hairline, icon, input, label, paragraph, space,
    },
};

#[derive(Default)]
pub enum SetupStep {
    #[default]
    Welcome,
    Provider,
    Key(String),
}

pub fn open_link(s: &mut State, tx: &mut Tx, url: &str) {
    if !url.starts_with("https://") || tx.open_url_redacted(url).is_err() {
        s.error = Some("Couldn’t open the sign-in page.".into());
    }
}

pub fn view(s: &State, t: Theme) -> El {
    let doc = s.doc("onboarding");
    if doc.is_null() {
        return crate::scroll(content(448.0).pt(32.0).child(crate::settings::loading(
            s,
            "onboarding",
            t,
        )));
    }
    let login = &doc["chatgpt"];
    if !s.needs_onboarding {
        return crate::scroll(
            content(580.0)
                .pt(28.0)
                .gap(16.0)
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(8.0)
                        .child(label("Accounts and API keys", TITLE, t.ink).wrap_anywhere())
                        .child(space())
                        .child(
                            ghost_icon(
                                "account-access-done",
                                "Close accounts and API keys",
                                ICON_CLOSE,
                                t,
                            )
                            .press_on_return()
                            .disabled(s.busy)
                            .on_press(|s: &mut State, tx: &mut Tx| {
                                reset_step(s);
                                s.onboarding_open = false;
                                tx.focus("manage-accounts", true);
                            }),
                        ),
                )
                .child(account_row(s, t, login))
                .child(providers(s, t, "model")),
        )
        .transition_motion(Anim::INSTANT, Anim::INSTANT);
    }
    let mut pane = content(356.0).pt(48.0).pb(24.0).gap(14.0);
    let status = string(login, "status");
    if matches!(status, "waiting" | "connecting")
        || status == "error" && matches!(&s.setup_step, SetupStep::Welcome)
    {
        let (title, detail) = match status {
            "waiting" => (
                "Finish in your browser",
                "Bud will pick up where you left off when you return.",
            ),
            "connecting" => (
                "Connecting your models",
                "Getting your models ready. This can take a moment.",
            ),
            _ => ("Couldn’t finish setup", string(login, "error")),
        };
        let stage = match status {
            "waiting" => "setup-browser",
            "connecting" => "setup-models",
            _ => "setup-error",
        };
        pane = pane.child(reveal_without_exit(
            col()
                .key(stage)
                .w_full()
                .gap(14.0)
                .child(heading(title, detail, t))
                .child(login_actions(s, t, login, true)),
            t,
        ));
        if status == "error" {
            pane = pane.child(
                button("Use an API key", t, false)
                    .transition_motion(Anim::INSTANT, Anim::INSTANT)
                    .on_press(choose_provider),
            );
        }
    } else {
        pane = match &s.setup_step {
            SetupStep::Welcome => pane.child(
                col()
                    .key("setup-welcome")
                    .transition_motion(Anim::INSTANT, Anim::INSTANT)
                    .w_full()
                    .gap(14.0)
                    .child(heading(
                        "Start with Bud",
                        "Connect a model to get started.",
                        t,
                    ))
                    .child(
                        col()
                            .w_full()
                            .gap(8.0)
                            .child(
                                button(
                                    if s.busy {
                                        "Opening sign-in…"
                                    } else {
                                        "Continue with ChatGPT"
                                    },
                                    t,
                                    true,
                                )
                                .w_full()
                                .disabled(s.busy)
                                .on_press(|s: &mut State| login_action(s, "start")),
                            )
                            .child(
                                button("Use an API key", t, false)
                                    .w_full()
                                    .disabled(s.busy)
                                    .on_press(choose_provider),
                            ),
                    ),
            ),
            SetupStep::Provider => pane.child(reveal_without_exit(
                col()
                    .key("setup-provider")
                    .w_full()
                    .gap(14.0)
                    .child(back(t, s.busy, "Back to sign-in").on_press(
                        |s: &mut State, tx: &mut Tx| {
                            reset_step(s);
                            tx.focus("Use an API key", true);
                        },
                    ))
                    .child(heading(
                        "Choose a provider",
                        "Use a key from an account you already have.",
                        t,
                    ))
                    .child(provider_choices(s, t)),
                t,
            )),
            SetupStep::Key(key) => pane
                .child({
                    let focus = format!("choose-{key}");
                    back(t, s.busy, "Back to providers").on_press(
                        move |s: &mut State, tx: &mut Tx| {
                            choose_provider(s);
                            tx.focus(&focus, true);
                        },
                    )
                })
                .child(reveal_without_exit(
                    heading(string(&doc["keys"][key], "label"), "Enter your API key.", t)
                        .key(format!("setup-provider-heading-{key}")),
                    t,
                ))
                // Secure input and its focus never become departing motion content.
                .child(key_input(s, t, key, &doc["keys"][key], None)),
        };
    }
    crate::scroll(pane.key("bud-setup")).transition_motion(Anim::INSTANT, Anim::INSTANT)
}

fn back(t: Theme, busy: bool, destination: &str) -> El {
    action("Back", t)
        .label(destination)
        .help(destination)
        .press_on_return()
        .w(70.0)
        .h(29.0)
        .px(5.0)
        .gap(2.0)
        .disabled(busy)
        .child(icon(ICON_BACK, t.secondary))
        .child(label("Back", LABEL, t.secondary))
}

fn heading(title: &str, detail: &str, t: Theme) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(label(title, HERO, t.ink).w_full().wrap())
        .child(paragraph(detail, t.secondary).wrap_anywhere())
}

pub fn reset_step(s: &mut State) {
    if let SetupStep::Key(key) = std::mem::take(&mut s.setup_step) {
        s.clear_fields(&[&key]);
    }
    s.error = None;
}

fn choose_provider(s: &mut State) {
    reset_step(s);
    s.setup_step = SetupStep::Provider;
}

fn login_actions(s: &State, t: Theme, login: &Value, setup: bool) -> El {
    match string(login, "status") {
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
                    button("Reopen sign-in", t, true)
                        .disabled(url.is_empty() || s.busy)
                        .on_press(move |s: &mut State, tx: &mut Tx| open_link(s, tx, &url)),
                )
        }
        "connecting" => row().child(
            button("Cancel", t, false)
                .disabled(s.busy)
                .on_press(|s: &mut State| login_action(s, "cancel")),
        ),
        "connected" => row()
            .gap(6.0)
            .child(
                button("Reconnect", t, false)
                    .disabled(s.busy)
                    .on_press(|s: &mut State| login_action(s, "start")),
            )
            .child(
                button("Sign out", t, false)
                    .disabled(s.busy)
                    .on_press(|s: &mut State| login_action(s, "logout")),
            ),
        _ if login["retry_available"] == true => row()
            .gap(8.0)
            .child(
                button("Cancel", t, false)
                    .disabled(s.busy)
                    .on_press(|s: &mut State| login_action(s, "cancel")),
            )
            .child(
                button("Retry connection", t, true)
                    .disabled(s.busy)
                    .on_press(|s: &mut State| login_action(s, "retry")),
            ),
        _ => row().child(
            button(
                if setup {
                    "Try sign-in again"
                } else {
                    "Sign in"
                },
                t,
                true,
            )
            .disabled(s.busy)
            .on_press(|s: &mut State| login_action(s, "start")),
        ),
    }
}

fn account_row(s: &State, t: Theme, login: &Value) -> El {
    let status = string(login, "status");
    let detail = match status {
        "waiting" => "Finish sign-in in your browser.",
        "connecting" => "Connecting your models…",
        "connected" => "Connected",
        "error" => string(login, "error"),
        _ => "Not connected",
    };
    row()
        .w_full()
        .py(8.0)
        .gap(8.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(label("ChatGPT", LABEL, t.ink))
                .child(reveal_without_exit(
                    label(detail, META, t.secondary)
                        .key(format!("account-status-{status}"))
                        .w_full()
                        .wrap(),
                    t,
                )),
        )
        .child(login_actions(s, t, login, false).shrink_by(0.0))
}

fn login_action(s: &mut State, action: &'static str) {
    let prior = string(&s.doc("onboarding")["chatgpt"], "status").to_owned();
    s.mutate(
        Method::POST,
        format!("onboarding/chatgpt/{action}"),
        None,
        Some("onboarding"),
        move |s, doc, tx| {
            let status = string(&doc["chatgpt"], "status");
            if status != prior && matches!(status, "waiting" | "connecting" | "connected" | "error")
            {
                tx.animated();
            }
            if action == "start" && status == "waiting" {
                open_link(s, tx, string(&doc["chatgpt"], "url"));
            }
        },
    );
}

fn provider_choices(s: &State, t: Theme) -> El {
    let mut rows = col().w_full().gap(2.0);
    if let Some(keys) = s.doc("onboarding")["keys"].as_object() {
        let mut models: Vec<_> = keys
            .iter()
            .filter(|(_, spec)| spec["group"] == "model")
            .collect();
        models.sort_by_key(|(key, _)| (*key != "OPENAI_API_KEY", *key));
        for (index, (key, spec)) in models.into_iter().enumerate() {
            if index > 0 {
                rows = rows.child(hairline(t));
            }
            let name = string(spec, "label");
            let key = key.to_owned();
            let focus = key.clone();
            rows = rows.child(
                action(name, t)
                    .w_full()
                    .h(34.0)
                    .px(8.0)
                    .key(format!("choose-{key}"))
                    .child(label(name, LABEL, t.ink))
                    .child(space())
                    .child(icon(ICON_FORWARD, t.secondary))
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        reset_step(s);
                        s.setup_step = SetupStep::Key(key.clone());
                        tx.focus(&focus, true);
                    }),
            );
        }
    }
    rows
}

pub fn providers(s: &State, t: Theme, group: &str) -> El {
    let doc = s.doc("onboarding");
    if doc.is_null() {
        return crate::settings::loading(s, "onboarding", t);
    }
    if group == "integration"
        && !doc["keys"]
            .as_object()
            .is_some_and(|keys| keys.values().any(|spec| spec["group"] == group))
    {
        return rune::el();
    }
    let mut rows = col().key(format!("{group}-key-list")).w_full().child(
        label(
            if group == "model" {
                "API keys"
            } else {
                "Integration keys"
            },
            LABEL,
            t.ink,
        )
        .key(format!("{group}-key-title")),
    );
    if let Some(keys) = doc["keys"].as_object() {
        for (key, spec) in keys.iter().filter(|(_, spec)| spec["group"] == group) {
            let name = string(spec, "label");
            let configured = spec["configured"] == true;
            let select = key.to_owned();
            let edit = matches!(&s.setup_step, SetupStep::Key(selected) if selected == key);
            let mut provider = col()
                .key(format!("provider-{key}"))
                .w_full()
                .child(hairline(t).key("provider-separator"))
                .child(
                    row()
                        .key("provider-label-and-action")
                        .w_full()
                        .py(7.0)
                        .gap(8.0)
                        .items_center()
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(label(name, LABEL, t.ink).w_full().wrap())
                                .child(
                                    label(
                                        if configured {
                                            "Key saved"
                                        } else {
                                            string(spec, "description")
                                        },
                                        META,
                                        t.secondary,
                                    )
                                    .w_full()
                                    .wrap(),
                                ),
                        )
                        .child(if edit {
                            rune::el().key("provider-editing")
                        } else {
                            button(if configured { "Replace" } else { "Add key" }, t, false)
                                .key(format!("select-{key}"))
                                .label(if configured {
                                    format!("Replace {name} key")
                                } else {
                                    format!("Add {name} key")
                                })
                                .disabled(s.busy)
                                .on_press(move |s: &mut State, tx: &mut Tx| {
                                    reset_step(s);
                                    s.setup_step = SetupStep::Key(select.clone());
                                    tx.focus(&select, true);
                                })
                        }),
                );
            if edit {
                provider = provider.child(key_input(s, t, key, spec, Some(configured)).pb(9.0));
            }
            rows = rows.child(provider);
        }
    }
    rows
}

fn save_key(s: &mut State, key: &str, remove: bool) {
    if !remove && s.field(key).trim().is_empty() {
        return;
    }
    let integration = s.doc("onboarding")["keys"][key]["group"] == "integration";
    let focus = format!("select-{key}");
    let value = if remove {
        Value::Null
    } else {
        json!(s.field(key))
    };
    s.mutate(
        Method::POST,
        "onboarding/keys",
        Some(json!({"keys": {(key): value}})),
        Some("onboarding"),
        move |s, _, tx| {
            reset_step(s);
            tx.focus(&focus, true);
            if integration {
                s.load("connections");
            }
        },
    );
}

fn key_input(s: &State, t: Theme, key: &str, spec: &Value, settings: Option<bool>) -> El {
    let name = string(spec, "label");
    let submit = key.to_owned();
    let save = key.to_owned();
    let remove = key.to_owned();
    let cancel_focus = format!("select-{key}");
    col()
        .key(format!("key-form-{key}"))
        .instant_changes()
        .transition_motion(Anim::INSTANT, Anim::INSTANT)
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(
            input(s, key, "API key", t)
                .label(format!("{name} API key"))
                .w_full()
                .single_line()
                .secure()
                .max_len(1024)
                .disabled(s.busy)
                .on_submit(move |s: &mut State, _| save_key(s, &submit, false)),
        )
        .child(if key == "COMPOSIO_API_KEY" {
            paragraph(
                "Copy a project API key from Composio’s Project Settings.",
                t.secondary,
            )
            .key("key-type-help")
        } else {
            rune::el().key("key-type-help")
        })
        .child(if let Some(error) = &s.error {
            paragraph(error, t.error)
                .key("api-key-error")
                .wrap_anywhere()
        } else {
            row()
                .key("api-key-storage")
                .gap(5.0)
                .items_center()
                .child(icon(ICON_LOCK, t.muted))
                .child(label("Stored on this Bud server.", META, t.secondary))
        })
        .child(
            row()
                .key("api-key-actions")
                .w_full()
                .gap(6.0)
                .items_center()
                .child(if settings.is_some() {
                    button("Cancel", t, false).disabled(s.busy).on_press(
                        move |s: &mut State, tx: &mut Tx| {
                            reset_step(s);
                            tx.focus(&cancel_focus, true);
                        },
                    )
                } else {
                    rune::el()
                })
                .child(if settings == Some(true) {
                    button("Remove", t, false)
                        .disabled(s.busy)
                        .label(format!("Remove {name} key"))
                        .on_press(move |s: &mut State| save_key(s, &remove, true))
                } else {
                    rune::el()
                })
                .child(space())
                .child(
                    button(if s.busy { "Saving…" } else { "Save key" }, t, true)
                        .key(format!("save-{key}"))
                        .label(format!("Save {name} key"))
                        .disabled(s.busy || s.field(key).trim().is_empty())
                        .on_press(move |s: &mut State| save_key(s, &save, false)),
                ),
        )
}

pub fn preview(s: &mut State, scene: &str) {
    crate::home::preview(s);
    s.needs_onboarding = scene != "accounts";
    s.onboarding_open = !s.needs_onboarding;
    if s.onboarding_open {
        s.page = Page::Settings;
    }
    let login = match scene {
        "waiting" => json!({"status":"waiting","url":"https://example.invalid/sign-in"}),
        "connecting" => json!({"status":"connecting"}),
        "retry" => {
            json!({"status":"error","retry_available":true,"error":"Couldn’t load your models. Try connecting again."})
        }
        "accounts" => json!({"status":"connected"}),
        _ => json!({"status":"idle"}),
    };
    s.docs.insert("onboarding", json!({"chatgpt":login,"keys":{
        "OPENAI_API_KEY":{"label":"OpenAI","group":"model","description":"GPT models","configured":scene=="accounts"},
        "DEEPSEEK_API_KEY":{"label":"DeepSeek","group":"model","description":"Chat and reasoning models"},
        "MISTRAL_API_KEY":{"label":"Mistral","group":"model","description":"Mistral models"},
        "MUSE_API_KEY":{"label":"Meta (Muse)","group":"model","description":"Llama models via Muse"},
    }}));
    if scene == "providers" {
        s.setup_step = SetupStep::Provider;
    } else if scene == "key" {
        s.setup_step = SetupStep::Key("OPENAI_API_KEY".into());
        s.fields.insert(
            "OPENAI_API_KEY".into(),
            rune::TextEdit::new("offline-demo-key").secure(),
        );
        s.error = Some("Bud couldn’t verify this key. Check it and try again.".into());
    }
}

#[cfg(test)]
mod motion_tests {
    use super::*;

    #[test]
    fn oauth_stages_enter_without_leaving_the_previous_status_behind() {
        for reduce in [false, true] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview(&mut s, "welcome");
                    s
                })
                .headless_runtime((720.0, 510.0), rune::Env::default());
            rt.set_system_reduced_motion(reduce);
            rt.frame(0.0);
            let (_, opacity) = rt.presented("setup-welcome").unwrap();
            assert_eq!(opacity, 1.0, "the first setup screen must be static");
            rt.update(|s, tx| {
                s.docs.get_mut("onboarding").unwrap()["chatgpt"] = json!({
                    "status": "waiting", "url": "https://example.invalid/sign-in"
                });
                tx.animated();
            });
            rt.frame(0.016);
            let (_, opacity) = rt.presented("setup-browser").unwrap();
            if reduce {
                assert_eq!(opacity, 1.0);
            } else {
                assert!(opacity < 1.0, "browser stage should enter, not snap");
            }
            rt.settle_all();
            rt.frame(0.192);
            rt.update(|s, tx| {
                s.docs.get_mut("onboarding").unwrap()["chatgpt"] = json!({"status": "connecting"});
                tx.animated();
            });
            rt.frame(0.208);
            assert!(rt.presented("setup-browser").is_none());
            assert!(rt.presented("setup-models").is_some());
            assert!(rt.find("Reopen sign-in").is_none());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composio_keeps_secure_draft_and_focus_during_refresh_or_rejection() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s, "accounts");
                s.onboarding_open = false;
                s.tab = crate::state::Tab::Integrations;
                s.docs.get_mut("onboarding").unwrap()["keys"]["COMPOSIO_API_KEY"] = json!({
                    "label":"Composio","group":"integration","description":"Connect apps",
                });
                s.docs.get_mut("onboarding").unwrap()["keys"]["EXA_API_KEY"] = json!({
                    "label":"Exa","group":"integration","description":"Web search",
                });
                s.docs.insert(
                    "connections",
                    json!({"statuses":{"gmail":"NOT_CONNECTED","calendar":"NOT_CONNECTED"}}),
                );
                s
            })
            .headless_runtime((720.0, 700.0), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.click("select-COMPOSIO_API_KEY");
        rt.paste("synthetic-credential-demo");
        rt.frame(0.016);
        assert_eq!(rt.presented_focus_key(), Some("COMPOSIO_API_KEY"));
        rt.update(|s, _| {
            let doc = s.doc("onboarding").clone();
            s.docs.insert("onboarding", doc);
            s.error = Some("Use a Composio project API key.".into());
        });
        rt.frame(0.016);
        assert_eq!(
            rt.state.field("COMPOSIO_API_KEY"),
            "synthetic-credential-demo"
        );
        assert_eq!(rt.presented_focus_key(), Some("COMPOSIO_API_KEY"));
        assert!(rt.find("api-key-error").is_some());
        assert!(rt.elements().iter().all(|el| {
            !el.text
                .as_deref()
                .is_some_and(|text| text.contains("synthetic-credential-demo"))
        }));
        assert!(rt.duplicate_keys().is_empty());
        rt.click("key-form-COMPOSIO_API_KEY/api-key-actions/Cancel");
        assert!(rt.state.field("COMPOSIO_API_KEY").is_empty());
        assert!(rt.find("select-EXA_API_KEY").is_some());
    }

    #[test]
    fn cancel_key_edit_restores_provider_focus_and_clears_the_draft() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s, "accounts");
                s
            })
            .headless_runtime((720.0, 510.0), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.click("select-OPENAI_API_KEY");
        rt.paste("test-key-only");
        rt.frame(0.016);
        assert_eq!(rt.state.field("OPENAI_API_KEY"), "test-key-only");
        rt.click("Cancel");
        assert!(rt.state.field("OPENAI_API_KEY").is_empty());
        assert!(
            rt.elements().iter().any(|part| {
                part.key.as_deref() == Some("select-OPENAI_API_KEY") && part.focused
            })
        );
        assert!(
            rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| { node.label() == Some("Replace OpenAI key") })
        );
    }
}
