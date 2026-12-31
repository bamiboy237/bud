#![forbid(unsafe_code)]

mod actions;
mod api;
mod artifacts;
mod backdrop;
mod cards;
mod chat;
mod components;
mod computer_flow;
mod decisions;
mod file_flow;
mod gallery;
mod home;
mod icon_gallery;
mod icon_motion;
#[cfg(debug_assertions)]
mod motion_demo;
mod motion_hold;
#[cfg(test)]
mod motion_qa;
#[cfg(test)]
mod offline;
mod onboarding;
mod questions;
mod review_motion;
mod routines;
mod schema;
mod settings;
mod state;
mod theme;
mod tool_connections;
mod tool_logos;
#[cfg(debug_assertions)]
mod ui_audit;

use std::path::Path;

use rune::render::{cpu_boot, write_png};
use rune::{App, AppSpec, Cx, El, Env, Key, KeyEvent, Runtime, ScrollSpec, TextEdit, Tx, col, row};
#[cfg(test)]
use state::string;
use state::{Page, State};
use theme::{
    BODY, ICON_CLOCK, ICON_SLIDERS, META, TITLE, Theme, button, icon_button, label, space,
};

const HOME: &str = "M3.5 9.25L10 3.75L16.5 9.25V15.25C16.5 16.08 15.83 16.75 15 16.75H5C4.17 16.75 3.5 16.08 3.5 15.25V9.25Z M8.25 16.75V11.75H11.75V16.75";
const CHAT: &str = "M16.9 9.3a6.9 6.9 0 0 1-7 6.6c-.9 0-1.8-.2-2.6-.5L3 16.7l1.2-3.6A6.7 6.7 0 0 1 3 9.3a7 7 0 0 1 13.9 0Z";
const BROWSER: &str = "M4 4.5h12v11H4z M4 8h12 M6.6 6.2h.1";
const ROUTINES: &str = ICON_CLOCK;
const SETTINGS: &str = ICON_SLIDERS;

fn rail_clip(page: Page) -> Option<(&'static str, &'static str)> {
    match page {
        Page::Home => Some(("Home", "house")),
        Page::Chat => Some(("Chat", "message-square")),
        Page::Routines => Some(("Routines", "bell")),
        Page::Settings => Some(("Settings", "sliders-horizontal")),
        Page::Browser | Page::Gallery => None,
    }
}

pub(crate) fn cue_rail_motion(s: &mut State, tx: &mut Tx, page: Page) {
    if let Some((title, clip)) = rail_clip(page) {
        settings::cue(s, tx, title, clip);
    }
}

fn nav_icon(
    s: &State,
    t: Theme,
    title: &str,
    glyph: &str,
    page: Page,
    increased_contrast: bool,
) -> El {
    let active = s.page == page && (page != Page::Chat || !s.in_activity());
    let mut control = if page == Page::Settings {
        settings::icon_control(s, t, title, title, "sliders-horizontal", glyph)
            .size(36.0, 36.0)
            .radius(8.0)
            .a11y_selected(active)
            .fill(if active {
                t.fill
            } else {
                rune::Color::TRANSPARENT
            })
    } else {
        let color = if active { t.ink } else { t.rail_icon };
        let mark = if let Some((key, clip)) = rail_clip(page) {
            let icon = crate::icon_motion::lookup(clip).expect("catalog rail icon");
            if !t.reduced_motion && settings::motion_active(s, key, clip) {
                icon.play(
                    t.icon.md,
                    color,
                    rune::AnimPlayback::play()
                        .once()
                        .speed(icon.period_ms as f32 / 180.0)
                        .restart(s.settings_motion[key].token),
                )
                .key("rail-motion")
            } else {
                icon.still(t.icon.md, color).key("rail-static")
            }
        } else {
            theme::icon(glyph, color)
        };
        icon_button(title, mark, t, active)
    }
    .press_on_return()
    // The selected route is a no-op; its pointer press must not blur a field
    // (including a secure key or private takeover input) either.
    .preserve_focus_on_press(
        s.page == page && (page == Page::Settings || page == Page::Browser && !s.onboarding_open),
    )
    .on_press(move |s: &mut State, tx: &mut Tx| {
        // Reselecting Browser or Settings is not Refresh or Back. Keep
        // unsent fields and the current surface until an explicit departure.
        if s.page == page && (page == Page::Settings || page == Page::Browser && !s.onboarding_open)
        {
            return;
        }
        if matches!(page, Page::Home | Page::Chat) && s.in_activity() {
            s.open_primary_page_from_rail(page);
            return;
        }
        let moved = s.page != page;
        let private_boundary = s.page == Page::Browser || page == Page::Browser;
        navigate_ui(s, tx, page);
        if moved && s.page == page && !private_boundary {
            cue_rail_motion(s, tx, page);
        }
    });
    // Increase Contrast deliberately flattens inactive/active glyph ink.
    // Retain a visible selected cue without changing the normal rail style.
    if increased_contrast && active {
        control = control.border(1.0, t.ink);
    }
    if page == Page::Routines {
        // An authoritative empty collection means no reviews. Home's summary
        // is a fallback only until the routine inventory has been hydrated.
        let n = if let Some(list) = s.doc("routines")["routines"].as_array() {
            list.iter().filter(|r| routines::needs_review(r)).count() as u64
        } else {
            s.doc("home")["routines_badge"].as_u64().unwrap_or(0)
        };
        if n > 0 {
            let status = format!(
                "Routines · {n} {}",
                if n == 1 {
                    "needs review"
                } else {
                    "need review"
                }
            );
            control = control.help(&status).label(status).child(
                rune::el()
                    .key("pending-routines")
                    .size(7.0, 7.0)
                    .absolute(26.0, 4.0)
                    .radius(4.0)
                    .fill(t.rose)
                    .border(1.0, t.rose_bg),
            );
        }
    }
    control
}

fn navigate_ui(s: &mut State, tx: &mut Tx, page: Page) {
    if matches!(page, Page::Home | Page::Chat) && s.in_activity() {
        s.open_primary_page(page);
        return;
    }
    let private_boundary = s.page == Page::Browser || page == Page::Browser;
    let moved = s.page != page || s.onboarding_open;
    s.navigate(page);
    if page == Page::Settings {
        s.settings_motion.remove("Settings");
    }
    if private_boundary {
        tx.instant();
    } else if moved {
        tx.animated();
    }
}

fn sidebar(s: &State, t: Theme, increased_contrast: bool) -> El {
    let show_browser = state::browser_active(s.doc("browser/view")) || s.page == Page::Browser;
    review_motion::surface(
        col()
            .key("sidebar")
            .w(52.0)
            .h_full()
            .shrink_by(0.0)
            .py(9.0)
            .gap(4.0)
            .items_center()
            .fill(t.rail)
            .child(nav_icon(s, t, "Home", HOME, Page::Home, increased_contrast))
            .child(nav_icon(s, t, "Chat", CHAT, Page::Chat, increased_contrast))
            .child(nav_icon(
                s,
                t,
                "Routines",
                ROUTINES,
                Page::Routines,
                increased_contrast,
            ))
            .child(if show_browser {
                nav_icon(s, t, "Browser", BROWSER, Page::Browser, increased_contrast)
            } else {
                rune::el().key("browser-route-space")
            })
            .child(space().key("sidebar-spacer"))
            .child(nav_icon(
                s,
                t,
                "Settings",
                SETTINGS,
                Page::Settings,
                increased_contrast,
            )),
        t,
    )
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let appearance = &s.doc("settings")["appearance"];
    let theme = Theme::new(appearance, cx.system_dark()).compact_workspace();
    let mut t = theme.accessibility(
        cx.system_reduced_motion(),
        cx.system_reduced_transparency(),
        cx.system_increased_contrast(),
    );
    let (width, height) = cx.window_size();
    t.short_viewport = height < 600.0;
    let page = if s.session.is_empty() {
        col()
            .key("connection")
            .grow(1.0)
            .center()
            .gap(16.0)
            .child(label("bud", TITLE, t.ink))
            .child(if s.starting {
                label("Connecting to Bud…", BODY, t.secondary)
            } else {
                button("Connect", t, true).on_press(State::connect)
            })
    } else if s.needs_onboarding || s.onboarding_open {
        onboarding::view(s, t, height).key("onboarding-page")
    } else {
        match s.page {
            Page::Home => home::view(s, t, width < 840.0).key("home-page"),
            Page::Chat => chat::view(s, t, width, height).key("chat-page"),
            Page::Routines => routines::view(s, t).key("routines-page"),
            Page::Settings => settings::view(s, t).key("settings-page"),
            Page::Browser => computer_flow::view(s, t, cx).key("browser-page"),
            Page::Gallery => gallery::view(s, t, width).key("gallery-page"),
        }
    };
    let mut panel = col()
        .key("workspace")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .my(8.0)
        .mr(8.0)
        .fill(t.canvas)
        .border(1.0, t.canvas_border)
        .radius(12.0)
        .clip_rounded(12.0)
        .items_center()
        .children(if t.solid {
            None
        } else {
            backdrop::surface(appearance["backdrop"].as_str().unwrap_or("plain"), t, false)
                .map(|el| el.key("workspace-backdrop"))
        })
        // A route change is an immediate content boundary. Never retain the
        // outgoing page's private pixels; motion belongs to the selected rail
        // icon and to transitions within the current page.
        .child(
            page.transition(rune::Transition::none())
                .transition_motion(rune::Anim::INSTANT, rune::Anim::INSTANT),
        );
    panel = review_motion::surface(panel, t);
    if !chat::has_primary_composer(s) {
        if let Some((_, accepted)) = &s.approval_in_flight {
            panel = panel.child(
                row()
                    .key("approval-status")
                    .w_full()
                    .px(18.0)
                    .py(6.0)
                    .child(
                        label(
                            if *accepted {
                                "Approval received. Waiting for the result…"
                            } else {
                                "Submitting approval…"
                            },
                            META,
                            t.secondary,
                        )
                        .role("status")
                        .w_full()
                        .wrap_anywhere(),
                    ),
            );
        }
        if let Some(error) = &s.error
            && !s.needs_onboarding
            && !matches!(&s.setup_step, onboarding::SetupStep::Key(_))
        {
            panel = panel.child(
                row()
                    .key("error")
                    .w_full()
                    .px(18.0)
                    .py(9.0)
                    .items_center()
                    .gap(12.0)
                    .fill(t.card)
                    .border_sides([1.0, 0.0, 0.0, 0.0], t.rule)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .max_h(88.0)
                            .scroll(ScrollSpec::default())
                            .child(theme::paragraph(error, t.error).role("alert")),
                    )
                    .child(
                        theme::catalog_ghost_icon("Dismiss", "Dismiss error", "x", t)
                            .press_on_return()
                            .on_press(|s: &mut State| s.error = None),
                    ),
            );
        }
    }
    let mut app = row().w_full().h_full().fill(t.rail);
    app = if !s.session.is_empty() && !s.needs_onboarding && !artifacts::is_open(s) {
        app.child(sidebar(s, t, cx.system_increased_contrast()))
    } else {
        app.pl(8.0)
    };
    app = app.child(panel);
    if s.snooze_target.is_some() {
        return app.child(home::snooze_menu(t));
    }
    app
}

// Feedback inside the primary Chat dock keeps its input anchored to the
// bottom edge. Activity and other workspaces retain the shell's existing
// feedback location rather than losing an error on a page without a composer.
pub(crate) fn chat_shell_feedback(s: &State, t: Theme) -> Vec<El> {
    let mut rows = Vec::new();
    if let Some((_, accepted)) = &s.approval_in_flight {
        rows.push(
            label(
                if *accepted {
                    "Waiting for the result…"
                } else {
                    "Submitting approval…"
                },
                META,
                t.secondary,
            )
            .key("approval-status")
            .role("status")
            .w_full()
            .wrap_anywhere(),
        );
    }
    if let Some(error) = &s.error
        && !s.needs_onboarding
        && !matches!(&s.setup_step, onboarding::SetupStep::Key(_))
    {
        rows.push(
            row()
                .key("error")
                .w_full()
                .items_center()
                .gap(4.0)
                .child(
                    label(error, META, t.error)
                        .role("alert")
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere()
                        .max_lines(3)
                        .help(error.clone()),
                )
                .child(
                    theme::catalog_ghost_icon("Dismiss", "Dismiss error", "x", t)
                        .press_on_return()
                        .on_press(|s: &mut State| s.error = None),
                ),
        );
    }
    rows
}

fn scroll(body: El) -> El {
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .shrink()
        .items_center()
        .scroll(ScrollSpec::default())
        .child(body.pb(36.0))
}

fn scroll_workspace(body: El) -> El {
    scroll(theme::workspace_frame().child(body))
}

fn handle_global_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if s.session.is_empty() || s.needs_onboarding {
        return false;
    }
    if s.snooze_target.is_some() {
        return false;
    }
    if event.key == Key::Escape && artifacts::back(s) {
        tx.instant();
        return true;
    }
    false
}

fn spec() -> AppSpec<State> {
    AppSpec {
        poll: Some(|s, now, tx| {
            let composer = chat::poll_send_motion(s, now);
            let copied = s.poll_copied(now);
            let before = s.settings_motion.len();
            s.settings_motion.retain(|_, cue| cue.until > now);
            let settings = before != s.settings_motion.len();
            home::poll(s, now, tx) || composer || settings || copied
        }),
        min_size: Some((720.0, 510.0)),
        fonts: &[
            include_bytes!("../assets/fonts/InstrumentSans.ttf"),
            include_bytes!("../assets/fonts/OpenMono-Regular.ttf"),
            include_bytes!("../assets/fonts/InstrumentSans-Italic.ttf"),
            include_bytes!("../assets/fonts/InterVariable.ttf"),
        ],
        families: ("Instrument Sans", "OpenMono"),
        scenes: &[
            ("home", home::preview),
            ("home_refined_v3", home::preview),
            ("home-dark", home::preview_dark),
            ("chat", chat::preview),
            ("chat-empty", chat::preview_empty),
            ("chat_refined_v3", chat::preview),
            ("chat_activity_expanded_v2", chat::preview_activity_expanded),
            ("review-working", |s| chat::preview_review(s, "working")),
            ("review-evidence", |s| chat::preview_review(s, "evidence")),
            ("review-awaiting-approval", |s| {
                chat::preview_review(s, "awaiting-approval")
            }),
            ("review-executing", |s| chat::preview_review(s, "executing")),
            ("review-receipt", |s| chat::preview_review(s, "receipt")),
            ("working_v2", file_flow::preview_working),
            ("work-activity", file_flow::preview_work_activity),
            ("completed_v2", file_flow::preview_completed),
            ("interrupted_v2", file_flow::preview_interrupted),
            ("needs_attention_v2", file_flow::preview_needs_attention),
            ("single_choice_v2", questions::preview_single_choice),
            ("multiple_choice_v2", questions::preview_multiple_choice),
            (
                "contextual_clarification_v2",
                questions::preview_contextual_clarification,
            ),
            ("custom_answer_v2", questions::preview_custom_answer),
            ("send_approval_v2", decisions::preview_photo_review),
            ("sent_confirmation", decisions::preview_no_photo_receipt),
            ("action_cancelled", decisions::preview_photo_cancelled),
            ("file_changes_v2", file_flow::preview_file_changes),
            (
                "file_changes_confirmed",
                file_flow::preview_file_changes_confirmed,
            ),
            (
                "destructive_action_v2",
                file_flow::preview_destructive_action,
            ),
            (
                "destructive_action_completed",
                file_flow::preview_destructive_action_completed,
            ),
            ("application_access", decisions::preview_application_access),
            (
                "application_access_granted_v2",
                decisions::preview_application_access_granted,
            ),
            ("calendar_event_added", decisions::preview_event_added),
            (
                "permission_declined_v2",
                decisions::preview_permission_declined,
            ),
            ("artifact_preview_v2", artifacts::preview_artifact),
            ("shopping_guide_v2", artifacts::preview_shopping_guide),
            (
                "product_comparison_v2",
                artifacts::preview_product_comparison,
            ),
            (
                "artifact_follow_up_v2",
                artifacts::preview_artifact_follow_up,
            ),
            ("mac_access_v2", computer_flow::preview_mac_access),
            (
                "computer_use_preview_v2",
                computer_flow::preview_computer_use,
            ),
            (
                "active_desktop_control_v2",
                computer_flow::preview_active_desktop_control,
            ),
            ("user_takeover_v2", computer_flow::preview_user_takeover),
            (
                "presentation_ready_v2",
                computer_flow::preview_presentation_ready,
            ),
            ("chat-dark", |s| {
                chat::preview(s);
                s.docs.get_mut("settings").unwrap()["appearance"]["mode"] =
                    serde_json::json!("dark");
            }),
            ("chat-code", chat::preview_code),
            #[cfg(debug_assertions)]
            ("chat-composer-busy", |s| {
                chat::preview_composer_state(s, "busy")
            }),
            #[cfg(debug_assertions)]
            ("chat-composer-failure", |s| {
                chat::preview_composer_state(s, "failure")
            }),
            ("chat-global-approval", |s| {
                chat::preview_review(s, "awaiting-approval");
                s.draft = TextEdit::new("Keep this follow-up.");
                s.approval_in_flight = Some(("fixture-send".into(), false));
            }),
            ("chat-global-error", |s| {
                chat::preview_review(s, "awaiting-approval");
                s.draft = TextEdit::new("Keep this follow-up.");
                s.error = Some("Couldn’t complete the approval. Please try again.".into());
            }),
            #[cfg(debug_assertions)]
            ("chat-composer-queue", |s| {
                chat::preview_composer_state(s, "queue")
            }),
            #[cfg(debug_assertions)]
            ("chat-composer-long-error", |s| {
                chat::preview_composer_state(s, "long-error")
            }),
            #[cfg(debug_assertions)]
            ("chat-composer-attachment", |s| {
                chat::preview_composer_state(s, "attachment")
            }),
            ("chat-table", chat::preview_table),
            ("chat-copy-confirmed", |s| {
                chat::preview_code(s);
                s.snapshot.pending_approvals.clear();
                s.activities.clear();
                s.copied_blocks.insert(
                    "code-turn-8-1".into(),
                    state::CopyFeedback {
                        token: 1,
                        motion_until: None,
                        until: 1.5,
                    },
                );
            }),
            ("routines", routines::preview),
            ("gallery", gallery::preview_dark),
            ("gallery-icons", icon_gallery::preview),
            ("gallery-icons-light", icon_gallery::preview_light),
            ("gallery-light", gallery::preview_light),
            ("gallery-states-light", gallery::preview_states_light),
            ("gallery-states-dark", gallery::preview_states_dark),
            ("question", questions::preview),
            ("calendar", decisions::preview),
            ("guide", artifacts::preview_gallery),
            ("settings", settings::preview),
            ("gate-general-light", |s| {
                settings::gate_preview(s, "general", false)
            }),
            ("gate-general-dark", |s| {
                settings::gate_preview(s, "general", true)
            }),
            ("gate-appearance-light", |s| {
                settings::gate_preview(s, "appearance", false)
            }),
            ("gate-appearance-error", |s| {
                settings::gate_preview(s, "appearance", false);
                s.settings_errors.insert(
                    "appearance-theme".into(),
                    "Couldn’t save this setting. Try again.".into(),
                );
            }),
            ("gate-appearance-dark", |s| {
                settings::gate_preview(s, "appearance", true)
            }),
            ("gate-appearance-bayer-dark", |s| {
                settings::gate_preview(s, "appearance", true);
                s.docs.get_mut("settings").unwrap()["appearance"]["backdrop"] =
                    serde_json::json!("bayer");
            }),
            ("gate-appearance-bayer-light", |s| {
                settings::gate_preview(s, "appearance", false);
                s.docs.get_mut("settings").unwrap()["appearance"]["backdrop"] =
                    serde_json::json!("bayer");
            }),
            ("gate-accounts-light", |s| {
                settings::gate_preview(s, "accounts", false)
            }),
            ("gate-accounts-dark", |s| {
                settings::gate_preview(s, "accounts", true)
            }),
            ("gate-integrations-light", |s| {
                settings::gate_preview(s, "integrations", false)
            }),
            ("gate-integrations-dark", |s| {
                settings::gate_preview(s, "integrations", true)
            }),
            #[cfg(debug_assertions)]
            ("gate-tool-source-dark", |s| {
                tool_connections::preview_source(s, true, false, false)
            }),
            #[cfg(debug_assertions)]
            ("gate-tool-source-open-light", |s| {
                tool_connections::preview_source(s, false, true, false)
            }),
            #[cfg(debug_assertions)]
            ("gate-tool-source-confirm-dark", |s| {
                tool_connections::preview_source(s, true, true, true)
            }),
            ("settings-general", settings::preview),
            ("settings-appearance", settings::preview_appearance),
            ("settings-permissions", settings::preview_permissions),
            ("settings-memory", settings::preview_memory),
            ("onboarding", |s| onboarding::preview(s, "welcome")),
            ("onboarding-providers", |s| {
                onboarding::preview(s, "providers")
            }),
            ("onboarding-key", |s| onboarding::preview(s, "key")),
            ("onboarding-waiting", |s| onboarding::preview(s, "waiting")),
            ("onboarding-connecting", |s| {
                onboarding::preview(s, "connecting")
            }),
            ("onboarding-retry", |s| onboarding::preview(s, "retry")),
            ("onboarding-accounts", |s| {
                onboarding::preview(s, "accounts")
            }),
            ("settings-integrations", settings::preview_integrations),
            ("settings-computers", |s| {
                settings::preview(s);
                s.tab = state::Tab::Computers;
                s.docs.insert(
                    "macs",
                    serde_json::json!({"macs":[{"id":"m1","name":"Studio Mac","online":true}]}),
                );
            }),
            ("chat-active", |s| {
                chat::preview(s);
                s.snapshot.run_active = true;
                s.disclosed.insert(4);
                s.draft =
                    TextEdit::new("Include the updated checklist.\nUse the latest handoff notes.");
            }),
            ("browser", |s| {
                home::preview(s);
                s.page = Page::Browser;
                s.docs.insert("browser/view",serde_json::json!({"connected":true,"tabs":[{"id":"1","title":"Project brief","host":"northwind.example"}]}));
            }),
            ("routine-detail", |s| {
                routines::preview(s);
                routines::open(s, "daily");
            }),
            ("routine-review", |s| {
                routines::preview(s);
                routines::open(s, "weekly");
            }),
            ("routine-form", |s| {
                routines::preview(s);
                routines::start_form(s);
            }),
        ],
        ..AppSpec::new(
            if std::env::var_os("BUD_DESKTOP_PREVIEW").is_some() {
                "Bud Preview"
            } else {
                "Bud"
            },
            (1120.0, 780.0),
            State::default,
            view,
        )
    }
}

fn app() -> App<State> {
    App::new(spec())
        .on_focus(motion_hold::focus)
        .transparent(true)
        .tab_visits_controls(true)
        .font_smoothing(rune::FontSmoothing::Off)
}

fn cpu_frame(rt: &mut Runtime<State>, size: (u32, u32)) -> Result<Vec<u8>, String> {
    rt.set_renderer_kind(rune::RendererKind::Cpu);
    cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    paint_cpu_frame(rt, size)
}

fn paint_cpu_frame(rt: &mut Runtime<State>, size: (u32, u32)) -> Result<Vec<u8>, String> {
    let (clear, blend, fades, smoothing) = (
        rt.clear_color(),
        rt.srgb_blend(),
        rt.fade_stops(),
        rt.font_smoothing(),
    );
    let buffers = rt.paint_buffers_mut();
    cpu_boot::fill_masks(buffers.atlas, 2);
    let scene = cpu_boot::Scene::new(
        buffers.instances,
        buffers.atlas,
        buffers.images,
        size,
        clear,
    )
    .srgb_blend(blend)
    .fade_stops(fades)
    .font_smoothing(smoothing)
    .degraded(true);
    let mut pixels = vec![0; size.0 as usize * size.1 as usize * 4];
    cpu_boot::paint(
        &scene,
        &mut cpu_boot::Target::new(&mut pixels, size.0, size.1),
        2,
    )
    .map_err(|reason| format!("Rune could not paint the frame: {reason:?}"))?;
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(pixels)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    #[cfg(debug_assertions)]
    if command.as_deref() == Some(std::ffi::OsStr::new("--demo-catalog-adoption")) {
        let path = args.next().ok_or("Expected an output directory")?;
        return motion_demo::capture_catalog_adoption(Path::new(&path));
    }
    #[cfg(debug_assertions)]
    if command.as_deref() == Some(std::ffi::OsStr::new("--demo-nitpick-pass")) {
        let path = args.next().ok_or("Expected an output directory")?;
        return motion_demo::capture_nitpick_pass(Path::new(&path));
    }
    #[cfg(debug_assertions)]
    if command.as_deref() == Some(std::ffi::OsStr::new("--demo-settings-icons")) {
        let path = args.next().ok_or("Expected output directory")?;
        motion_demo::capture_settings_icons(std::path::Path::new(&path))?;
        return Ok(());
    }
    #[cfg(debug_assertions)]
    if command.as_deref() == Some(std::ffi::OsStr::new("--demo-direct-edit")) {
        let path = args
            .next()
            .ok_or("Expected output directory for --demo-direct-edit.")?;
        return motion_demo::capture_direct_edit(Path::new(&path));
    }
    #[cfg(debug_assertions)]
    if command.as_deref() == Some(std::ffi::OsStr::new("--demo-stitch")) {
        let path = args
            .next()
            .ok_or("Expected output directory for --demo-stitch.")?;
        motion_demo::capture_stitch(std::path::Path::new(&path))?;
        return Ok(());
    }
    #[cfg(debug_assertions)]
    if command.as_deref() == Some(std::ffi::OsStr::new("--demo-backdrops")) {
        let path = args
            .next()
            .ok_or("Expected output directory for --demo-backdrops.")?;
        return motion_demo::capture_backdrops(Path::new(&path));
    }
    #[cfg(debug_assertions)]
    if command.as_deref() == Some(std::ffi::OsStr::new("--demo-motion")) {
        let path = args
            .next()
            .ok_or("Expected an output directory for --demo-motion.")?;
        return motion_demo::capture(Path::new(&path));
    }
    #[cfg(debug_assertions)]
    if command.as_deref() == Some(std::ffi::OsStr::new("--demo-settings-send")) {
        let path = args
            .next()
            .ok_or("Expected a directory for --demo-settings-send.")?;
        return motion_demo::capture_settings_send(Path::new(&path));
    }
    #[cfg(debug_assertions)]
    if command.as_deref() == Some(std::ffi::OsStr::new("--demo-setup-motion")) {
        let path = args
            .next()
            .ok_or("Expected an output directory for --demo-setup-motion.")?;
        return motion_demo::capture_setup(Path::new(&path));
    }
    #[cfg(debug_assertions)]
    if command.as_deref() == Some(std::ffi::OsStr::new("--demo-icon-motion")) {
        let path = args
            .next()
            .ok_or("Expected an output directory for --demo-icon-motion.")?;
        return motion_demo::capture_icons(Path::new(&path));
    }
    #[cfg(debug_assertions)]
    if command.as_deref() == Some(std::ffi::OsStr::new("--demo-app-motion")) {
        let path = args
            .next()
            .ok_or("Expected an output directory for --demo-app-motion.")?;
        return motion_demo::capture_app(Path::new(&path));
    }
    let audit =
        cfg!(debug_assertions) && command.as_deref() == Some(std::ffi::OsStr::new("--audit-cpu"));
    if command.as_deref() == Some(std::ffi::OsStr::new("--snap-cpu")) || audit {
        let (Some(scene), Some(path)) = (args.next(), args.next()) else {
            return Err("Usage: bud-rune --snap-cpu SCENE PATH [--compact|--wide]".into());
        };
        let profile = if audit {
            Some(
                args.next()
                    .ok_or("Usage: bud-rune --audit-cpu SCENE PATH PROFILE [--compact|--wide]")?,
            )
        } else {
            None
        };
        let (w, h, scale) = match (args.next().as_deref(), args.next()) {
            (None, None) => (2240, 1560, 2.0),
            (Some(flag), None) if flag == "--compact" => (1440, 1020, 2.0),
            (Some(flag), None) if flag == "--wide" => (1440, 1024, 1.0),
            _ => return Err("Expected --compact, --wide or no additional arguments".into()),
        };
        let spec = spec();
        let (_, setup) = spec
            .scenes
            .iter()
            .find(|(name, _)| scene == *name)
            .ok_or("Unknown screenshot scene.")?;
        let mut state = State::default();
        setup(&mut state);
        #[cfg(debug_assertions)]
        if let Some(profile) = profile {
            ui_audit::apply(
                &mut state,
                profile.to_str().ok_or("Invalid audit profile.")?,
            )?;
        }
        #[cfg(not(debug_assertions))]
        let _ = profile;
        let env = Env {
            system_dark: true,
            scale,
        };
        let mut runtime = app()
            .init(move || state)
            .headless_runtime((w as f32 / scale, h as f32 / scale), env);
        let pixels = cpu_frame(&mut runtime, (w, h))?;
        write_png(Path::new(&path), w, h, &pixels)?;
        return Ok(());
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let _guard = runtime.enter();
    let app = app()
        .chrome(rune::Chrome {
            full_size_content: false,
            ..rune::Chrome::DEFAULT
        })
        .standard_menus()
        .on_key_capture(handle_global_key);
    let handle = app.handle();
    let ready = handle.clone();
    app.init(move || State::with_handle(handle))
        .on_ready(move |_| ready.update(|s, _| s.connect()))
        .try_run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_feedback_is_per_control_confirmed_and_transient() {
        let mut rt = app()
            .init(|| {
                let mut s = State::default();
                chat::preview_code(&mut s);
                s.snapshot.pending_approvals.clear();
                s.activities.clear();
                s
            })
            .headless_runtime((1120.0, 780.0), Env::default());
        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);
        rt.frame(0.0);
        rt.update(|s, tx| s.copy_text("first".into(), "Copied text".into(), tx));
        assert!(rt.state.copied_blocks.is_empty());
        rt.frame(0.0);
        assert_eq!(clipboard.content().unwrap().text(), "Copied text");
        let first_token = rt.state.copied_blocks["first"].token;
        assert!(rt.state.copied_blocks["first"].motion_until.is_some());
        rt.update(|s, tx| s.copy_text("second".into(), "Second text".into(), tx));
        rt.frame(0.0);
        assert!(rt.state.copied_blocks.contains_key("first"));
        assert!(rt.state.copied_blocks.contains_key("second"));
        rt.update(|s, tx| s.copy_text("first".into(), "Again".into(), tx));
        rt.frame(0.0);
        assert_ne!(rt.state.copied_blocks["first"].token, first_token);
        clipboard.fail_writes(Some("denied"));
        rt.update(|s, tx| s.copy_text("second".into(), "Failed".into(), tx));
        rt.frame(0.0);
        assert!(rt.state.copied_blocks.contains_key("first"));
        assert!(!rt.state.copied_blocks.contains_key("second"));
        assert!(rt.state.error.is_some());
        assert_eq!(clipboard.content().unwrap().text(), "Again");
        assert!(rt.state.poll_copied(0.25));
        assert!(rt.state.copied_blocks["first"].motion_until.is_none());
        assert!(rt.state.poll_copied(1.6));
        assert!(rt.state.copied_blocks.is_empty());
    }

    #[test]
    fn rail_motion_only_cues_confirmed_navigation() {
        let mut rt = app()
            .init(|| {
                let mut s = State::default();
                home::preview(&mut s);
                s
            })
            .headless_runtime((1120.0, 780.0), Env::default());
        rt.frame(0.0);
        rt.click("Home");
        assert!(!rt.state.settings_motion.contains_key("Home"));
        rt.click("Chat");
        assert!(rt.state.page == Page::Chat);
        assert_eq!(rt.state.settings_motion["Chat"].clip, "message-square");
        let token = rt.state.settings_motion_token;
        rt.click("Chat");
        assert_eq!(rt.state.settings_motion_token, token);
    }

    #[test]
    fn reselecting_browser_keeps_takeover_draft_but_departure_clears_it() {
        for reduced in [false, true] {
            for viewport in [(720.0, 510.0), (1120.0, 780.0)] {
                let mut rt = app()
                    .init(|| {
                        let mut s = State::default();
                        computer_flow::preview_user_takeover(&mut s);
                        s.fields.insert(
                            "browser-address".into(),
                            TextEdit::new("https://example.com/unfinished"),
                        );
                        s.fields.insert(
                            "browser-input".into(),
                            TextEdit::new("Synthetic unsent input"),
                        );
                        s
                    })
                    .headless_runtime(viewport, Env::default());
                rt.set_system_reduced_motion(reduced);
                rt.frame(0.0);
                assert!(rt.presented("browser-preview").is_some());
                let preview = rt.presented("browser-preview").unwrap().0;
                rt.update(|_, tx| tx.focus("browser-address", true));
                rt.frame(0.0);
                assert_eq!(rt.presented_focus_key(), Some("browser-address"));
                for _ in 0..4 {
                    rt.click("Browser");
                    rt.frame(0.016);
                    assert!(rt.state.page == Page::Browser);
                    assert_eq!(
                        rt.state.field("browser-address"),
                        "https://example.com/unfinished"
                    );
                    assert_eq!(rt.state.field("browser-input"), "Synthetic unsent input");
                    assert_eq!(rt.presented_focus_key(), Some("browser-address"));
                    assert_eq!(rt.presented("browser-preview").unwrap().0, preview);
                    assert!(rt.find("Resume").is_some());
                }
                rt.click("Chat");
                rt.frame(0.016);
                assert!(rt.state.field("browser-address").is_empty());
                assert!(rt.state.field("browser-input").is_empty());
                assert!(rt.presented("browser-preview").is_none());
                rt.click("Browser");
                rt.frame(0.016);
                assert!(rt.presented("browser-preview").is_none());
            }
        }
    }

    #[test]
    fn reselecting_settings_keeps_account_editor_until_explicit_departure() {
        for viewport in [(720.0, 510.0), (1120.0, 780.0)] {
            let mut rt = app()
                .init(|| {
                    let mut s = State::default();
                    settings::gate_preview(&mut s, "accounts", false);
                    s
                })
                .headless_runtime(viewport, Env::default());
            rt.frame(0.0);
            let key = "MISTRAL_API_KEY";
            let original = rt.state.field(key).to_owned();
            assert!(!original.is_empty());
            assert!(rt.find(key).is_some());
            let error = rt.state.settings_errors[key].clone();
            rt.click(key);
            assert_eq!(rt.presented_focus_key(), Some(key));
            for _ in 0..3 {
                rt.click("Settings");
                rt.frame(0.016);
                assert!(rt.state.onboarding_open);
                assert_eq!(rt.state.field(key), original);
                assert_eq!(rt.state.settings_errors[key], error);
                assert!(rt.find(key).is_some());
                assert_eq!(rt.presented_focus_key(), Some(key));
            }
            // The selected rail never stole the secure editor's keyboard focus.
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Default::default(),
            });
            rt.frame(0.016);
            assert!(rt.state.field(key).is_empty());
            assert!(rt.find(key).is_none());
            // Restore the fixture to check the independent explicit Back path.
            rt.update(|s, _| settings::gate_preview(s, "accounts", false));
            rt.frame(0.016);
            // Explicit Back still discards the secure input and returns to the host page.
            rt.click("account-access-done");
            rt.frame(0.016);
            assert!(!rt.state.onboarding_open);
            assert!(rt.state.field(key).is_empty());
            assert!(rt.find(key).is_none());
            // Restore the fixture, then actually leave by another route.
            rt.update(|s, _| settings::gate_preview(s, "accounts", false));
            rt.frame(0.016);
            assert!(rt.find(key).is_some());
            rt.click("Chat");
            rt.frame(0.016);
            assert!(!rt.state.onboarding_open);
            assert!(rt.state.field(key).is_empty());
            rt.click("Settings");
            rt.frame(0.016);
            assert!(rt.find(key).is_none());
        }
    }

    #[test]
    fn shell_feedback_announces_status_and_error_on_every_primary_route() {
        use rune::accesskit::{Live, Role};
        for viewport in [(720.0, 510.0), (1120.0, 780.0)] {
            for (page, name) in [
                (Page::Home, "Home"),
                (Page::Chat, "Chat"),
                (Page::Routines, "Routines"),
                (Page::Settings, "Settings"),
            ] {
                let mut rt = app()
                    .init(move || {
                        let mut s = State::default();
                        home::preview(&mut s);
                        s.page = page;
                        s.approval_in_flight = Some(("fixture".into(), false));
                        s
                    })
                    .headless_runtime(viewport, Env::default());
                rt.frame(0.0);
                let count = rt
                    .accessibility_tree()
                    .nodes
                    .iter()
                    .filter(|(_, node)| {
                        node.role() == Role::Status
                            && node.live() == Some(Live::Polite)
                            && node.label() == Some("Submitting approval…")
                    })
                    .count();
                assert_eq!(count, 1, "{name} should announce approval exactly once");
                rt.update(|s, _| {
                    s.approval_in_flight = None;
                    s.error = Some("Synthetic approval failure.".into());
                });
                rt.frame(0.0);
                let count = rt
                    .accessibility_tree()
                    .nodes
                    .iter()
                    .filter(|(_, node)| {
                        node.role() == Role::Alert
                            && node.live() == Some(Live::Assertive)
                            && node.label() == Some("Synthetic approval failure.")
                    })
                    .count();
                assert_eq!(count, 1, "{name} should announce failure exactly once");
                assert!(rt.find("Dismiss").is_some());
            }
        }
    }

    #[test]
    fn increased_contrast_restores_selected_rail_outline_without_moving_controls() {
        for mode in ["light", "dark"] {
            let mut rt = app()
                .init(move || {
                    let mut s = State::default();
                    home::preview(&mut s);
                    s.docs.get_mut("settings").unwrap()["appearance"]["mode"] =
                        serde_json::json!(mode);
                    s
                })
                .headless_runtime((720.0, 510.0), Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            let geometry =
                ["Home", "Chat", "Routines", "Settings"].map(|key| rt.presented(key).unwrap().0);
            rt.set_system_increased_contrast(true);
            rt.frame(0.0);
            let pixels = cpu_frame(&mut rt, (720, 510)).unwrap();
            let pixel = |x: usize, y: usize| &pixels[(y * 720 + x) * 4..][..3];
            // Sample matching edge positions on selected and unselected 36pt controls.
            let selected = pixel(26, 9);
            let unselected = pixel(26, 49);
            let contrast = selected
                .iter()
                .zip(unselected)
                .map(|(a, b)| i16::from(*a).abs_diff(i16::from(*b)) as u32)
                .sum::<u32>();
            assert!(
                contrast > 150,
                "Selected rail outline is not distinct: {selected:?} vs {unselected:?}"
            );
            assert_eq!(
                ["Home", "Chat", "Routines", "Settings"].map(|key| rt.presented(key).unwrap().0),
                geometry
            );
        }
    }

    #[test]
    fn routine_rail_badge_uses_loaded_inventory_even_when_empty() {
        let mut rt = app()
            .init(|| {
                let mut s = State::default();
                routines::preview(&mut s);
                s
            })
            .headless_runtime((720.0, 510.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        assert!(rt.find("pending-routines").is_some());
        let rail = rt.presented("Routines").unwrap().0;
        rt.update(|s, _| {
            s.docs
                .insert("routines", serde_json::json!({"routines":[]}));
        });
        rt.frame(0.0);
        assert!(rt.find("pending-routines").is_none());
        assert_eq!(rt.presented("Routines").unwrap().0, rail);
        rt.update(|s, _| {
            s.docs.remove("routines");
        });
        rt.frame(0.0);
        assert!(
            rt.find("pending-routines").is_some(),
            "retain the summary fallback before hydration"
        );
        assert_eq!(rt.presented("Routines").unwrap().0, rail);
    }

    #[test]
    fn studio_stitch_palettes_keep_chat_and_routines_roles_distinct() {
        let light = Theme::new(&serde_json::json!({"theme":"studio","mode":"light"}), false);
        for (actual, expected) in [
            (light.rail, "#f1eee4ff"),
            (light.canvas, "#fefcfaff"),
            (light.card, "#ffffffff"),
            (light.ink, "#393831ff"),
            (light.secondary, "#66645cff"),
            (light.selected, "#e5e3d2ff"),
            (light.tint_header, "#f7f3ebff"),
            (light.primary, "#5f5f52ff"),
            (light.on_primary, "#faf8e7ff"),
            (light.user_bubble, "#ece8ddff"),
            (light.floating, "#ffffffff"),
            (light.send_idle, "#f7f3ebff"),
            (light.good, "#4e6a52ff"),
            (light.switch_off, "#bcb9afff"),
        ] {
            assert_eq!(actual.hex(), expected);
        }
        let dark = Theme::new(&serde_json::json!({"theme":"studio","mode":"dark"}), false);
        for (foreground, background) in [
            (dark.ink, dark.user_bubble),
            (dark.on_primary, dark.primary),
        ] {
            let (fg, bg) = (foreground.luminance(), background.luminance());
            assert!((fg.max(bg) + 0.05) / (fg.min(bg) + 0.05) >= 4.5);
        }
    }

    #[test]
    fn onboarding_key_entry_can_go_back_and_does_not_expose_typed_text() {
        let mut rt = app()
            .init(|| {
                let mut s = State::default();
                onboarding::preview(&mut s, "welcome");
                s
            })
            .headless_runtime((720.0, 510.0), Env::default());
        rt.frame(0.0);
        rt.click("Use an API key");
        assert!(rt.find("choose-OPENAI_API_KEY").is_some());
        rt.click("choose-OPENAI_API_KEY");
        assert!(rt.find("OPENAI_API_KEY").is_some());
        rt.key(rune::KeyEvent {
            key: rune::Key::Text("private-fake-key".into()),
            mods: Default::default(),
        });
        rt.frame(0.0);
        assert_eq!(rt.state.field("OPENAI_API_KEY"), "private-fake-key");
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some("OpenAI API key"))
        );
        assert!(!format!("{tree:?}").contains("private-fake-key"));
        rt.click("Back");
        assert!(rt.find("choose-OPENAI_API_KEY").is_some());
        assert!(rt.state.field("OPENAI_API_KEY").is_empty());
        rt.click("Back");
        assert!(rt.find("Continue with ChatGPT").is_some());
    }

    #[test]
    fn chat_renders_a_warm_user_bubble_and_preserves_read_activity_details() {
        let mut state = State::default();
        chat::preview_activity_expanded(&mut state);
        let mut rt = app()
            .init(move || state)
            .headless_runtime((1440.0, 1024.0), Env::default());
        let pixels = cpu_frame(&mut rt, (1440, 1024)).unwrap();
        let ([x, y, _, h], _) = rt.presented("turn-2/user-bubble").unwrap();
        let start = ((y + h / 2.0) as usize * 1440 + x as usize + 5) * 4;
        let rgb = &pixels[start..start + 3];
        assert!(
            rgb.iter()
                .zip([0xEC, 0xE8, 0xDD])
                .all(|(&actual, expected)| actual.abs_diff(expected) <= 2),
            "sampled bubble RGB {rgb:?}"
        );
        assert!(
            rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| { node.label() == Some("Checked 2 files and read 1 email") })
        );
        for key in [
            "activity-source-4-0",
            "activity-source-4-1",
            "activity-source-4-2",
        ] {
            assert!(rt.find(key).is_some());
        }
        assert!(rt.find("source-log").is_none());
        rt.click("activity-trigger");
        assert!(rt.find("activity-details").is_none());
        assert!(rt.find("composer-model").is_none());
    }

    #[test]
    fn collapsed_pending_actions_show_their_actual_recipient_and_calendar_time() {
        let mut rt = app()
            .init(|| {
                let mut s = State::default();
                chat::preview_review(&mut s, "awaiting-approval");
                s
            })
            .headless_runtime((720.0, 510.0), Env::default());
        rt.frame(0.0);
        rt.click("review-row-fixture-send");
        let tree = rt.accessibility_tree();
        let has = |value: &str| {
            tree.nodes
                .iter()
                .any(|(_, node)| node.label().is_some_and(|label| label.contains(value)))
        };
        assert!(has("Email Alex, alex@example.com"));
        assert!(has("Northwind follow-up, Fri, Dec 18"));
        assert!(!has("Confirmed"));
    }

    #[test]
    fn review_collapses_only_confirmed_receipts_and_keeps_browser_reachable() {
        let mut rt = app()
            .init(|| {
                let mut s = State::default();
                chat::preview_review(&mut s, "receipt");
                s.docs.insert(
                    "browser/view",
                    serde_json::json!({
                        "connected":true, "tabs":[{"id":"browser-1","title":"Drafts"}]
                    }),
                );
                s
            })
            .headless_runtime((1120.0, 780.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("Browser").is_some());
        assert!(rt.find("turn-8-receipt-toggle").is_some());
        rt.click("turn-8-receipt-toggle");
        assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
            node.label()
                .is_some_and(|label| label.contains("Sent the update to Alex"))
        }));
        rt.state.snapshot.transcript[1].approval_receipts[0]["status"] =
            serde_json::json!("unconfirmed");
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("turn-8-receipt-toggle").is_none());
        assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
            node.label()
                .is_some_and(|label| label.contains("unconfirmed"))
        }));
    }

    #[test]
    fn headless_text_uses_the_bundled_faces_and_distinct_ui_weights() {
        let fonts = spec().fonts;
        let mut runtime = app().headless_runtime((1120.0, 780.0), Env::default());
        let (_, text) = runtime.split_state_and_text_mut();

        let samples = [400.0, theme::MARKDOWN_WEIGHT, 600.0].map(|weight| {
            let style = rune::tok::TextStyle::new(14.0, weight).optical_size(14.0);
            let layout = text.layout_live("Bud", style, 1.0);
            let run = layout.lines().next().unwrap().runs().next().unwrap();
            assert!(run.font().data.as_ref() == fonts[0]);
            let weight_coord = run
                .normalized_coords()
                .get(1)
                .map_or(0, |coord| coord.to_bits());
            let mut glyphs = Vec::new();
            text.glyphs_for_layout(&layout, 1.0, [0.0, 0.0], false, &mut glyphs);
            (weight_coord, glyphs[0].uv)
        });
        let weights = samples.map(|(weight, _)| weight);
        assert_eq!(weights[0], 0);
        assert!(
            weights.is_sorted_by(|left, right| left < right),
            "{weights:?}"
        );
        for (index, (_, uv)) in samples.iter().enumerate() {
            assert!(samples[..index].iter().all(|(_, other)| other != uv));
        }

        let layout = text.layout_live("Bud", META.mono(), 1.0);
        let run = layout.lines().next().unwrap().runs().next().unwrap();
        assert!(run.font().data.as_ref() == fonts[1]);
    }

    #[test]
    fn headless_chat_switches_to_settings_with_focused_icon() {
        let mut state = State::default();
        chat::preview(&mut state);
        let mut runtime = app()
            .init(move || state)
            .on_key_capture(handle_global_key)
            .headless_runtime(
                (1120.0, 780.0),
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
        runtime.frame(0.0);
        assert!(runtime.find("composer").is_some());
        runtime.update(|_, tx| tx.focus("Settings", true));
        runtime.frame(0.0);
        runtime.key(KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        });
        let pixels = cpu_frame(&mut runtime, (1120, 780)).unwrap();
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[0] > 200 && pixel[3] == 255)
        );
        assert!(runtime.state.page == Page::Settings);
        assert!(runtime.find("settings-tabs").is_some());
    }

    #[test]
    fn chat_activity_discloses_without_a_model_selector() {
        let mut state = State::default();
        chat::preview_code(&mut state);
        let mut rt = app()
            .init(move || state)
            .headless_runtime((1120.0, 780.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("code-turn-8-1/copy").is_some());
        rt.click("activity-trigger");
        assert!(rt.state.disclosed.contains(&4));
        assert!(rt.find("activity-details").is_some());
        rt.click("activity-trigger");
        assert!(!rt.state.disclosed.contains(&4));
        assert!(rt.find("composer-model").is_none());
        assert!(rt.find("model-popover").is_none());
    }

    #[test]
    fn ordinary_work_keeps_evidence_without_rendering_execution_payloads() {
        let mut rt = app()
            .init(|| {
                let mut s = State::default();
                file_flow::preview_work_activity(&mut s);
                s
            })
            .headless_runtime((1120.0, 780.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("activity-details").is_some());
        assert!(rt.find("working").is_none());
        assert!(rt.find("Stop").is_some());
        let tree = rt.accessibility_tree();
        let labels = tree
            .nodes
            .iter()
            .filter_map(|(_, node)| node.label())
            .collect::<Vec<_>>();
        assert_eq!(
            labels
                .iter()
                .filter(|text| **text == "Searched Downloads (12 found) and checked 3 files")
                .count(),
            1
        );
        assert!(labels.iter().any(|text| text.contains("Amazon")));
        assert!(!labels.iter().any(|text| {
            [
                "INTERNAL_STEP",
                "stdout",
                "printf",
                "exit_code",
                "Run shell",
            ]
            .iter()
            .any(|token| text.contains(token))
        }));
        assert_eq!(
            rt.state.activities.last().unwrap().args["command"],
            "printf INTERNAL_STEP"
        );
        rt.update(|s, _| {
            s.snapshot.surfaces.clear();
            s.activities.last_mut().unwrap().result = None;
        });
        rt.frame(0.1);
        assert!(rt.find("working").is_some());
        rt.update(|s, _| s.snapshot.run_active = false);
        rt.frame(0.2);
        assert!(rt.find("working").is_none());
    }

    #[test]
    fn compact_review_keeps_edits_and_restores_the_queue() {
        let mut state = State::default();
        home::preview(&mut state);
        let mut rt = app()
            .init(move || state)
            .on_key_capture(handle_global_key)
            .headless_runtime((720.0, 510.0), Env::default());
        rt.frame(0.0);
        rt.click("queue-approval:email-jordan");
        assert!(rt.find("review-back").is_some());
        rt.click("email-original-email-jordan");
        assert!(rt.find("thread-email-jordan").is_some());
        rt.click("draft-email-jordan-subject");
        rt.key(KeyEvent {
            key: Key::Text("!".into()),
            mods: Default::default(),
        });
        rt.frame(0.0);
        assert!(rt.find("email-reset-email-jordan").is_some());
        for destination in ["Chat", "Home"] {
            rt.click(destination);
            rt.frame(0.0);
            assert!(rt.find("email-reset-email-jordan").is_some());
            assert!(rt.find("email-send-email-jordan").is_some());
        }
        rt.click("review-back");
        assert!(rt.find("home-queue").is_some());
    }

    #[test]
    fn queued_messages_do_not_push_stop_offscreen() {
        let mut state = State::default();
        chat::preview(&mut state);
        state.draft = TextEdit::new("message\n".repeat(12));
        state.snapshot.run_active = true;
        state.snapshot.queued_messages = (0..12)
            .map(|n| serde_json::json!({"text":"long".repeat(200),"message_id":n.to_string()}))
            .collect();
        let mut rt = app()
            .init(move || state)
            .headless_runtime((720.0, 510.0), Env::default());
        rt.frame(0.0);
        for key in ["draft-viewport", "Stop", "send", "transcript"] {
            let ([x, y, w, h], _) = rt.presented(key).unwrap();
            assert!(
                x >= 0.0 && y >= 0.0 && w > 0.0 && h > 0.0 && x + w <= 720.0 && y + h <= 510.0,
                "{key} {x} {y} {w} {h}"
            );
        }
    }
    #[test]
    fn primary_navigation_and_draft_survive_resize_and_keyboard_activation() {
        let mut rt = app()
            .init(|| {
                let mut s = State::default();
                home::preview(&mut s);
                s.draft = TextEdit::new("Keep this draft across resize.");
                s
            })
            .headless_runtime((1120.0, 780.0), Env::default());
        rt.frame(0.0);
        let primary = rt.state.primary_session.clone();
        let ([x, y, w, h], _) = rt.presented("Settings").unwrap();
        assert!(x + w <= 52.0 && y + h <= 780.0);
        let enter = KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        };
        rt.update(|_, tx| tx.focus("Chat", true));
        rt.frame(0.0);
        rt.key(enter.clone());
        rt.frame(0.0);
        assert!(rt.state.page == Page::Chat);
        rt.set_system_reduced_motion(true);
        rt.set_viewport((720.0, 510.0), 1.0);
        rt.frame(0.0);
        rt.update(|_, tx| tx.focus("Settings", true));
        rt.frame(0.0);
        rt.key(enter);
        rt.frame(0.0);
        assert!(rt.state.page == Page::Settings);
        rt.set_viewport((1120.0, 780.0), 2.0);
        rt.frame(0.0);
        assert_eq!(rt.state.session, primary);
        assert_eq!(rt.state.draft.text, "Keep this draft across resize.");
        assert!(!rt.state.busy);
    }

    #[test]
    fn first_approval_preserves_the_centered_home_lane() {
        let mut rt = app()
            .init(|| {
                let mut s = State::default();
                home::preview(&mut s);
                s.snapshot.pending_approvals.clear();
                s.docs.insert("home", serde_json::json!({}));
                s
            })
            .headless_runtime((1120., 780.), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.);
        let greeting = rt.presented("home-greeting").unwrap().0;
        rt.update(|s, _| {
            s.snapshot.pending_approvals = vec![serde_json::json!({
                "approval_id":"file", "tool":"workspace_create",
                "args":{"path":"report.md","content":"Draft for approval."}
            })];
        });
        rt.frame(0.);
        let updated_greeting = rt.presented("home-greeting").unwrap().0;
        assert_eq!(greeting[0], updated_greeting[0]);
        assert_eq!(greeting[2], updated_greeting[2]);
        let card = rt.presented("approval-file").unwrap().0;
        let work = rt.presented("workspace").unwrap().0;
        assert!((card[0] + card[2] / 2. - (work[0] + work[2] / 2.)).abs() < 1.);
        assert!(rt.find("queue-approval:file").is_none());
    }

    #[test]
    fn workspace_grids_keep_their_alignment() {
        fn near(a: f32, b: f32) {
            assert!((a - b).abs() < 0.75, "{a} != {b}");
        }
        for size in [(720.0, 510.0), (1120.0, 780.0)] {
            let mut rt = app()
                .init(|| {
                    let mut s = State::default();
                    home::preview(&mut s);
                    s
                })
                .headless_runtime(size, Env::default());
            rt.frame(0.0);
            let ([base_x, base_y, base_w, _], _) = rt.presented("workspace").unwrap();
            let ([greeting_x, greeting_y, _, greeting_h], _) =
                rt.presented("home-greeting").unwrap();
            let ([queue_x, queue_y, queue_w, _], _) = rt.presented("home-queue").unwrap();
            near(greeting_y - base_y, theme::WORKSPACE_TOP);
            near(greeting_x, queue_x);
            let ([title_x, title_y, _, _], _) = rt.presented("home-queue-title").unwrap();
            near(title_x, greeting_x);
            near(title_y - (greeting_y + greeting_h), 20.0);
            if size.0 > 840.0 {
                let ([review_x, review_y, _, _], _) =
                    rt.presented("approval-email-jordan").unwrap();
                near(review_x - (queue_x + queue_w), theme::WORKSPACE_COLUMN_GAP);
                near(review_y, queue_y);
                assert!(greeting_x > base_x + theme::WORKSPACE_GUTTER);
                assert!(rt.find("approval-launch-decisions").is_none());
            } else {
                near(queue_x + queue_w / 2.0, base_x + base_w / 2.0);
                assert!(greeting_x >= base_x + theme::WORKSPACE_GUTTER);
                assert!(rt.find("home-right").is_none());
            }
            rt.click("Settings");
            rt.settle_all();
            rt.frame(0.0);
            let ([tabs_x, tabs_y, _, _], _) = rt.presented("settings-tabs").unwrap();
            let ([name_x, _, _, _], _) = rt.presented("name-group").unwrap();
            near(
                tabs_x,
                base_x + (size.0 - 60.0 - settings::PANE_WIDTH) / 2.0,
            );
            near(tabs_y, greeting_y + 40.0);
            near(name_x, tabs_x);
            rt.click("Routines");
            rt.settle_all();
            rt.frame(0.0);
            let ([routines_x, routines_y, routines_w, _], _) =
                rt.presented("routine-index-heading").unwrap();
            near(routines_x + routines_w / 2.0, base_x + base_w / 2.0);
            near(routines_y, greeting_y);
        }
    }

    #[test]
    fn shell_has_no_palette_or_global_navigation_chords() {
        for size in [(720.0, 510.0), (1120.0, 780.0)] {
            let mut rt = app()
                .on_key_capture(handle_global_key)
                .init(|| {
                    let mut s = State::default();
                    home::preview(&mut s);
                    s
                })
                .headless_runtime(size, Env::default());
            rt.frame(0.0);
            for icon in ["Home", "Chat", "Routines", "Settings"] {
                assert!(rt.find(icon).is_some(), "missing {icon}");
            }
            assert!(rt.find("Commands").is_none());
            for key in ['k', '2', '3', ','] {
                rt.key(KeyEvent {
                    key: Key::Command(key),
                    mods: rune::Mods {
                        cmd: true,
                        ..Default::default()
                    },
                });
                rt.frame(0.0);
                assert!(rt.state.page == Page::Home);
                assert!(rt.find("command-palette").is_none());
            }
            rt.click("Settings");
            assert!(rt.find("general-tab").is_some());
            assert!(rt.find("settings-shortcuts").is_none());
            assert!(rt.find("Commands").is_none());
        }
    }

    #[test]
    fn sidebar_has_one_stable_width_without_history_or_create_controls() {
        let mut rt = app()
            .init(|| {
                let mut s = State::default();
                home::preview(&mut s);
                s
            })
            .headless_runtime((1120.0, 780.0), Env::default());
        for viewport in [(1120.0, 780.0), (720.0, 510.0)] {
            rt.set_viewport(viewport, 1.0);
            rt.frame(0.0);
            assert_eq!(rt.presented("sidebar").unwrap().0[2], 52.0);
            for removed in ["toggle-sidebar", "New chat", "recent-handoff-1", "Recents"] {
                assert!(rt.find(removed).is_none(), "{removed} must not be visible");
            }
        }
    }
}
