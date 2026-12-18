use reqwest::Method;
use rune::{Anim, El, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    review_motion::reveal_without_exit,
    state::{Page, State, string},
    theme::{
        CHECK, HERO, ICON_BACK, ICON_CLOSE, ICON_EDIT, ICON_FORWARD, ICON_LOCK, ICON_OPEN,
        ICON_PLUS, ICON_REFRESH, LABEL, META, ROW_TITLE, Theme, WORKSPACE_TOP, action, button,
        content, ghost_icon, icon, input, label, paragraph, space,
    },
};

const CONFIRM_SIGN_OUT: &str = "account-sign-out-confirming";
const ICON_SIGN_IN: &str = "M11 4h5v12h-5 M3 10h9 M9 7l3 3-3 3";
const ICON_SIGN_OUT: &str = "M9 4H4v12h5 M7 10h10 M14 7l3 3-3 3";
const ICON_REMOVE: &str = "M4 6h12 M8 6V4h4v2 M6 6l1 10h6l1-10 M9 9v4 M11 9v4";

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
    if !s.needs_onboarding {
        return accounts(s, t, doc);
    }
    if doc.is_null() {
        return crate::scroll(content(448.0).pt(32.0).child(crate::settings::loading(
            s,
            "onboarding",
            t,
        )));
    }
    let login = &doc["chatgpt"];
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
                .child(setup_login_actions(s, t, login)),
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
    ghost_icon("Back", destination, ICON_BACK, t)
        .press_on_return()
        .disabled(busy)
}

fn accounts(s: &State, t: Theme, doc: &Value) -> El {
    let close = |s: &mut State, tx: &mut Tx| {
        reset_step(s);
        s.onboarding_open = false;
        tx.focus("manage-accounts", true);
    };
    let mut body = col()
        .key("accounts-grid")
        .w_full()
        .max_w(592.0)
        .pt(WORKSPACE_TOP)
        .gap(16.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(4.0)
                .child(
                    ghost_icon("account-access-done", "Back to settings", ICON_BACK, t)
                        .press_on_return()
                        .disabled(s.busy)
                        .on_press(close),
                )
                .child(label("Accounts and API keys", ROW_TITLE, t.ink).wrap_anywhere()),
        );
    if doc.is_null() {
        body = body.child(crate::settings::loading(s, "onboarding", t));
    } else {
        body = body
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(label("Account", META, t.secondary))
                    .child(account_row(s, t, &doc["chatgpt"])),
            )
            .child(providers(s, t, "model"));
    }
    crate::scroll_workspace(body.on_key_preview(move |s: &mut State, event, tx| {
        if event.key != rune::Key::Escape || s.busy {
            return false;
        }
        if s.flags.remove(CONFIRM_SIGN_OUT) {
            tx.focus("account-sign-out", true);
        } else if let SetupStep::Key(key) = &s.setup_step {
            let focus = format!("select-{key}");
            reset_step(s);
            tx.focus(&focus, true);
        } else {
            close(s, tx);
        }
        true
    }))
    .transition_motion(Anim::INSTANT, Anim::INSTANT)
}

fn heading(title: &str, detail: &str, t: Theme) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(label(title, HERO, t.ink).w_full().wrap())
        .child(paragraph(detail, t.secondary).wrap_anywhere())
}

pub fn reset_step(s: &mut State) {
    s.flags.remove(CONFIRM_SIGN_OUT);
    if let SetupStep::Key(key) = std::mem::take(&mut s.setup_step) {
        s.clear_fields(&[&key]);
    }
    s.error = None;
}

fn choose_provider(s: &mut State) {
    reset_step(s);
    s.setup_step = SetupStep::Provider;
}

fn setup_login_actions(s: &State, t: Theme, login: &Value) -> El {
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
            button("Try sign-in again", t, true)
                .disabled(s.busy)
                .on_press(|s: &mut State| login_action(s, "start")),
        ),
    }
}

fn account_row(s: &State, t: Theme, login: &Value) -> El {
    let status = string(login, "status");
    let connected = status == "connected" || login["connected"] == true;
    let detail = match status {
        "waiting" => "Finish sign-in in your browser.",
        "connecting" => "Connecting your models…",
        "connected" => "Connected",
        "error" => string(login, "error"),
        _ => "Not connected",
    };
    let mut actions = row().key("account-actions").gap(4.0).shrink_by(0.0);
    let action_icon = |key, title, glyph, operation| {
        ghost_icon(key, title, glyph, t)
            .press_on_return()
            .disabled(s.busy)
            .on_press(move |s: &mut State| login_action(s, operation))
    };
    match status {
        "waiting" => {
            let url = string(login, "url").to_owned();
            actions = actions
                .child(action_icon(
                    "account-cancel",
                    "Cancel ChatGPT sign-in",
                    ICON_CLOSE,
                    "cancel",
                ))
                .child(
                    ghost_icon("account-reopen", "Reopen ChatGPT sign-in", ICON_OPEN, t)
                        .press_on_return()
                        .disabled(url.is_empty() || s.busy)
                        .on_press(move |s: &mut State, tx: &mut Tx| open_link(s, tx, &url)),
                );
        }
        "connecting" => {
            actions = actions.child(action_icon(
                "account-cancel",
                "Cancel ChatGPT sign-in",
                ICON_CLOSE,
                "cancel",
            ));
        }
        _ => {
            if login["retry_available"] == true {
                actions = actions.child(action_icon(
                    "account-cancel",
                    "Cancel ChatGPT sign-in",
                    ICON_CLOSE,
                    "cancel",
                ));
            }
            let (title, glyph, operation) = if login["retry_available"] == true {
                ("Retry ChatGPT connection", ICON_REFRESH, "retry")
            } else if connected || status == "error" {
                ("Reconnect ChatGPT", ICON_REFRESH, "start")
            } else {
                ("Sign in to ChatGPT", ICON_SIGN_IN, "start")
            };
            actions = actions.child(action_icon("account-connect", title, glyph, operation));
            if connected {
                actions = actions.child(
                    ghost_icon("account-sign-out", "Sign out of ChatGPT", ICON_SIGN_OUT, t)
                        .press_on_return()
                        .disabled(s.busy || s.flags.contains(CONFIRM_SIGN_OUT))
                        .on_press(|s: &mut State, tx: &mut Tx| {
                            s.flags.insert(CONFIRM_SIGN_OUT.into());
                            tx.focus("account-sign-out-cancel", true);
                        }),
                );
            }
        }
    }
    let mut account = col().w_full().gap(4.0).child(
        row()
            .key("chatgpt-account-row")
            .w_full()
            .min_h(32.0)
            .gap(8.0)
            .items_center()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(label("ChatGPT", LABEL, t.row_ink))
                    .child(reveal_without_exit(
                        label(detail, META, t.secondary)
                            .key(format!("account-status-{status}"))
                            .w_full()
                            .wrap(),
                        t,
                    )),
            )
            .child(actions),
    );
    if connected && s.flags.contains(CONFIRM_SIGN_OUT) {
        account = account.child(
            col()
                .key("account-confirm-sign-out")
                .w_full()
                .gap(4.0)
                .child(label("Sign out of ChatGPT on this Bud server?", META, t.secondary).wrap())
                .child(
                    row()
                        .gap(4.0)
                        .child(
                            crate::theme::inline("Cancel", t)
                                .key("account-sign-out-cancel")
                                .press_on_return()
                                .on_press(|s: &mut State, tx: &mut Tx| {
                                    s.flags.remove(CONFIRM_SIGN_OUT);
                                    tx.focus("account-sign-out", true);
                                }),
                        )
                        .child(
                            crate::theme::inline("Sign out", t)
                                .key("account-sign-out-confirm")
                                .press_on_return()
                                .disabled(s.busy)
                                .on_press(|s: &mut State| {
                                    s.flags.remove(CONFIRM_SIGN_OUT);
                                    login_action(s, "logout");
                                }),
                        ),
                ),
        );
    }
    account
}

fn login_action(s: &mut State, action: &'static str) {
    s.flags.remove(CONFIRM_SIGN_OUT);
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
            } else if action == "logout" && s.onboarding_open {
                tx.focus("account-connect", true);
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
        for (key, spec) in models {
            let name = string(spec, "label");
            let key = key.to_owned();
            let focus = key.clone();
            rows = rows.child(
                action(name, t)
                    .w_full()
                    .h(32.0)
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
    let mut rows = col()
        .key(format!("{group}-key-list"))
        .w_full()
        .gap(4.0)
        .child(
            label(
                if group == "model" {
                    "API keys"
                } else {
                    "Integration keys"
                },
                META,
                t.secondary,
            )
            .key(format!("{group}-key-title")),
        );
    if let Some(keys) = doc["keys"].as_object() {
        for (key, spec) in keys.iter().filter(|(_, spec)| spec["group"] == group) {
            let name = string(spec, "label");
            let configured = spec["configured"] == true;
            let select = key.to_owned();
            let edit = matches!(&s.setup_step, SetupStep::Key(selected) if selected == key);
            let mut provider = col().key(format!("provider-{key}")).w_full().child(
                row()
                    .key("provider-label-and-action")
                    .w_full()
                    .min_h(32.0)
                    .gap(8.0)
                    .items_center()
                    .child(label(name, LABEL, t.row_ink).grow(1.0).min_w(0.0).wrap())
                    .child(if configured {
                        label("Saved", META, t.secondary).key("provider-key-status")
                    } else if group == "integration" {
                        label(string(spec, "description"), META, t.secondary)
                            .key("provider-key-status")
                            .min_w(0.0)
                            .wrap()
                    } else {
                        rune::el().key("provider-key-status")
                    })
                    .child(if edit {
                        rune::el().key("provider-editing").w(32.0)
                    } else {
                        ghost_icon(
                            format!("select-{key}"),
                            if configured {
                                format!("Replace {name} key")
                            } else {
                                format!("Add {name} key")
                            },
                            if configured { ICON_EDIT } else { ICON_PLUS },
                            t,
                        )
                        .press_on_return()
                        .disabled(s.busy)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            reset_step(s);
                            s.setup_step = SetupStep::Key(select.clone());
                            tx.focus(&select, true);
                        })
                    }),
            );
            if edit {
                provider = provider.child(key_input(s, t, key, spec, Some(configured)).pb(4.0));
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
        .child(if let Some(configured) = settings {
            row()
                .key("api-key-actions")
                .w_full()
                .gap(4.0)
                .items_center()
                .child(if configured {
                    ghost_icon(
                        format!("remove-{key}"),
                        format!("Remove {name} key"),
                        ICON_REMOVE,
                        t,
                    )
                    .press_on_return()
                    .disabled(s.busy)
                    .on_press(move |s: &mut State| save_key(s, &remove, true))
                } else {
                    rune::el()
                })
                .child(space())
                .child(
                    ghost_icon(
                        "Cancel",
                        format!("Cancel editing {name} key"),
                        ICON_CLOSE,
                        t,
                    )
                    .press_on_return()
                    .disabled(s.busy)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        reset_step(s);
                        tx.focus(&cancel_focus, true);
                    }),
                )
                .child(
                    ghost_icon(format!("save-{key}"), format!("Save {name} key"), CHECK, t)
                        .press_on_return()
                        .disabled(s.busy || s.field(key).trim().is_empty())
                        .on_press(move |s: &mut State| save_key(s, &save, false)),
                )
        } else {
            row().key("api-key-actions").w_full().child(space()).child(
                button(if s.busy { "Saving…" } else { "Save key" }, t, true)
                    .key(format!("save-{key}"))
                    .label(format!("Save {name} key"))
                    .disabled(s.busy || s.field(key).trim().is_empty())
                    .on_press(move |s: &mut State| save_key(s, &save, false)),
            )
        })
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
    fn accounts_icons_keep_settings_grid_and_sign_out_requires_confirmation() {
        for size in [(720.0, 510.0), (1120.0, 780.0)] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview(&mut s, "accounts");
                    s
                })
                .headless_runtime(size, rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            let ([workspace_x, workspace_y, _, _], _) = rt.presented("workspace").unwrap();
            let ([grid_x, grid_y, grid_w, _], _) = rt.presented("accounts-grid").unwrap();
            assert_eq!(grid_x - workspace_x, crate::theme::WORKSPACE_GUTTER);
            assert_eq!(grid_y - workspace_y, 0.0);
            assert_eq!(grid_w, 592.0);
            for (key, title) in [
                ("account-connect", "Reconnect ChatGPT"),
                ("account-sign-out", "Sign out of ChatGPT"),
                ("select-MISTRAL_API_KEY", "Add Mistral key"),
                ("select-OPENAI_API_KEY", "Replace OpenAI key"),
            ] {
                let ([_, _, w, h], _) = rt.presented(key).unwrap();
                assert_eq!((w, h), (32.0, 32.0));
                assert!(
                    rt.accessibility_tree()
                        .nodes
                        .iter()
                        .any(|(_, node)| node.label() == Some(title))
                );
            }
            assert!(rt.find("account-sign-out-confirm").is_none());
            rt.click("account-sign-out");
            assert!(rt.find("account-sign-out-confirm").is_some());
            assert!(!rt.state.busy);
            rt.click("account-sign-out-cancel");
            assert!(rt.find("account-sign-out-confirm").is_none());
            assert_eq!(rt.presented_focus_key(), Some("account-sign-out"));
            rt.click("account-sign-out");
            rt.click("account-access-done");
            assert!(!rt.state.flags.contains(CONFIRM_SIGN_OUT));
            assert!(rt.find("manage-accounts").is_some());
        }
    }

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
