use reqwest::Method;
use rune::{Anim, El, Icon, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    review_motion::reveal_without_exit,
    state::{Page, State, string},
    theme::{
        CHECK, ICON_BACK, ICON_CLOSE, ICON_EDIT, ICON_OPEN, ICON_PLUS, ICON_REFRESH, LABEL, META,
        ROW_TITLE, TITLE, Theme, WORKSPACE_TOP, action, button, content, ghost_icon, input, label,
        paragraph, space,
    },
};

const CONFIRM_SIGN_OUT: &str = "account-sign-out-confirming";
const ICON_SIGN_IN: &str = "M11 4h5v12h-5 M3 10h9 M9 7l3 3-3 3";
const ICON_SIGN_OUT: &str = "M9 4H4v12h5 M7 10h10 M14 7l3 3-3 3";
const ICON_REMOVE: &str = "M4 6h12 M8 6V4h4v2 M6 6l1 10h6l1-10 M9 9v4 M11 9v4";

const ICON_KEY: &str =
    "M11 6a3.5 3.5 0 1 1 2.9 3.45L7 16.35H4v-3l6.55-6.55A3.6 3.6 0 0 1 11 6Z M14.5 6h.1";
static DEEPSEEK: Icon = Icon::svg(
    "DeepSeek",
    include_str!("../assets/setup-providers/deepseek.svg"),
);
static MISTRAL: Icon = Icon::svg(
    "Mistral",
    include_str!("../assets/setup-providers/mistral.svg"),
);
static META_MUSE: Icon = Icon::svg("Meta", include_str!("../assets/setup-providers/meta.svg"));

fn provider_mark(key: &str) -> Option<&'static Icon> {
    match key {
        "DEEPSEEK_API_KEY" => Some(&DEEPSEEK),
        "MISTRAL_API_KEY" => Some(&MISTRAL),
        "MUSE_API_KEY" => Some(&META_MUSE),
        _ => None,
    }
}

fn focus_help(el: El, s: &State, key: &str) -> El {
    let flag = format!("setup-focus:{key}");
    let open = s.flags.contains(&flag);
    el.help_open(open)
        .on_focus_change(move |s: &mut State, focused, tx| {
            if focused && tx.focus_visible() {
                s.flags.insert(flag.clone());
            } else {
                s.flags.remove(&flag);
            }
        })
}

fn setup_icon(s: &State, t: Theme, key: &str, title: &str, path: &str, primary: bool) -> El {
    let el = if primary {
        crate::theme::primary_icon(key, title, path, t)
    } else {
        ghost_icon(key, title, path, t)
    };
    focus_help(el.size(40.0, 36.0).press_on_return(), s, key)
}

fn key_choice(s: &State, t: Theme) -> El {
    setup_icon(s, t, "Use an API key", "Use an API key", ICON_KEY, false)
        .radius(t.radius.md)
        .fill(t.card)
        .border(1.0, t.rule)
        .disabled(s.busy)
        .on_press(open_providers)
}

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

pub fn view(s: &State, t: Theme, height: f32) -> El {
    let doc = s.doc("onboarding");
    if !s.needs_onboarding {
        return accounts(s, t, doc);
    }
    let login = &doc["chatgpt"];
    let status = string(login, "status");
    let active = matches!(status, "waiting" | "connecting");
    let (back_to, focus) = match &s.setup_step {
        SetupStep::Provider if !active => (Some("Back to sign-in"), None),
        SetupStep::Key(key) if !active => {
            (Some("Back to providers"), Some(format!("choose-{key}")))
        }
        _ => (None, None),
    };
    let top = ((height - 126.0) * 0.43).clamp(24.0, 330.0);
    let header = row()
        .key("setup-anchor")
        .w_full()
        .h(32.0)
        .items_center()
        .child(if let Some(destination) = back_to {
            let focus = focus.clone();
            back(t, s.busy, destination).on_press(move |s: &mut State, tx: &mut Tx| {
                go_back(s, tx, focus.as_deref());
            })
        } else {
            label("Bud", ROW_TITLE, t.secondary).key("setup-wordmark")
        });
    let stage = if doc.is_null() {
        setup_stage("setup-loading")
            .child(label("Connect a model", TITLE, t.ink))
            .child(crate::settings::loading(s, "onboarding", t))
    } else if active || status == "error" && matches!(&s.setup_step, SetupStep::Welcome) {
        let error = string(login, "error");
        let (key, title) = match status {
            "waiting" => ("setup-browser", "Finish sign-in in your browser"),
            "connecting" => ("setup-models", "Connecting your models…"),
            _ if !error.is_empty() => (
                "setup-error",
                error
                    .split(" Try ")
                    .next()
                    .unwrap_or(error)
                    .trim_end_matches('.'),
            ),
            _ => ("setup-error", "Couldn’t connect to ChatGPT"),
        };
        let mut state = setup_stage(key)
            .child(label(title, TITLE, t.ink).wrap_anywhere())
            .child(setup_login_actions(s, t, login));
        if status == "error" {
            state = state.child(key_choice(s, t));
        }
        if let Some(error) = &s.error {
            state = state.child(
                paragraph(error, t.error)
                    .key("setup-inline-error")
                    .wrap_anywhere(),
            );
        }
        reveal_without_exit(state, t)
    } else {
        match &s.setup_step {
            SetupStep::Welcome => {
                let mut stage = setup_stage("setup-welcome")
                    .transition_motion(Anim::INSTANT, Anim::INSTANT)
                    .child(label("Connect a model", TITLE, t.ink))
                    .child(
                        row()
                            .key("setup-choices")
                            .w_full()
                            .items_center()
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
                                .key("Continue with ChatGPT")
                                .min_w(164.0)
                                .h(36.0)
                                .press_on_return()
                                .disabled(s.busy)
                                .on_press(|s: &mut State| login_action(s, "start")),
                            )
                            .child(key_choice(s, t)),
                    );

                if let Some(error) = &s.error {
                    stage = stage.child(
                        paragraph(error, t.error)
                            .key("setup-inline-error")
                            .wrap_anywhere(),
                    );
                }
                stage
            }
            SetupStep::Provider => reveal_without_exit(
                setup_stage("setup-provider")
                    .child(label("Choose a provider", TITLE, t.ink))
                    .child(provider_choices(s, t)),
                t,
            ),
            SetupStep::Key(key) => setup_stage("setup-key")
                .child(reveal_without_exit(
                    label(
                        format!("{} API key", string(&doc["keys"][key], "label")),
                        TITLE,
                        t.ink,
                    )
                    .wrap_anywhere()
                    .key(format!("setup-provider-heading-{key}")),
                    t,
                ))
                // Never capture the secure editor as departing animation content.
                .child(key_input(s, t, key, &doc["keys"][key], None)),
        }
    };
    let pane = content(252.0)
        .key("bud-setup")
        .pt(top)
        .gap(12.0)
        .child(header)
        .child(stage)
        .on_key_preview(move |s: &mut State, event, tx| {
            if event.key != rune::Key::Escape || s.busy || back_to.is_none() {
                return false;
            }
            go_back(s, tx, focus.as_deref());
            true
        });
    crate::scroll(pane).transition_motion(Anim::INSTANT, Anim::INSTANT)
}

fn setup_stage(key: &str) -> El {
    col().key(key).w_full().min_w(0.0).gap(14.0)
}

fn back(t: Theme, busy: bool, destination: &str) -> El {
    ghost_icon("Back", destination, ICON_BACK, t)
        .press_on_return()
        .disabled(busy)
}

fn go_back(s: &mut State, tx: &mut Tx, provider: Option<&str>) {
    if s.busy {
        return;
    }
    if let Some(focus) = provider {
        choose_provider(s);
        tx.focus(focus, true);
    } else {
        reset_step(s);
        tx.focus("Use an API key", true);
    }
    tx.animated();
}

fn open_providers(s: &mut State, tx: &mut Tx) {
    if s.busy {
        return;
    }
    choose_provider(s);
    tx.animated();
    let first = s.doc("onboarding")["keys"].as_object().and_then(|keys| {
        keys.iter()
            .filter(|(_, spec)| spec["group"] == "model")
            .min_by_key(|(key, _)| (*key != "OPENAI_API_KEY", *key))
            .map(|(key, _)| format!("choose-{key}"))
    });
    if let Some(key) = first {
        tx.focus(&key, true);
    }
}

fn accounts(s: &State, t: Theme, doc: &Value) -> El {
    let close = |s: &mut State, tx: &mut Tx| {
        if s.busy {
            return;
        }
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
    let cancel = || {
        setup_icon(s, t, "setup-cancel", "Cancel sign-in", ICON_CLOSE, false)
            .disabled(s.busy)
            .on_press(|s: &mut State| login_action(s, "cancel"))
    };
    let actions = row().key("setup-login-actions").gap(6.0).items_center();
    match string(login, "status") {
        "waiting" => {
            let url = string(login, "url").to_owned();
            actions
                .child(
                    setup_icon(s, t, "Reopen sign-in", "Reopen sign-in", ICON_OPEN, true)
                        .disabled(url.is_empty() || s.busy)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            if !s.busy && !url.is_empty() {
                                open_link(s, tx, &url);
                            }
                        }),
                )
                .child(cancel())
        }
        "connecting" => actions.child(cancel()),
        _ => {
            let retry = login["retry_available"] == true;
            let label = if retry {
                "Retry connection"
            } else {
                "Try sign-in again"
            };
            actions
                .child(
                    setup_icon(s, t, "setup-retry", label, ICON_REFRESH, true)
                        .disabled(s.busy)
                        .on_press(move |s: &mut State| {
                            login_action(s, if retry { "retry" } else { "start" })
                        }),
                )
                .child(cancel())
        }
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
    let first_run = s.needs_onboarding;
    s.mutate(
        Method::POST,
        format!("onboarding/chatgpt/{action}"),
        None,
        Some("onboarding"),
        move |s, doc, tx| {
            let status = string(&doc["chatgpt"], "status");
            if first_run && s.needs_onboarding && action == "cancel" && status == "idle" {
                tx.focus("Continue with ChatGPT", true);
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
    let mut list = col().key("setup-provider-list").w_full().gap(6.0);
    let Some(keys) = s.doc("onboarding")["keys"].as_object() else {
        return list;
    };
    let mut models: Vec<_> = keys
        .iter()
        .filter(|(_, spec)| spec["group"] == "model")
        .collect();
    models.sort_by_key(|(key, _)| (*key != "OPENAI_API_KEY", *key));
    for (index, pair) in models.chunks(4).enumerate() {
        let mut line = row()
            .key(format!("setup-provider-row-{index}"))
            .w_full()
            .gap(6.0);
        for (key, spec) in pair {
            let name = string(spec, "label");
            let id = format!("choose-{key}");
            let key = (*key).clone();
            let display = if let Some(mark) = provider_mark(&key) {
                rune::icon(mark, 20.0).color(t.ink).a11y_hidden()
            } else {
                label(name, LABEL, t.ink).wrap_anywhere()
            };
            let control = focus_help(
                action(name, t)
                    .key(id.clone())
                    .label(name)
                    .help(name)
                    .w(54.0)
                    .min_w(40.0)
                    .min_h(42.0)
                    .center()
                    .fill(t.card)
                    .child(display)
                    .press_on_return(),
                s,
                &id,
            );
            line = line.child(control.on_press(move |s: &mut State, tx: &mut Tx| {
                if s.busy {
                    return;
                }
                reset_step(s);
                s.setup_step = SetupStep::Key(key.clone());
                tx.animated();
                tx.focus(&key, true);
            }));
        }
        list = list.child(line);
    }
    list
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
                    .child({
                        let context = string(spec, "description");
                        let mut text = col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(1.0)
                            .child(label(name, LABEL, t.row_ink).wrap_anywhere());
                        if group == "integration" && !context.is_empty() {
                            text = text.child(label(context, META, t.secondary).wrap_anywhere());
                        }
                        text
                    })
                    .child(if configured {
                        label("Saved", META, t.secondary).key("provider-key-status")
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
                            if s.busy {
                                return;
                            }
                            reset_step(s);
                            s.setup_step = SetupStep::Key(select.clone());
                            tx.focus(&select, tx.focus_visible());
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
    if s.busy {
        return;
    }
    if !remove && s.field(key).trim().is_empty() {
        return;
    }
    let first_run = s.needs_onboarding;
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
            if !first_run || s.needs_onboarding {
                tx.focus(&focus, true);
            }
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
    let save_first_run = key.to_owned();
    let remove = key.to_owned();
    let cancel_focus = format!("select-{key}");
    let cancel = move |s: &mut State, tx: &mut Tx| {
        if !s.busy {
            reset_step(s);
            tx.focus(&cancel_focus, tx.focus_visible());
        }
    };
    let cancel_on_escape = cancel.clone();
    let editor = input(s, key, if settings.is_some() { "API key" } else { "" }, t)
        .label(format!("{name} API key"))
        .w_full()
        .single_line()
        .secure()
        .max_len(1024)
        .disabled(s.busy)
        .on_submit(move |s: &mut State, _| save_key(s, &submit, false));
    let field = if settings.is_some() {
        editor
    } else {
        let button_key = format!("save-{key}");
        row()
            .key("setup-key-row")
            .w_full()
            .items_center()
            .gap(8.0)
            .child(editor.grow(1.0).w(0.0).min_w(0.0))
            .child(
                setup_icon(s, t, &button_key, &format!("Save {name} key"), CHECK, true)
                    .disabled(s.busy || s.field(key).trim().is_empty())
                    .on_press(move |s: &mut State| save_key(s, &save_first_run, false)),
            )
    };
    col()
        .key(format!("key-form-{key}"))
        .on_key_preview(move |s: &mut State, event, tx| {
            if settings.is_some() && !s.busy && event.key == rune::Key::Escape {
                cancel_on_escape(s, tx);
                return true;
            }
            false
        })
        .instant_changes()
        .transition_motion(Anim::INSTANT, Anim::INSTANT)
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(field)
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
            label("Stored on this Bud server.", META, t.secondary).key("api-key-storage")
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
                    .on_press(cancel),
                )
                .child(
                    ghost_icon(format!("save-{key}"), format!("Save {name} key"), CHECK, t)
                        .press_on_return()
                        .disabled(s.busy || s.field(key).trim().is_empty())
                        .on_press(move |s: &mut State| save_key(s, &save, false)),
                )
        } else if s.busy {
            label("Saving…", META, t.secondary).key("api-key-actions")
        } else {
            rune::el().key("api-key-actions")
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
    fn provider_logos_keep_accessible_names_and_keyboard_help() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s, "welcome");
                s
            })
            .headless_runtime((360., 530.), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        rt.click("Use an API key");
        let tree = rt.accessibility_tree();
        for name in ["OpenAI", "DeepSeek", "Mistral", "Meta (Muse)"] {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some(name)),
                "{name}"
            );
        }
        rt.key(rune::KeyEvent {
            key: rune::Key::Tab,
            mods: Default::default(),
        });
        rt.frame(0.);
        assert_eq!(rt.presented_focus_key(), Some("choose-DEEPSEEK_API_KEY"));
        assert!(
            rt.state
                .flags
                .contains("setup-focus:choose-DEEPSEEK_API_KEY")
        );
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.);
        assert_eq!(rt.presented_focus_key(), Some("DEEPSEEK_API_KEY"));
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some("Save DeepSeek key"))
        );
    }

    #[test]
    fn keyboard_back_keeps_the_same_anchor_and_restores_focus() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s, "welcome");
                s
            })
            .headless_runtime((360., 530.), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        let anchor = rt.presented("setup-anchor").unwrap().0;
        rt.click("Use an API key");
        assert_eq!(rt.presented_focus_key(), Some("choose-OPENAI_API_KEY"));
        rt.click("choose-OPENAI_API_KEY");
        assert_eq!(rt.presented_focus_key(), Some("OPENAI_API_KEY"));
        rt.key(rune::KeyEvent {
            key: rune::Key::Text("fixture-secret".into()),
            mods: Default::default(),
        });
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: Default::default(),
        });
        rt.frame(0.);
        assert!(rt.state.field("OPENAI_API_KEY").is_empty());
        assert!(rt.find("OPENAI_API_KEY").is_none());
        assert_eq!(rt.presented_focus_key(), Some("choose-OPENAI_API_KEY"));
        assert_eq!(rt.presented("setup-anchor").unwrap().0, anchor);
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: Default::default(),
        });
        rt.frame(0.);
        assert_eq!(rt.presented_focus_key(), Some("Use an API key"));
        assert_eq!(rt.presented("setup-anchor").unwrap().0, anchor);
    }

    #[test]
    fn only_server_readiness_opens_chat_and_focuses_the_composer() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s, "key");
                s.snapshot = Default::default();
                s
            })
            .headless_runtime((720., 510.), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        rt.update(|s, tx| {
            s.apply_onboarding(
                json!({
                    "needs_onboarding": true, "chatgpt": { "status": "connecting" }
                }),
                tx,
            )
        });
        rt.frame(0.);
        assert!(rt.find("setup-models").is_some());
        assert!(rt.find("draft").is_none());
        rt.update(|s, tx| {
            s.apply_onboarding(
                json!({
                    "needs_onboarding": false, "chatgpt": { "status": "connected" }
                }),
                tx,
            )
        });
        rt.frame(0.);
        assert!(rt.find("setup-models").is_none());
        assert!(rt.state.field("OPENAI_API_KEY").is_empty());
        assert_eq!(rt.presented_focus_key(), Some("draft"));
    }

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
                s.apply_onboarding(
                    json!({"needs_onboarding": true, "chatgpt": {
                        "status": "waiting", "url": "https://example.invalid/sign-in"
                    }}),
                    tx,
                );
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
