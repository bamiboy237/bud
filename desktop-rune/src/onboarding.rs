use reqwest::Method;
use rune::{Anim, El, Icon, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    review_motion::reveal_without_exit,
    settings::{self, DETAIL, HEADER, ROW},
    state::{Page, State, Tab, string},
    theme::{
        CHECK, ICON_BACK, ICON_CLOSE, ICON_EDIT, ICON_OPEN, ICON_PLUS, ICON_REFRESH, LABEL, META,
        ROW_TITLE, TITLE, Theme, WORKSPACE_TOP, action, button, content, input, label, paragraph,
    },
};

const CONFIRM_SIGN_OUT: &str = "account-sign-out-confirming";
const CONFIRM_REMOVE_KEY: &str = "account-key-removal-confirming";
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

static OPENAI: Icon = Icon::svg(
    "OpenAI",
    include_str!("../assets/setup-providers/openai.svg"),
);
static EXA: Icon = Icon::svg("Exa", include_str!("../assets/setup-providers/exa.svg"));

static COMPOSIO: Icon = Icon::svg(
    "Composio",
    include_str!("../assets/setup-providers/composio.svg"),
);

fn provider_mark(key: &str) -> Option<&'static Icon> {
    match key {
        "DEEPSEEK_API_KEY" => Some(&DEEPSEEK),
        "MISTRAL_API_KEY" => Some(&MISTRAL),
        "MUSE_API_KEY" => Some(&META_MUSE),
        "OPENAI_API_KEY" | "CHATGPT" => Some(&OPENAI),
        "EXA_API_KEY" => Some(&EXA),
        "COMPOSIO_API_KEY" => Some(&COMPOSIO),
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

fn control_theme(t: Theme, enabled: bool) -> Theme {
    if enabled {
        t
    } else {
        Theme {
            secondary: t.disabled_ink,
            ..t
        }
    }
}

fn setup_icon(
    s: &State,
    t: Theme,
    key: &str,
    title: &str,
    clip: &str,
    primary: bool,
    enabled: bool,
) -> El {
    let el = if primary && enabled {
        crate::theme::catalog_primary_icon(key, title, clip, t)
    } else {
        let el = crate::theme::catalog_ghost_icon(key, title, clip, control_theme(t, enabled));
        if primary { el.fill(t.send_idle) } else { el }
    };
    focus_help(
        el.size(40.0, 36.0).press_on_return().disabled(!enabled),
        s,
        key,
    )
}

fn key_choice(s: &State, t: Theme) -> El {
    setup_icon(
        s,
        t,
        "Use an API key",
        "Use an API key",
        "key",
        false,
        !s.busy,
    )
    .radius(t.radius.md)
    .fill(t.card)
    .border(1.0, t.rule)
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
        if s.onboarding_open && !s.needs_onboarding {
            s.settings_errors.insert(
                "chatgpt".into(),
                "Couldn’t open the sign-in page. Try again.".into(),
            );
        } else {
            s.error = Some("Couldn’t open the sign-in page.".into());
        }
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
        if let Some(error) = s.error.as_ref().filter(|error| {
            status != "error"
                || error.trim().trim_end_matches('.') != title.trim().trim_end_matches('.')
        }) {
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
    crate::theme::catalog_ghost_icon("Back", destination, "chevron-left", t)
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
        .max_w(settings::PANE_WIDTH)
        .pt(WORKSPACE_TOP)
        .gap(24.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(4.0)
                .child(
                    settings::hover_icon(
                        settings::icon_control(
                            s,
                            t,
                            "account-access-done",
                            "Back to settings",
                            "chevron-left",
                            ICON_BACK,
                        ),
                        "account-access-done",
                        "chevron-left",
                    )
                    .press_on_return()
                    .disabled(s.busy)
                    .on_press(close),
                )
                .child(label("Accounts and API keys", HEADER, t.ink).wrap_anywhere()),
        );
    if doc.is_null() {
        body = body.child(crate::settings::loading(s, "onboarding", t));
    } else {
        body = body
            .child(settings::section(
                "Account",
                [account_row(s, t, &doc["chatgpt"])],
                t,
            ))
            .child(providers(s, t, "model"));
    }
    crate::scroll(
        crate::theme::workspace_frame()
            .items_center()
            .child(body.on_key_preview(move |s: &mut State, event, tx| {
                if event.key != rune::Key::Escape || s.busy {
                    return false;
                }
                if cancel_key_removal(s, tx) {
                    return true;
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
            })),
    )
    .transition_motion(Anim::INSTANT, Anim::INSTANT)
}

pub fn reset_step(s: &mut State) {
    s.flags.remove(CONFIRM_SIGN_OUT);
    s.flags.remove(CONFIRM_REMOVE_KEY);
    if let SetupStep::Key(key) = std::mem::take(&mut s.setup_step) {
        s.clear_fields(&[&key]);
        s.settings_errors.remove(&key);
        s.settings_motion.remove(&format!("editor-{key}"));
        s.settings_motion.remove(&format!("select-{key}"));
        s.settings_motion.remove("Cancel");
        s.settings_hovered.remove("Cancel");
    }
    s.error = None;
}

fn choose_provider(s: &mut State) {
    reset_step(s);
    s.setup_step = SetupStep::Provider;
}

fn setup_login_actions(s: &State, t: Theme, login: &Value) -> El {
    let cancel = || {
        setup_icon(s, t, "setup-cancel", "Cancel sign-in", "x", false, !s.busy)
            .on_press(|s: &mut State| login_action(s, "cancel"))
    };
    let actions = row().key("setup-login-actions").gap(6.0).items_center();
    match string(login, "status") {
        "waiting" => {
            let url = string(login, "url").to_owned();
            actions
                .child(
                    setup_icon(
                        s,
                        t,
                        "Reopen sign-in",
                        "Reopen sign-in",
                        "external-link",
                        true,
                        !url.is_empty() && !s.busy,
                    )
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
                    setup_icon(s, t, "setup-retry", label, "rotate-ccw", true, !s.busy).on_press(
                        move |s: &mut State| login_action(s, if retry { "retry" } else { "start" }),
                    ),
                )
                .child(key_choice(s, t))
                .child(cancel())
        }
    }
}

fn account_connect_syncing(s: &State) -> bool {
    s.settings_pending.contains("chatgpt") && s.flags.contains("account-connect-pending")
}

fn account_row(s: &State, t: Theme, login: &Value) -> El {
    let status = string(login, "status");
    // Prefer the backend's explicit credential/readiness boolean over an old
    // transient OAuth status. A stale "connected" status cannot prove readiness.
    let connected = login["connected"]
        .as_bool()
        .unwrap_or(status == "connected");
    let can_disconnect = connected || status == "connected";
    let syncing = account_connect_syncing(s);
    let detail = if syncing {
        if login["retry_available"] == true {
            "Connecting your models…"
        } else {
            "Opening sign-in…"
        }
    } else {
        match status {
            "waiting" => "Finish sign-in in your browser.",
            "connecting" => "Connecting your models…",
            "error" if !string(login, "error").trim().is_empty() => string(login, "error"),
            "error" => "Couldn’t connect to ChatGPT.",
            _ if connected => "Connected",
            "connected" => "Connection unavailable",
            _ => "Not connected",
        }
    };
    let mut actions = row().key("account-actions").gap(4.0).shrink_by(0.0);
    let action_icon = |key: &'static str, title, glyph, clip: &'static str, operation| {
        let syncing = key == "account-connect" && account_connect_syncing(s);
        settings::icon_control(
            s,
            control_theme(t, !s.busy || syncing),
            key,
            title,
            if syncing { "refresh-cw" } else { clip },
            glyph,
        )
        .press_on_return()
        .disabled(s.busy)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if s.busy {
                return;
            }
            login_action(s, operation);
            if s.settings_pending.contains("chatgpt") {
                settings::cue(
                    s,
                    tx,
                    key,
                    if key == "account-connect" {
                        "refresh-cw"
                    } else {
                        clip
                    },
                );
            }
        })
    };
    match status {
        "waiting" => {
            let url = string(login, "url").to_owned();
            actions = actions
                .child(action_icon(
                    "account-cancel",
                    "Cancel ChatGPT sign-in",
                    ICON_CLOSE,
                    "x",
                    "cancel",
                ))
                .child(
                    settings::icon_control(
                        s,
                        control_theme(t, !url.is_empty() && !s.busy),
                        "account-reopen",
                        "Reopen ChatGPT sign-in",
                        "external-link",
                        ICON_OPEN,
                    )
                    .press_on_return()
                    .disabled(url.is_empty() || s.busy)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        settings::cue(s, tx, "account-reopen", "external-link");
                        open_link(s, tx, &url);
                    }),
                );
        }
        "connecting" => {
            actions = actions.child(action_icon(
                "account-cancel",
                "Cancel ChatGPT sign-in",
                ICON_CLOSE,
                "x",
                "cancel",
            ));
        }
        _ => {
            if login["retry_available"] == true {
                actions = actions.child(action_icon(
                    "account-cancel",
                    "Cancel ChatGPT sign-in",
                    ICON_CLOSE,
                    "x",
                    "cancel",
                ));
            }
            let (title, glyph, clip, operation) = if login["retry_available"] == true {
                (
                    "Retry ChatGPT connection",
                    ICON_REFRESH,
                    "rotate-ccw",
                    "retry",
                )
            } else if status == "error" {
                ("Reconnect ChatGPT", ICON_REFRESH, "rotate-ccw", "start")
            } else if can_disconnect {
                (
                    "Reconnect or switch ChatGPT account",
                    ICON_REFRESH,
                    "refresh-cw",
                    "start",
                )
            } else {
                ("Sign in to ChatGPT", ICON_SIGN_IN, "log-in", "start")
            };
            actions = actions.child(action_icon(
                "account-connect",
                title,
                glyph,
                clip,
                operation,
            ));
            if can_disconnect {
                actions = actions.child(
                    settings::icon_control(
                        s,
                        control_theme(t, !s.busy && !s.flags.contains(CONFIRM_SIGN_OUT)),
                        "account-sign-out",
                        "Sign out of ChatGPT",
                        "log-out",
                        ICON_SIGN_OUT,
                    )
                    .press_on_return()
                    .disabled(s.busy || s.flags.contains(CONFIRM_SIGN_OUT))
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        s.flags.remove(CONFIRM_REMOVE_KEY);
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
            .min_h(56.0)
            .px(16.0)
            .py(6.0)
            .gap(8.0)
            .items_center()
            .child(
                row()
                    .key("chatgpt-account-identity")
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(12.0)
                    .items_center()
                    .child(
                        rune::icon(&OPENAI, 20.0)
                            .key("chatgpt-account-mark")
                            .color(t.ink)
                            .shrink_by(0.0)
                            .label("ChatGPT")
                            .help("ChatGPT"),
                    )
                    .child(reveal_without_exit(
                        label(
                            detail,
                            DETAIL,
                            if (status == "error" || (can_disconnect && !connected)) && !syncing {
                                t.error
                            } else {
                                t.secondary
                            },
                        )
                        .key(format!("account-status-{status}"))
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere(),
                        t,
                    )),
            )
            .child(actions),
    );
    if let Some(error) = s.settings_errors.get("chatgpt").filter(|error| {
        !syncing
            && (status != "error"
                || error.trim().trim_end_matches('.') != detail.trim().trim_end_matches('.'))
    }) {
        account = account.child(
            label(error, DETAIL, t.error)
                .px(16.0)
                .pb(12.0)
                .w_full()
                .wrap_anywhere(),
        );
    }
    if can_disconnect && s.flags.contains(CONFIRM_SIGN_OUT) {
        account = account.child(
            col()
                .key("account-confirm-sign-out")
                .w_full()
                .px(16.0)
                .pb(8.0)
                .gap(4.0)
                .child(label("Sign out of ChatGPT on this Bud server?", META, t.secondary).wrap())
                .child(
                    row()
                        .gap(4.0)
                        .child(
                            settings::icon_control(
                                s,
                                t,
                                "account-sign-out-cancel",
                                "Cancel sign out",
                                "x",
                                ICON_CLOSE,
                            )
                            .press_on_return()
                            .disabled(s.busy)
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

pub(crate) fn restore_login_error_focus(s: &mut State, tx: &mut Tx, action: &str) {
    s.flags.remove("account-connect-pending");
    s.settings_motion.remove("account-connect");
    let login = &s.doc("onboarding")["chatgpt"];
    let status = string(login, "status");
    let target = if s.needs_onboarding && matches!(s.setup_step, SetupStep::Welcome) {
        match status {
            "waiting" if action != "cancel" && !string(login, "url").is_empty() => "Reopen sign-in",
            "waiting" | "connecting" => "setup-cancel",
            "error" if action == "cancel" => "setup-cancel",
            "error" => "setup-retry",
            _ => "Continue with ChatGPT",
        }
    } else if !s.needs_onboarding && s.page == Page::Settings && s.onboarding_open {
        match status {
            "waiting" if action != "cancel" && !string(login, "url").is_empty() => "account-reopen",
            "waiting" | "connecting" => "account-cancel",
            _ if action == "cancel" && login["retry_available"] == true => "account-cancel",
            _ if action == "logout" && (login["connected"] == true || status == "connected") => {
                "account-sign-out"
            }
            _ => "account-connect",
        }
    } else {
        return;
    };
    if matches!(tx.focused(), None | Some("Settings")) || tx.focused() == Some(target) {
        tx.focus(target, true);
    }
}

fn login_action(s: &mut State, action: &'static str) {
    if s.busy {
        return;
    }
    s.flags.remove(CONFIRM_SIGN_OUT);
    let first_run = s.needs_onboarding;
    s.flags.remove("account-connect-pending");
    if !first_run && matches!(action, "start" | "retry") {
        s.flags.insert("account-connect-pending".into());
    }
    s.mutate_scoped(
        Method::POST,
        format!("onboarding/chatgpt/{action}"),
        None,
        Some("onboarding"),
        (!first_run).then(|| "chatgpt".into()),
        move |s, doc, tx| {
            s.flags.remove("account-connect-pending");
            s.settings_motion.remove("account-connect");
            let status = string(&doc["chatgpt"], "status");
            if first_run && s.needs_onboarding && action == "cancel" && status == "idle" {
                tx.focus("Continue with ChatGPT", true);
            }
            if action == "start" && status == "waiting" {
                open_link(s, tx, string(&doc["chatgpt"], "url"));
            } else if action == "logout"
                && s.onboarding_open
                && s.page == Page::Settings
                && matches!(
                    tx.focused(),
                    None | Some("Settings" | "account-sign-out-confirm")
                )
            {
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
            let ink = if s.busy { t.disabled_ink } else { t.ink };
            let display = if let Some(mark) = provider_mark(&key) {
                rune::icon(mark, 20.0).color(ink).a11y_hidden()
            } else {
                label(name, LABEL, ink).wrap_anywhere()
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
                    .press_on_return()
                    .disabled(s.busy),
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
    let mut rows = Vec::new();
    if let Some(keys) = doc["keys"].as_object() {
        for (key, spec) in keys.iter().filter(|(_, spec)| spec["group"] == group) {
            let name = string(spec, "label");
            let configured = spec["configured"] == true;
            let select = key.to_owned();
            let edit = matches!(&s.setup_step, SetupStep::Key(selected) if selected == key);
            let provider_row = row()
                .key("provider-label-and-action")
                .w_full()
                .min_h(if group == "integration" { 56.0 } else { 44.0 })
                .px(16.0)
                .py(6.0)
                .gap(8.0)
                .items_center();
            let provider_row = if group == "integration" {
                provider_row.radius(8.0).hover_fill(t.hover)
            } else {
                provider_row
            };
            let mut provider = col().key(format!("provider-{key}")).w_full().child(
                provider_row
                    .child({
                        let context = string(spec, "description");
                        let mut text = col().grow(1.0).min_w(0.0).gap(1.0).child(
                            if let Some(mark) = provider_mark(key) {
                                rune::icon(mark, 20.0).color(t.ink).label(name).help(name)
                            } else {
                                label(name, ROW, t.row_ink).wrap_anywhere()
                            },
                        );
                        if group == "integration"
                            && provider_mark(key).is_none()
                            && !context.is_empty()
                        {
                            text = text.child(label(context, DETAIL, t.secondary).wrap_anywhere());
                        }
                        text
                    })
                    .child(if edit {
                        rune::el().key("provider-editing").size(32.0, 32.0)
                    } else {
                        settings::icon_control(
                            s,
                            control_theme(t, !s.busy),
                            format!("select-{key}"),
                            if configured {
                                format!("Replace {name} key")
                            } else {
                                format!("Add {name} key")
                            },
                            if settings::motion_active(s, &format!("select-{key}"), "check")
                                && configured
                            {
                                "check"
                            } else if configured {
                                "pencil"
                            } else {
                                "plus"
                            },
                            if configured { ICON_EDIT } else { ICON_PLUS },
                        )
                        .press_on_return()
                        .disabled(s.busy)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            if s.busy {
                                return;
                            }
                            reset_step(s);
                            s.settings_errors.remove(&select);
                            s.setup_step = SetupStep::Key(select.clone());
                            settings::cue(s, tx, format!("editor-{select}"), "key");
                            tx.focus(&select, tx.focus_visible());
                        })
                    }),
            );
            if edit {
                provider = provider.child(
                    key_input(s, t, key, spec, Some(configured))
                        .px(16.0)
                        .pb(12.0),
                );
            }
            rows.push(provider);
        }
    }
    let list = if group == "integration" {
        col()
            .w_full()
            .gap(8.0)
            .child(label("Integration keys", DETAIL, t.secondary).px(16.0))
            .child(col().key("integration-key-body").w_full().children(rows))
    } else {
        settings::section("API keys", rows, t)
    };
    list.key(format!("{group}-key-list"))
}

fn can_remove_key(s: &State, key: &str) -> bool {
    !s.needs_onboarding
        && matches!(&s.setup_step, SetupStep::Key(selected) if selected == key)
        && s.doc("onboarding")["keys"][key]["configured"] == true
}

fn cancel_key_removal(s: &mut State, tx: &mut Tx) -> bool {
    if s.busy || !s.flags.remove(CONFIRM_REMOVE_KEY) {
        return false;
    }
    if let SetupStep::Key(key) = &s.setup_step {
        s.settings_errors.remove(key);
        let focus = if can_remove_key(s, key) {
            format!("remove-{key}")
        } else {
            key.clone()
        };
        tx.focus(&focus, tx.focus_visible());
    }
    true
}

fn key_focus_is_local(tx: &Tx, key: &str) -> bool {
    // Disabling the active editor falls back to the Settings rail (or no
    // focus in initial setup). Other focused controls indicate user intent.
    matches!(tx.focused(), None | Some("Settings")) || tx.focus_within(&format!("key-form-{key}"))
}

pub(crate) fn restore_key_error_focus(s: &State, tx: &mut Tx, scope: Option<&str>) {
    let SetupStep::Key(key) = &s.setup_step else {
        return;
    };
    let active = if s.needs_onboarding {
        scope.is_none()
    } else {
        scope == Some(key.as_str())
            && s.page == Page::Settings
            && (s.onboarding_open || s.tab == Tab::Integrations)
    };
    if !active || !key_focus_is_local(tx, key) {
        return;
    }
    if s.flags.contains(CONFIRM_REMOVE_KEY) && can_remove_key(s, key) {
        tx.focus(format!("cancel-remove-{key}"), true);
    } else {
        tx.focus(key, true);
    }
}

fn save_key(s: &mut State, key: &str, remove: bool) {
    if s.busy || !matches!(&s.setup_step, SetupStep::Key(selected) if selected == key) {
        return;
    }
    let confirming = s.flags.contains(CONFIRM_REMOVE_KEY);
    let can_remove = can_remove_key(s, key);
    if confirming && !can_remove {
        s.flags.remove(CONFIRM_REMOVE_KEY);
    }
    if remove {
        // The icon only arms a provider-scoped confirmation. An old event or
        // duplicate click cannot remove credentials directly.
        if !confirming || !can_remove {
            return;
        }
    } else if (confirming && can_remove) || s.field(key).trim().is_empty() {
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
    s.mutate_scoped(
        Method::POST,
        "onboarding/keys",
        Some(json!({"keys": {(key): value}})),
        Some("onboarding"),
        (!first_run).then(|| key.to_owned()),
        move |s, doc, tx| {
            let key = focus.trim_start_matches("select-");
            if first_run {
                finish_first_run_key(s, doc, key, tx);
                return;
            }
            if doc["keys"][key]["configured"].as_bool() != Some(!remove) {
                s.settings_errors.insert(
                    key.into(),
                    "Bud did not confirm the key change. Try again.".into(),
                );
                restore_key_error_focus(s, tx, Some(key));
                return;
            }
            // An async save may complete after the user leaves the editor.
            // Update the verified resource, but only close/focus the active form.
            if matches!(&s.setup_step, SetupStep::Key(selected) if selected == key) {
                let restore_focus = key_focus_is_local(tx, key);
                reset_step(s);
                if restore_focus {
                    tx.focus(&focus, true);
                }
                if !remove {
                    settings::cue(s, tx, focus.clone(), "check");
                }
            }
            if integration && s.page == Page::Settings && s.tab == Tab::Integrations {
                s.load("connections");
                // Saving the catalog credential changes its actual availability.
                // Refresh the current query/list immediately instead of requiring
                // the user to rediscover the manual refresh action.
                if key == "COMPOSIO_API_KEY" {
                    crate::tool_connections::refresh_catalog_after_key_change(s);
                }
            }
        },
    );
}

fn finish_first_run_key(s: &mut State, doc: Value, key: &str, tx: &mut Tx) {
    // apply_onboarding has already opened Chat when the first model is ready.
    if !s.needs_onboarding {
        return;
    }
    if doc["keys"][key]["configured"].as_bool() == Some(true) {
        s.clear_fields(&[key]);
        s.error = Some("Key saved, but no model is ready yet. Try another provider.".into());
    } else {
        s.error = Some("Bud did not confirm the key change. Try again.".into());
    }
    tx.focus(key, true);
}

fn key_input(s: &State, t: Theme, key: &str, spec: &Value, settings: Option<bool>) -> El {
    let name = string(spec, "label");
    let confirming = settings == Some(true) && s.flags.contains(CONFIRM_REMOVE_KEY);
    let editor_enabled = !s.busy && !confirming;
    let detail_inset = if settings.is_some() { 24.0 } else { 0.0 };
    let pending = s.busy && (settings.is_none() || s.settings_pending.contains(key));
    let submit = key.to_owned();
    let save = key.to_owned();
    let save_first_run = key.to_owned();
    let remove = key.to_owned();
    let confirm_remove = key.to_owned();
    let cancel_focus = format!("select-{key}");
    let cancel = move |s: &mut State, tx: &mut Tx| {
        if !s.busy {
            reset_step(s);
            tx.focus(&cancel_focus, tx.focus_visible());
        }
    };
    let cancel_on_escape = cancel.clone();
    let editor = input(s, key, "", t)
        .label(format!("{name} API key"))
        .w_full()
        .single_line()
        .secure()
        .max_len(1024)
        .disabled(!editor_enabled)
        .on_submit(move |s: &mut State, _| save_key(s, &submit, false));
    let field = if let Some(configured) = settings {
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(if let Some(icon) = crate::icon_motion::lookup("key") {
                if !t.reduced_motion && settings::motion_active(s, &format!("editor-{key}"), "key")
                {
                    icon.play(
                        16.0,
                        t.secondary,
                        rune::AnimPlayback::play()
                            .once()
                            .speed(icon.period_ms as f32 / 180.0),
                    )
                } else {
                    icon.still(16.0, t.secondary)
                }
            } else {
                crate::theme::icon(ICON_KEY, t.secondary)
            })
            .child(editor.radius(6.0).grow(1.0).w(0.0).min_w(0.0))
            .child(
                row()
                    .key("api-key-actions")
                    .gap(4.0)
                    .items_center()
                    .children(configured.then(|| {
                        settings::icon_control(
                            s,
                            control_theme(t, editor_enabled),
                            format!("remove-{key}"),
                            format!("Remove {name} key"),
                            "trash-2",
                            ICON_REMOVE,
                        )
                        .press_on_return()
                        .disabled(!editor_enabled)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            if !s.busy && can_remove_key(s, &remove) {
                                s.flags.remove(CONFIRM_SIGN_OUT);
                                s.settings_errors.remove(&remove);
                                s.flags.insert(CONFIRM_REMOVE_KEY.into());
                                tx.focus(format!("cancel-remove-{remove}"), true);
                            }
                        })
                    }))
                    .child({
                        let control = settings::icon_control(
                            s,
                            control_theme(t, editor_enabled),
                            "Cancel",
                            format!("Cancel editing {name} key"),
                            "x",
                            ICON_CLOSE,
                        );
                        if editor_enabled {
                            settings::hover_icon(control, "Cancel", "x")
                        } else {
                            control
                        }
                        .press_on_return()
                        .disabled(!editor_enabled)
                        .on_press(cancel)
                    })
                    .child(
                        settings::icon_control(
                            s,
                            control_theme(t, editor_enabled && !s.field(key).trim().is_empty()),
                            format!("save-{key}"),
                            format!("Save {name} key"),
                            "check",
                            CHECK,
                        )
                        .press_on_return()
                        .disabled(!editor_enabled || s.field(key).trim().is_empty())
                        .on_press(move |s: &mut State| save_key(s, &save, false)),
                    ),
            )
    } else {
        let button_key = format!("save-{key}");
        row()
            .key("setup-key-row")
            .w_full()
            .items_center()
            .gap(8.0)
            .child(editor.grow(1.0).w(0.0).min_w(0.0))
            .child(
                setup_icon(
                    s,
                    t,
                    &button_key,
                    &format!("Save {name} key"),
                    "check",
                    true,
                    !s.busy && !s.field(key).trim().is_empty(),
                )
                .on_press(move |s: &mut State| save_key(s, &save_first_run, false)),
            )
    };
    col()
        .key(format!("key-form-{key}"))
        .on_key_preview(move |s: &mut State, event, tx| {
            if settings.is_some() && !s.busy && event.key == rune::Key::Escape {
                if !cancel_key_removal(s, tx) {
                    cancel_on_escape(s, tx);
                }
                return true;
            }
            false
        })
        .instant_changes()
        .transition_motion(Anim::INSTANT, Anim::INSTANT)
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(field)
        .children(confirming.then(|| {
            row()
                .key("key-removal-confirmation")
                .w_full()
                .items_center()
                .gap(8.0)
                .py(6.0)
                .child(
                    label(format!("Remove the saved {name} key?"), DETAIL, t.row_ink)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere(),
                )
                .child(
                    settings::icon_control(
                        s,
                        control_theme(t, !s.busy),
                        format!("cancel-remove-{key}"),
                        format!("Cancel removing {name} key"),
                        "x",
                        ICON_CLOSE,
                    )
                    .disabled(s.busy)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        cancel_key_removal(s, tx);
                    }),
                )
                .child(
                    action("Remove key", t)
                        .key(format!("confirm-remove-{key}"))
                        .label(format!("Confirm removal of {name} key"))
                        .press_on_return()
                        .shrink_by(0.0)
                        .h(32.0)
                        .px(10.0)
                        .center()
                        .fill(t.error.alpha(0.10))
                        .disabled(s.busy)
                        .child(label(
                            "Remove key",
                            LABEL,
                            if s.busy { t.disabled_ink } else { t.error },
                        ))
                        .on_press(move |s: &mut State| save_key(s, &confirm_remove, true)),
                )
        }))
        .children((key == "COMPOSIO_API_KEY").then(|| {
            paragraph(
                "Copy a project API key from Composio’s Project Settings.",
                t.secondary,
            )
            .key("key-type-help")
            .pl(detail_inset)
        }))
        .children(
            if let Some(error) = (if settings.is_some() {
                s.settings_errors.get(key)
            } else {
                s.error.as_ref()
            })
            .filter(|_| !pending)
            {
                Some(
                    label(
                        error,
                        if settings.is_some() { DETAIL } else { META },
                        t.error,
                    )
                    .key("api-key-error")
                    .pl(detail_inset)
                    .wrap_anywhere(),
                )
            } else {
                (settings.is_none() && !pending).then(|| {
                    label("Stored on this Bud server.", META, t.secondary).key("api-key-storage")
                })
            },
        )
        .children(pending.then(|| {
            label(
                if confirming {
                    "Removing…"
                } else {
                    "Saving…"
                },
                DETAIL,
                t.secondary,
            )
            .key("api-key-pending")
            .pl(detail_inset)
        }))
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
    fn setup_catalog_controls_keep_original_targets_and_accessibility() {
        for (scene, controls) in [
            ("welcome", vec![("Use an API key", "Use an API key")]),
            (
                "waiting",
                vec![
                    ("Reopen sign-in", "Reopen sign-in"),
                    ("setup-cancel", "Cancel sign-in"),
                ],
            ),
            (
                "retry",
                vec![
                    ("setup-retry", "Retry connection"),
                    ("setup-cancel", "Cancel sign-in"),
                ],
            ),
            ("key", vec![("save-OPENAI_API_KEY", "Save OpenAI key")]),
        ] {
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    preview(&mut s, scene);
                    s
                })
                .headless_runtime((720., 510.), rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.);
            for (key, title) in controls {
                let ([_, _, w, h], _) = rt.presented(key).unwrap();
                assert_eq!((w, h), (40., 36.), "{key}");
                assert!(
                    rt.accessibility_tree()
                        .nodes
                        .iter()
                        .any(|(_, node)| node.label() == Some(title))
                );
            }
        }
    }

    #[test]
    fn retry_choices_share_one_row_and_keep_their_targets() {
        for size in [(720., 510.), (1120., 780.)] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview(&mut s, "retry");
                    s
                })
                .headless_runtime(size, rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.);
            let ([retry_x, retry_y, retry_w, retry_h], _) = rt.presented("setup-retry").unwrap();
            let ([key_x, key_y, key_w, key_h], _) = rt.presented("Use an API key").unwrap();
            let ([cancel_x, cancel_y, cancel_w, cancel_h], _) =
                rt.presented("setup-cancel").unwrap();
            assert_eq!((retry_w, retry_h), (40., 36.));
            assert_eq!((key_w, key_h), (40., 36.));
            assert_eq!((cancel_w, cancel_h), (40., 36.));
            assert!((retry_y - key_y).abs() < 1. && (key_y - cancel_y).abs() < 1.);
            assert!(retry_x + retry_w <= key_x && key_x + key_w <= cancel_x);
        }
    }

    #[test]
    fn an_empty_setup_key_has_a_visibly_disabled_check_until_edited() {
        for mode in ["light", "dark"] {
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    preview(&mut s, "key");
                    s.docs.get_mut("settings").unwrap()["appearance"]["mode"] = json!(mode);
                    s.clear_fields(&["OPENAI_API_KEY"]);
                    s.error = None;
                    s
                })
                .headless_runtime((720., 510.), rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.);
            let t = Theme::new(&rt.state.doc("settings")["appearance"], false).compact_workspace();
            let check = |rt: &rune::Runtime<State>| {
                rt.elements()
                    .into_iter()
                    .find(|el| el.key.as_deref() == Some("save-OPENAI_API_KEY"))
                    .unwrap()
            };
            assert_eq!(check(&rt).fill, t.send_idle);
            assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
                node.label() == Some("Save OpenAI key") && node.is_disabled()
            }));
            let rect = check(&rt).rect;
            rt.click("OPENAI_API_KEY");
            rt.paste("synthetic-fixture");
            rt.frame(0.);
            assert_eq!(check(&rt).fill, t.primary);
            assert_eq!(check(&rt).rect, rect);
            assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
                node.label() == Some("Save OpenAI key") && !node.is_disabled()
            }));
            rt.update(|s, _| s.busy = true);
            rt.frame(0.);
            assert_eq!(check(&rt).fill, t.send_idle);
            assert_eq!(check(&rt).rect, rect);
        }
    }

    #[test]
    fn secure_native_key_editor_does_not_admit_ime_preedit() {
        for first_run in [false, true] {
            let mut rt = crate::app()
                .init(move || {
                    let mut s = State::default();
                    preview(&mut s, if first_run { "key" } else { "accounts" });
                    s.setup_step = SetupStep::Key("OPENAI_API_KEY".into());
                    s.clear_fields(&["OPENAI_API_KEY"]);
                    s.error = None;
                    s
                })
                .headless_runtime((720., 510.), rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            rt.click("OPENAI_API_KEY");
            rt.paste("synthetic-key");
            rt.ime(rune::Ime::Preedit("candidate".into(), None, Vec::new()));
            rt.frame(0.0);
            assert!(!rt.state.field_is_composing("OPENAI_API_KEY"));
            assert_eq!(rt.state.field("OPENAI_API_KEY"), "synthetic-key");
            assert!(
                rt.accessibility_tree()
                    .nodes
                    .iter()
                    .all(|(_, node)| node.label() != Some("synthetic-key"))
            );
        }
    }

    #[test]
    fn account_refresh_requires_the_actual_connect_mutation() {
        let mut s = State::default();
        preview(&mut s, "accounts");
        s.settings_pending.insert("chatgpt".into());
        assert!(
            !account_connect_syncing(&s),
            "cancel / logout are not reconnect"
        );
        s.flags.insert("account-connect-pending".into());
        assert!(account_connect_syncing(&s));
        s.settings_pending.remove("chatgpt");
        assert!(
            !account_connect_syncing(&s),
            "completed or failed request is idle"
        );
    }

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
    fn busy_provider_choices_are_semantically_disabled() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s, "providers");
                s.busy = true;
                s
            })
            .headless_runtime((720., 510.), rune::Env::default());
        rt.frame(0.);
        for name in ["OpenAI", "DeepSeek", "Mistral", "Meta (Muse)"] {
            assert!(
                rt.accessibility_tree()
                    .nodes
                    .iter()
                    .any(|(_, node)| { node.label() == Some(name) && node.is_disabled() })
            );
        }
    }

    #[test]
    fn first_run_key_result_only_advances_when_ready() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s, "key");
                s
            })
            .headless_runtime((720., 510.), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        let key = "OPENAI_API_KEY";
        rt.update(|s, tx| {
            finish_first_run_key(
                s,
                json!({"keys":{"OPENAI_API_KEY":{"configured":false}}}),
                key,
                tx,
            )
        });
        rt.frame(0.);
        assert_eq!(rt.state.field(key), "offline-demo-key");
        assert!(rt.find(key).is_some());
        assert_eq!(rt.presented_focus_key(), Some(key));
        rt.update(|s, tx| {
            finish_first_run_key(
                s,
                json!({"keys":{"OPENAI_API_KEY":{"configured":true}}}),
                key,
                tx,
            )
        });
        rt.frame(0.);
        assert!(rt.state.field(key).is_empty());
        assert!(rt.find(key).is_some());
        assert!(
            rt.state
                .error
                .as_deref()
                .unwrap()
                .contains("no model is ready")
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
            assert!((grid_x - (workspace_x + (size.0 - 60.0 - 592.0) / 2.0)).abs() < 1.0);
            assert_eq!(grid_y - workspace_y, 0.0);
            assert_eq!(grid_w, 592.0);
            for (key, title) in [
                ("account-connect", "Reconnect or switch ChatGPT account"),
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
            let ([_, _, w, h], _) = rt.presented("account-sign-out-cancel").unwrap();
            assert_eq!((w, h), (32.0, 32.0));
            assert!(
                rt.accessibility_tree()
                    .nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some("Cancel sign out"))
            );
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
    fn removing_a_key_requires_explicit_current_confirmation_and_posts_only_that_key() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;
        use std::time::{Duration, Instant};

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let tokio = tokio::runtime::Runtime::new().unwrap();
        let _guard = tokio.enter();
        let app = crate::app();
        let handle = app.handle();
        let api = crate::api::Api::approval_fixture(listener.local_addr().unwrap());
        let key = "OPENAI_API_KEY";
        let select = format!("select-{key}");
        let remove = format!("remove-{key}");
        let cancel = format!("cancel-remove-{key}");
        let confirm = format!("confirm-remove-{key}");
        let mut rt = app
            .init(move || {
                let mut s = State::with_handle(handle);
                preview(&mut s, "accounts");
                s.api = Some(api);
                s
            })
            .headless_runtime((720., 510.), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        rt.click(&select);
        // The configured key is never put into the field. An unsaved replacement
        // must remain intact if removal is cancelled.
        rt.click(key);
        rt.paste("synthetic-replacement");
        rt.frame(0.);
        assert!(!rt.state.flags.contains(CONFIRM_REMOVE_KEY));
        rt.update(move |s, _| save_key(s, key, true));
        assert!(!rt.state.busy, "an unconfirmed removal must not send");
        rt.click(&remove);
        assert!(rt.find(&confirm).is_some());
        assert_eq!(rt.presented_focus_key(), Some(cancel.as_str()));
        assert!(!rt.state.busy);
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: Default::default(),
        });
        rt.frame(0.);
        assert!(!rt.state.flags.contains(CONFIRM_REMOVE_KEY));
        assert_eq!(rt.state.field(key), "synthetic-replacement");
        assert!(rt.find(&confirm).is_none());
        assert_eq!(rt.presented_focus_key(), Some(remove.as_str()));
        rt.click(&remove);
        // A stale event from a different provider cannot use this consent
        // or even clear the active provider's confirmation.
        rt.update(|s, _| save_key(s, "MISTRAL_API_KEY", true));
        assert!(!rt.state.busy);
        assert!(rt.state.flags.contains(CONFIRM_REMOVE_KEY));
        rt.update(move |s, _| save_key(s, key, false));
        assert!(
            !rt.state.busy,
            "replacement must not run while removal is armed"
        );
        rt.click(&confirm);
        assert!(rt.state.busy);
        rt.click(&confirm);
        assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
            node.label() == Some("Confirm removal of OpenAI key") && node.is_disabled()
        }));
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("No confirmed key-removal POST: {error}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "POST /onboarding/keys HTTP/1.1");
        let mut len = 0;
        loop {
            line.clear();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            if line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                len = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; len];
        reader.read_exact(&mut body).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"keys":{"OPENAI_API_KEY":null}})
        );
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        let mut response = rt.state.doc("onboarding").clone();
        response["keys"][key]["configured"] = json!(false);
        let payload = response.to_string();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while rt.state.busy {
            assert!(
                Instant::now() < deadline,
                "key removal acknowledgement never arrived"
            );
            rt.frame(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(rt.state.doc("onboarding")["keys"][key]["configured"], false);
        assert!(rt.find(&select).is_some());
        assert!(rt.find(&confirm).is_none());
        assert!(!rt.state.flags.contains(CONFIRM_REMOVE_KEY));
        assert_eq!(rt.presented_focus_key(), Some(select.as_str()));
        assert!(rt.state.field(key).is_empty());
    }

    #[test]
    fn sign_in_failure_restores_the_relevant_control_without_stealing_navigation() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        use std::time::{Duration, Instant};

        for (scene, control, action, navigate) in [
            ("welcome", "Continue with ChatGPT", "start", false),
            ("retry", "setup-retry", "retry", false),
            ("waiting", "setup-cancel", "cancel", false),
            ("connecting", "setup-cancel", "cancel", false),
            ("accounts", "account-connect", "start", false),
            ("accounts", "account-connect", "start", true),
        ] {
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
                    preview(&mut s, scene);
                    s.api = Some(api);
                    s
                })
                .headless_runtime((720., 510.), rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.);
            rt.click(control);
            rt.frame(0.);
            assert!(rt.state.busy, "{scene}");
            let deadline = Instant::now() + Duration::from_secs(3);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(error) => panic!("No sign-in request: {error}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(
                line.trim(),
                format!("POST /onboarding/chatgpt/{action} HTTP/1.1")
            );
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
            }
            if navigate {
                rt.click("Home");
                rt.frame(0.);
                assert!(rt.state.page == Page::Home);
            }
            stream
                .write_all(
                    b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                )
                .unwrap();
            drop(stream);
            let deadline = Instant::now() + Duration::from_secs(3);
            while rt.state.busy {
                assert!(
                    Instant::now() < deadline,
                    "sign-in rejection did not settle"
                );
                rt.frame(0.2);
                std::thread::sleep(Duration::from_millis(5));
            }
            if navigate {
                assert!(rt.state.page == Page::Home);
                assert_ne!(rt.presented_focus_key(), Some(control));
            } else {
                assert_eq!(rt.presented_focus_key(), Some(control), "{scene}");
                assert!(!rt.state.flags.contains("account-connect-pending"));
                assert!(
                    rt.elements()
                        .iter()
                        .any(|part| part.text.as_deref()
                            == Some("Bud couldn’t complete the request."))
                );
            }
        }
    }

    #[test]
    fn rejected_key_request_restores_only_the_active_editor_keyboard_focus() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::{TcpListener, TcpStream};
        use std::time::{Duration, Instant};

        fn receive(listener: &TcpListener) -> (TcpStream, Value) {
            let deadline = Instant::now() + Duration::from_secs(3);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(error) => panic!("No expected key request: {error}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "POST /onboarding/keys HTTP/1.1");
            let mut len = 0;
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            (stream, serde_json::from_slice(&body).unwrap())
        }

        fn settle(rt: &mut rune::Runtime<State>) {
            let deadline = Instant::now() + Duration::from_secs(3);
            while rt.state.busy {
                assert!(Instant::now() < deadline, "key request did not settle");
                rt.frame(0.2);
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        for outcome in [
            "retry",
            "escape",
            "focus elsewhere",
            "focus elsewhere success",
            "navigate",
            "remove",
        ] {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            listener.set_nonblocking(true).unwrap();
            let tokio = tokio::runtime::Runtime::new().unwrap();
            let _guard = tokio.enter();
            let app = crate::app();
            let handle = app.handle();
            let api = crate::api::Api::approval_fixture(listener.local_addr().unwrap());
            let key = if outcome == "remove" {
                "OPENAI_API_KEY"
            } else {
                "MISTRAL_API_KEY"
            };
            let select = format!("select-{key}");
            let mut rt = app
                .init(move || {
                    let mut s = State::with_handle(handle);
                    preview(&mut s, "accounts");
                    s.api = Some(api);
                    s
                })
                .headless_runtime((720., 510.), rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.);
            rt.click(&select);
            rt.paste("synthetic-rejected-credential");
            rt.frame(0.);
            if outcome == "remove" {
                rt.click(&format!("remove-{key}"));
                rt.click(&format!("confirm-remove-{key}"));
            } else {
                rt.key(rune::KeyEvent {
                    key: rune::Key::Enter,
                    mods: Default::default(),
                });
            }
            rt.frame(0.);
            assert!(rt.state.busy, "{outcome}");
            let (mut stream, body) = receive(&listener);
            assert_eq!(
                body,
                json!({"keys":{(key):if outcome == "remove" {Value::Null} else {json!("synthetic-rejected-credential")}}})
            );
            if outcome.starts_with("focus elsewhere") {
                rt.update(|_, tx| tx.focus("Home", true));
                rt.frame(0.);
                assert_eq!(rt.presented_focus_key(), Some("Home"));
            } else if outcome == "navigate" {
                rt.click("Home");
                rt.frame(0.);
                assert!(rt.state.page == Page::Home);
            }
            if outcome == "focus elsewhere success" {
                let mut response = rt.state.doc("onboarding").clone();
                response["keys"][key]["configured"] = json!(true);
                let payload = response.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    payload.len(),
                    payload
                )
                .unwrap();
                drop(stream);
                settle(&mut rt);
                assert_eq!(rt.presented_focus_key(), Some("Home"));
                assert!(rt.find(&select).is_some());
                assert!(rt.find("api-key-error").is_none());
                continue;
            }
            stream.write_all(b"HTTP/1.1 422 Unprocessable Entity\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
            drop(stream);
            settle(&mut rt);
            if outcome == "navigate" {
                assert!(rt.state.page == Page::Home);
                assert!(rt.find(&format!("key-form-{key}")).is_none());
                assert_ne!(rt.presented_focus_key(), Some(key));
                rt.click("Settings");
                rt.frame(0.4);
                rt.settle_all();
                rt.frame(0.6);
                rt.click("manage-accounts");
                rt.frame(0.7);
                rt.settle_all();
                rt.click(&select);
                rt.frame(0.8);
                assert!(rt.find("api-key-error").is_none());
                assert!(rt.state.field(key).is_empty());
                continue;
            }
            assert!(rt.find("api-key-error").is_some());
            assert_eq!(rt.state.field(key), "synthetic-rejected-credential");
            assert!(!rt.state.settings_pending.contains(key));
            if outcome == "focus elsewhere" {
                assert_eq!(rt.presented_focus_key(), Some("Home"));
            } else if outcome == "remove" {
                let cancel = format!("cancel-remove-{key}");
                assert_eq!(rt.presented_focus_key(), Some(cancel.as_str()));
                rt.key(rune::KeyEvent {
                    key: rune::Key::Escape,
                    mods: Default::default(),
                });
                rt.frame(0.);
                assert!(!rt.state.flags.contains(CONFIRM_REMOVE_KEY));
                assert_eq!(rt.state.field(key), "synthetic-rejected-credential");
                assert!(rt.find("api-key-error").is_none());
            } else {
                assert_eq!(rt.presented_focus_key(), Some(key), "{outcome}");
                if outcome == "escape" {
                    rt.key(rune::KeyEvent {
                        key: rune::Key::Tab,
                        mods: Default::default(),
                    });
                    rt.frame(0.);
                    assert_eq!(rt.presented_focus_key(), Some("Cancel"));
                    rt.key(rune::KeyEvent {
                        key: rune::Key::Escape,
                        mods: Default::default(),
                    });
                    rt.frame(0.);
                    assert_eq!(rt.presented_focus_key(), Some(select.as_str()));
                    assert!(rt.state.field(key).is_empty());
                    rt.click(&select);
                    rt.frame(0.);
                    assert!(rt.find("api-key-error").is_none());
                } else {
                    rt.key(rune::KeyEvent {
                        key: rune::Key::Command('a'),
                        mods: rune::Mods {
                            cmd: true,
                            ..Default::default()
                        },
                    });
                    rt.paste("synthetic-corrected-credential");
                    rt.key(rune::KeyEvent {
                        key: rune::Key::Enter,
                        mods: Default::default(),
                    });
                    rt.frame(0.);
                    assert!(rt.state.busy);
                    let (mut stream, body) = receive(&listener);
                    assert_eq!(
                        body,
                        json!({"keys":{(key):"synthetic-corrected-credential"}})
                    );
                    let mut response = rt.state.doc("onboarding").clone();
                    response["keys"][key]["configured"] = json!(true);
                    let payload = response.to_string();
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        payload.len(),
                        payload
                    )
                    .unwrap();
                    drop(stream);
                    settle(&mut rt);
                    assert!(rt.find("api-key-error").is_none());
                    assert_eq!(rt.presented_focus_key(), Some(select.as_str()));
                    assert!(rt.state.field(key).is_empty());
                }
            }
        }
    }

    #[test]
    fn inline_key_form_only_uses_space_for_visible_children() {
        const KEY: &str = "MISTRAL_API_KEY";
        for mode in ["light", "dark"] {
            for reduce in [true, false] {
                let mut rt = crate::app()
                    .init(move || {
                        let mut s = State::default();
                        preview(&mut s, "accounts");
                        s.docs.get_mut("settings").unwrap()["appearance"]["mode"] = json!(mode);
                        s
                    })
                    .headless_runtime((720., 510.), rune::Env::default());
                rt.set_system_reduced_motion(reduce);
                rt.frame(0.);
                rt.click("select-MISTRAL_API_KEY");
                rt.settle_all();
                let field = rt.presented(KEY).unwrap().0;
                let form = rt.presented("key-form-MISTRAL_API_KEY").unwrap().0;
                let save = rt.presented("save-MISTRAL_API_KEY").unwrap().0;
                assert_eq!(
                    form[3], 44.,
                    "32pt row plus 12pt bottom inset, no phantom gaps"
                );
                assert_eq!(rt.presented_focus_key(), Some(KEY));
                rt.paste("synthetic-invalid-key");
                rt.frame(0.);
                rt.update(|s, _| {
                    s.settings_errors
                        .insert(KEY.into(), "Invalid key. ".repeat(16));
                });
                rt.frame(0.);
                rt.settle_all();
                assert_eq!(rt.presented(KEY).unwrap().0, field);
                assert_eq!(rt.presented("save-MISTRAL_API_KEY").unwrap().0, save);
                let error = rt
                    .elements()
                    .into_iter()
                    .find(|part| part.key.as_deref() == Some("api-key-error"))
                    .unwrap();
                assert!((error.rect[0] + error.inset[0] - field[0]).abs() < 1.);
                assert!(error.rect[1] >= field[1] + field[3]);
                assert!(error.rect[0] + error.rect[2] <= form[0] + form[2] + 1.);
                rt.update(|s, _| {
                    s.docs.get_mut("settings").unwrap()["appearance"]["mode"] =
                        json!(if mode == "light" { "dark" } else { "light" });
                });
                rt.frame(0.);
                assert_eq!(rt.presented(KEY).unwrap().0, field);
                assert!(rt.find("api-key-error").is_some());
                assert!(rt.duplicate_keys().is_empty());
                rt.update(|s, _| {
                    s.busy = true;
                    s.settings_pending.insert(KEY.into());
                });
                rt.frame(0.);
                assert!(rt.find("api-key-error").is_none());
                assert!(rt.find("api-key-pending").is_some());
                assert_eq!(rt.presented(KEY).unwrap().0, field);
                rt.update(|s, tx| {
                    s.busy = false;
                    s.settings_pending.remove(KEY);
                    restore_key_error_focus(s, tx, Some(KEY));
                });
                rt.frame(0.);
                assert!(rt.find("api-key-pending").is_none());
                assert!(rt.find("api-key-error").is_some());
                rt.key(rune::KeyEvent {
                    key: rune::Key::Escape,
                    mods: Default::default(),
                });
                rt.frame(0.);
                assert!(rt.find("key-form-MISTRAL_API_KEY").is_none());
                assert_eq!(rt.presented_focus_key(), Some("select-MISTRAL_API_KEY"));
                assert!(rt.state.field(KEY).is_empty());
            }
        }
    }

    #[test]
    fn key_removal_confirmation_is_discarded_when_the_editor_changes() {
        for size in [(720., 510.), (1120., 780.)] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview(&mut s, "accounts");
                    s
                })
                .headless_runtime(size, rune::Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.);
            rt.click("select-OPENAI_API_KEY");
            rt.click("remove-OPENAI_API_KEY");
            assert!(rt.find("confirm-remove-OPENAI_API_KEY").is_some());
            rt.click("select-MISTRAL_API_KEY");
            assert!(rt.find("save-MISTRAL_API_KEY").is_some());
            assert!(rt.find("confirm-remove-OPENAI_API_KEY").is_none());
            assert!(!rt.state.flags.contains(CONFIRM_REMOVE_KEY));
            rt.click("select-OPENAI_API_KEY");
            assert!(rt.find("confirm-remove-OPENAI_API_KEY").is_none());
        }
    }

    #[test]
    fn account_identity_status_shares_the_row_and_never_claims_stale_connection() {
        for size in [(720., 510.), (1120., 780.)] {
            for mode in ["light", "dark"] {
                let mut rt = crate::app()
                    .init(move || {
                        let mut s = State::default();
                        preview(&mut s, "accounts");
                        s.docs.get_mut("settings").unwrap()["appearance"]["mode"] = json!(mode);
                        s.docs.get_mut("onboarding").unwrap()["chatgpt"] =
                            json!({"status":"connected","connected":false});
                        s
                    })
                    .headless_runtime(size, rune::Env::default());
                rt.set_system_reduced_motion(true);
                rt.frame(0.);
                assert!(rt.find("account-sign-out").is_some());
                let text = |rt: &rune::Runtime<State>, text: &str| {
                    rt.elements()
                        .iter()
                        .any(|el| el.text.as_deref() == Some(text))
                };
                assert!(text(&rt, "Connection unavailable"));
                assert!(!text(&rt, "Connected"));
                let mark = rt.presented("chatgpt-account-mark").unwrap().0;
                let status = rt.presented("account-status-connected").unwrap().0;
                let action = rt.presented("account-connect").unwrap().0;
                assert!((mark[0] + mark[2] + 12.0 - status[0]).abs() < 1.);
                assert!(status[0] + status[2] <= action[0] - 7.);
                assert!((mark[1] + mark[3] * 0.5 - (status[1] + status[3] * 0.5)).abs() < 1.);
                rt.update(|s, _| {
                    s.docs.get_mut("onboarding").unwrap()["chatgpt"] =
                        json!({"status":"error","retry_available":true,"error":""});
                });
                rt.frame(0.);
                assert!(text(&rt, "Couldn’t connect to ChatGPT."));
                rt.update(|s, _| {
                    s.flags.insert("account-connect-pending".into());
                    s.settings_pending.insert("chatgpt".into());
                    s.busy = true;
                });
                rt.frame(0.);
                assert!(text(&rt, "Connecting your models…"));
                assert!(!text(&rt, "Couldn’t connect to ChatGPT."));
                rt.update(|s, _| {
                    s.flags.remove("account-connect-pending");
                    s.settings_pending.remove("chatgpt");
                    s.busy = false;
                    let detail = "oauth.example.test/authorization/session/".repeat(8);
                    s.docs.get_mut("onboarding").unwrap()["chatgpt"] =
                        json!({"status":"error","error":detail});
                });
                rt.frame(0.);
                let status = rt.presented("account-status-error").unwrap().0;
                let action = rt.presented("account-connect").unwrap().0;
                assert!(status[0] + status[2] <= action[0] - 7.);
                assert!(status[3] > 16., "long unbroken failure should wrap");
                assert!((action[2] - 32.).abs() < 0.5 && (action[3] - 32.).abs() < 0.5);
                assert!(rt.duplicate_keys().is_empty());
            }
        }
    }

    #[test]
    fn duplicate_account_error_is_shown_once_without_hiding_distinct_advice() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview(&mut s, "accounts");
                s.docs.get_mut("onboarding").unwrap()["chatgpt"] = json!({
                    "status":"error","error":"Authorization failed."
                });
                s.settings_errors
                    .insert("chatgpt".into(), "Authorization failed.".into());
                s
            })
            .headless_runtime((720.0, 510.0), rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        assert_eq!(
            rt.elements()
                .iter()
                .filter(|part| part.text.as_deref() == Some("Authorization failed."))
                .count(),
            1
        );
        rt.update(|s, _| {
            s.settings_errors
                .insert("chatgpt".into(), "Try the sign-in page again.".into());
        });
        rt.frame(0.0);
        assert!(
            rt.elements()
                .iter()
                .any(|part| part.text.as_deref() == Some("Try the sign-in page again."))
        );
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
            s.settings_errors.insert(
                "COMPOSIO_API_KEY".into(),
                "Use a Composio project API key.".into(),
            );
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
        rt.click("Cancel");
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
