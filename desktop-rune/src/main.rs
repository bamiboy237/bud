#![forbid(unsafe_code)]

mod actions;
mod api;
mod artifacts;
mod cards;
mod chat;
mod components;
mod computer_flow;
mod decisions;
mod file_flow;
mod gallery;
mod home;
#[cfg(debug_assertions)]
mod motion_demo;
mod motion_hold;
#[cfg(test)]
mod motion_qa;
#[cfg(test)]
mod offline;
mod onboarding;
mod palette;
mod questions;
mod review_motion;
mod routines;
mod schema;
mod settings;
mod state;
mod theme;
#[cfg(debug_assertions)]
mod ui_audit;

use std::path::Path;

use rune::render::{cpu_boot, write_png};
use rune::{App, AppSpec, Cx, El, Env, Key, KeyEvent, Runtime, ScrollSpec, TextEdit, Tx, col, row};
use state::{Page, State, items, string};
use theme::{
    BODY, ICON_CLOCK, ICON_COMPOSE, ICON_SEARCH, ICON_SIDEBAR, ICON_SLIDERS, LABEL, META, MICRO,
    ROW_TITLE, TITLE, Theme, action, button, ghost_icon, icon, icon_button, label, space,
};

const HOME: &str = "M3.5 9.25L10 3.75L16.5 9.25V15.25C16.5 16.08 15.83 16.75 15 16.75H5C4.17 16.75 3.5 16.08 3.5 15.25V9.25Z M8.25 16.75V11.75H11.75V16.75";
const CHAT: &str = "M16.9 9.3a6.9 6.9 0 0 1-7 6.6c-.9 0-1.8-.2-2.6-.5L3 16.7l1.2-3.6A6.7 6.7 0 0 1 3 9.3a7 7 0 0 1 13.9 0Z";
const BROWSER: &str = "M4 4.5h12v11H4z M4 8h12 M6.6 6.2h.1";
const ROUTINES: &str = ICON_CLOCK;
const SETTINGS: &str = ICON_SLIDERS;

fn nav_row(title: &str, glyph: &str, active: bool, trailing: Option<El>, t: Theme) -> El {
    let mut item = action(title, t)
        .press_on_return()
        .w_full()
        .h(32.0)
        .px(8.0)
        .gap(8.0)
        .radius(6.0)
        .fill(if active {
            t.selected
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(if active {
            t.selected
        } else {
            t.fill.alpha(0.6)
        })
        .a11y_selected(active)
        .child(icon(glyph, if active { t.ink } else { t.rail_icon }))
        .child(
            label(
                title,
                if active { ROW_TITLE } else { LABEL },
                if active { t.ink } else { t.secondary },
            )
            .grow(1.0)
            .min_w(0.0)
            .truncate_fade(),
        );
    if let Some(tail) = trailing {
        item = item.child(tail);
    }
    item
}

fn routines_badge(s: &State, t: Theme) -> Option<El> {
    let list = items(&s.doc("routines")["routines"]);
    let count = if !list.is_empty() {
        list.iter().filter(|r| routines::needs_review(r)).count() as u64
    } else {
        s.doc("home")["routines_badge"].as_u64().unwrap_or(0)
    };
    (count > 0).then(|| {
        row()
            .min_w(18.0)
            .h(18.0)
            .px(5.0)
            .radius(9.0)
            .center()
            .shrink_by(0.0)
            .fill(t.rose_bg)
            .child(label(count.to_string(), MICRO, t.rose))
    })
}

fn navigate_ui(s: &mut State, tx: &mut Tx, page: Page) {
    let private_boundary = s.page == Page::Browser || page == Page::Browser;
    let moved = s.page != page || s.onboarding_open;
    s.navigate(page);
    if private_boundary {
        tx.instant();
    } else if moved {
        tx.animated();
    }
}

fn new_chat_ui(s: &mut State, tx: &mut Tx) {
    if !tx.key_repeat() {
        s.open_chat(None);
    }
}

fn sidebar(s: &State, t: Theme, compact: bool, aether_sheet: bool) -> El {
    let description = if s.sidebar_collapsed {
        "Expand sidebar"
    } else {
        "Collapse sidebar"
    };
    let toggle = ghost_icon("toggle-sidebar", description, ICON_SIDEBAR, t)
        .press_on_return()
        .on_press(|s: &mut State, tx: &mut Tx| {
            if !tx.key_repeat() {
                s.sidebar_collapsed = !s.sidebar_collapsed;
                tx.focus("toggle-sidebar", tx.press_point().is_none());
                tx.animated();
            }
        });
    let show_browser = state::browser_active(s.doc("browser/view")) || s.page == Page::Browser;
    if s.sidebar_collapsed || compact {
        let nav = |title, glyph, page| {
            icon_button(title, glyph, t, s.page == page)
                .press_on_return()
                .on_press(move |s: &mut State, tx: &mut Tx| navigate_ui(s, tx, page))
        };
        let rail = col()
            .key("sidebar")
            .w(52.0)
            .h_full()
            .shrink_by(0.0)
            .py(9.0)
            .gap(4.0)
            .items_center()
            .fill(t.rail)
            .child(if compact {
                rune::el().key("compact-sidebar-toggle-space")
            } else {
                toggle
            })
            .child(
                icon_button("New chat", ICON_COMPOSE, t, false)
                    .press_on_return()
                    .on_press(new_chat_ui),
            )
            .child(
                icon_button("Commands", ICON_SEARCH, t, false)
                    .press_on_return()
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        s.filter = palette::Filter::All;
                        s.palette = Some((TextEdit::default(), 0));
                        tx.focus("palette-query", true);
                        tx.animated();
                    }),
            )
            .child(nav("Home", HOME, Page::Home))
            .child(nav("Chat", CHAT, Page::Chat))
            .child(nav("Routines", ROUTINES, Page::Routines))
            .child(if show_browser {
                nav("Browser", BROWSER, Page::Browser)
            } else {
                rune::el().key("compact-browser-route-space")
            })
            .child(space().key("sidebar-spacer"));
        return review_motion::surface(rail.child(nav("Settings", SETTINGS, Page::Settings)), t);
    }

    let owner = string(s.doc("settings"), "owner_name");
    let host_line = if owner.is_empty() {
        "Local Mac".to_owned()
    } else {
        format!("{owner} · Local Mac")
    };
    let new_chat = nav_row("New chat", ICON_COMPOSE, false, None, t).on_press(new_chat_ui);
    let quick = col()
        .w_full()
        .gap(2.0)
        .child(if aether_sheet {
            new_chat.fill(t.card).border(1.0, t.strong_rule)
        } else {
            new_chat
        })
        .child(
            nav_row(
                "Commands",
                ICON_SEARCH,
                false,
                Some(label("⌘K", MICRO.mono(), t.muted).shrink_by(0.0)),
                t,
            )
            .on_press(|s: &mut State, tx: &mut Tx| {
                s.filter = palette::Filter::All;
                s.palette = Some((TextEdit::default(), 0));
                tx.focus("palette-query", true);
                tx.animated();
            }),
        );

    let routine_nav = nav_row(
        "Routines",
        ROUTINES,
        s.page == Page::Routines,
        routines_badge(s, t),
        t,
    )
    .on_press(|s: &mut State, tx: &mut Tx| navigate_ui(s, tx, Page::Routines));
    let primary = col()
        .w_full()
        .gap(2.0)
        .child(
            nav_row("Home", HOME, s.page == Page::Home, None, t)
                .on_press(|s: &mut State, tx: &mut Tx| navigate_ui(s, tx, Page::Home)),
        )
        .child(if aether_sheet && s.page == Page::Routines {
            routine_nav.border(1.0, t.strong_rule)
        } else {
            routine_nav
        });

    let mut top = col()
        .w_full()
        .pt(3.0)
        .gap(t.space.lg)
        .child(row().w_full().px(4.0).child(space()).child(toggle))
        .child(quick)
        .child(primary);
    if show_browser {
        top = top.child(
            nav_row("Browser", BROWSER, s.page == Page::Browser, None, t)
                .on_press(|s: &mut State, tx: &mut Tx| navigate_ui(s, tx, Page::Browser)),
        );
    }

    let recents = items(&s.doc("sessions")["conversations"]);
    if !recents.is_empty() {
        let mut recent_col = col()
            .w_full()
            .gap(2.0)
            .pt(2.0)
            .child(label("Recents", MICRO, t.muted).px(10.0).pb(2.0));
        for conv in recents.iter() {
            let sid = string(conv, "session_id").to_owned();
            let title = state::recent_title(string(conv, "title"));
            let active = s.page == Page::Chat && s.session == sid;
            recent_col = recent_col.child(
                action(title, t)
                    .key(format!("recent-{sid}"))
                    .press_on_return()
                    .a11y_selected(active)
                    .w_full()
                    .h(32.0)
                    .px(10.0)
                    .radius(6.0)
                    .fill(if active {
                        t.selected
                    } else {
                        rune::Color::TRANSPARENT
                    })
                    .hover_fill(if active {
                        t.selected
                    } else {
                        t.fill.alpha(0.6)
                    })
                    .child(
                        label(title, META, if active { t.ink } else { t.secondary })
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate_fade(),
                    )
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        if s.session == sid {
                            navigate_ui(s, tx, Page::Chat);
                        } else {
                            s.open_chat(Some(sid.clone()));
                        }
                    }),
            );
        }
        top = top.child(recent_col);
    }

    review_motion::surface(
        col()
            .key("sidebar")
            .w(240.0)
            .h_full()
            .shrink_by(0.0)
            .px(10.0)
            .py(10.0)
            .fill(t.rail)
            .child(
                col()
                    .key("sidebar-scroll")
                    .grow(1.0)
                    .min_h(0.0)
                    .w_full()
                    .scroll(ScrollSpec::default())
                    .child(top),
            )
            .child(
                col()
                    .key("sidebar-footer")
                    .w_full()
                    .gap(2.0)
                    .border_sides(
                        [if aether_sheet { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
                        t.strong_rule,
                    )
                    .child(
                        nav_row("Settings", SETTINGS, s.page == Page::Settings, None, t).on_press(
                            |s: &mut State, tx: &mut Tx| navigate_ui(s, tx, Page::Settings),
                        ),
                    )
                    .child(
                        row()
                            .w_full()
                            .h(28.0)
                            .px(10.0)
                            .items_center()
                            .child(label(host_line, META, t.muted).truncate_fade()),
                    ),
            ),
        t,
    )
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let appearance = &s.doc("settings")["appearance"];
    let theme = Theme::new(appearance, cx.system_dark());
    let account_setup = s.needs_onboarding || s.onboarding_open;
    let aether_sheet =
        account_setup && !theme.dark && !matches!(string(appearance, "theme"), "paper" | "stone");
    let theme = if aether_sheet {
        theme.aether_sheet()
    } else if account_setup {
        theme
    } else {
        theme.compact_workspace()
    };
    let t = theme.accessibility(
        cx.system_reduced_motion(),
        cx.system_reduced_transparency(),
        cx.system_increased_contrast(),
    );
    let width = cx.window_size().0;
    let compact = width < 1020.0;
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
        onboarding::view(s, t).key("onboarding-page")
    } else {
        match s.page {
            Page::Home => home::view(s, t, width < 840.0).key("home-page"),
            Page::Chat => chat::view(s, t).key("chat-page"),
            Page::Routines => routines::view(s, t).key("routines-page"),
            Page::Settings => settings::view(s, t).key("settings-page"),
            Page::Browser => computer_flow::view(s, t, cx).key("browser-page"),
            Page::Gallery => gallery::view(s, t, width).key("gallery-page"),
        }
    };
    let page = if !account_setup && !s.session.is_empty() && s.page != Page::Browser {
        review_motion::reveal_without_exit(page, t)
    } else {
        page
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
        .child(page);
    panel = review_motion::surface(panel, t);
    if let Some((_, accepted)) = &s.approval_in_flight {
        panel = panel.child(
            row()
                .key("approval-status")
                .w_full()
                .px(18.0)
                .py(6.0)
                .child(label(
                    if *accepted {
                        "Approval received. Waiting for the result…"
                    } else {
                        "Submitting approval…"
                    },
                    META,
                    t.secondary,
                )),
        );
    }
    if let Some(error) = &s.error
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
                        .child(theme::paragraph(error, t.error).wrap_anywhere()),
                )
                .child(
                    ghost_icon("Dismiss", "Dismiss error", crate::theme::ICON_CLOSE, t)
                        .on_press(|s: &mut State| s.error = None),
                ),
        );
    }
    let mut app = row().w_full().h_full().fill(t.rail);
    app = if !s.session.is_empty() && !s.needs_onboarding && !artifacts::is_open(s) {
        app.child(sidebar(s, t, compact, aether_sheet))
    } else {
        app.pl(8.0)
    };
    app = app.child(panel);
    if s.snooze_target.is_some() {
        return app.child(home::snooze_menu(t));
    }
    if let Some((edit, selection)) = &s.palette {
        app = app.child(palette::view(s, t, edit, *selection));
    }
    app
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

fn shortcut(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if s.session.is_empty() || s.needs_onboarding {
        return false;
    }
    if s.snooze_target.is_some() {
        return false;
    }
    if palette::key(s, event, tx) {
        return true;
    }
    if s.palette.is_none() && event.key == Key::Escape && artifacts::back(s) {
        tx.animated();
        return true;
    }
    if s.palette.is_some()
        || !event.mods.cmd
        || event.mods.shift
        || event.mods.alt
        || event.mods.ctrl
    {
        return false;
    }
    let key = match &event.key {
        Key::Command(key) => *key,
        Key::Text(text) if text.len() == 1 => text.as_bytes()[0].into(),
        _ => return false,
    };
    let page = match key {
        '1' => Page::Home,
        '2' => Page::Chat,
        '3' => Page::Routines,
        ',' => Page::Settings,
        _ => return false,
    };
    if tx.key_repeat() {
        return true;
    }
    navigate_ui(s, tx, page);
    tx.instant();
    if page == Page::Chat {
        tx.focus("draft", false);
    }
    true
}

fn spec() -> AppSpec<State> {
    AppSpec {
        poll: Some(motion_hold::poll),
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
            ("routines", routines::preview),
            ("gallery", gallery::preview_dark),
            ("gallery-light", gallery::preview_light),
            ("gallery-states-light", gallery::preview_states_light),
            ("gallery-states-dark", gallery::preview_states_dark),
            ("question", questions::preview),
            ("calendar", decisions::preview),
            ("guide", artifacts::preview_gallery),
            ("settings", settings::preview),
            ("settings-general", settings::preview),
            ("settings-appearance", settings::preview_appearance),
            ("settings-shortcuts", settings::preview_shortcuts),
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
            ("settings-integrations", |s| {
                settings::preview(s);
                s.tab = state::Tab::Integrations;
                s.docs.insert(
                    "connections",
                    serde_json::json!({"statuses":{"gmail":"ACTIVE"}}),
                );
                s.docs.insert("onboarding", serde_json::json!({"keys":{}}));
            }),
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
            ("palette", palette::preview),
            ("command_palette", palette::preview),
        ],
        ..AppSpec::new("Bud", (1120.0, 780.0), State::default, view)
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
    if command.as_deref() == Some(std::ffi::OsStr::new("--demo-motion")) {
        let path = args
            .next()
            .ok_or("Expected an output directory for --demo-motion.")?;
        return motion_demo::capture(Path::new(&path));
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
        .on_key_capture(shortcut);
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
    fn studio_stitch_palettes_keep_chat_and_routines_roles_distinct() {
        let light = Theme::new(&serde_json::json!({"theme":"studio","mode":"light"}), false);
        for (actual, expected) in [
            (light.rail, "#f5f4f2ff"),
            (light.canvas, "#f7f7f5ff"),
            (light.card, "#ffffffff"),
            (light.ink, "#393831ff"),
            (light.secondary, "#66645cff"),
            (light.selected, "#e5e3d2ff"),
            (light.tint_header, "#faf6f4ff"),
            (light.primary, "#5f5f52ff"),
            (light.on_primary, "#faf8e7ff"),
            (light.user_bubble, "#ecebe6ff"),
            (light.floating, "#fcfcfaff"),
            (light.send_idle, "#e5e4dfff"),
            (light.good, "#4e6a52ff"),
            (light.switch_off, "#ece8ddff"),
        ] {
            assert_eq!(actual.hex(), expected);
        }
        let sheet = light.aether_sheet();
        assert_eq!(sheet.rail.hex(), "#f7f3ebff");
        assert_eq!(sheet.canvas.hex(), "#ffffffff");
        assert_eq!(sheet.selected.hex(), "#ffffffff");
        assert_eq!(sheet.canvas_border.hex(), "#bcb9afb3");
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
                .zip([0xEC, 0xEB, 0xE6])
                .all(|(&actual, expected)| actual.abs_diff(expected) <= 2),
            "sampled bubble RGB {rgb:?}"
        );
        assert!(
            rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| { node.label() == Some("Checked 2 files · Read 1 email") })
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
        assert!(has("Email Alex · alex@example.com"));
        assert!(has("Northwind follow-up · Fri, Dec 18"));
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
    fn headless_chat_switches_to_settings_with_the_global_shortcut() {
        let mut state = State::default();
        chat::preview(&mut state);
        let mut runtime = app()
            .init(move || state)
            .on_key_capture(shortcut)
            .headless_runtime(
                (1120.0, 780.0),
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
        runtime.frame(0.0);
        assert!(runtime.find("composer").is_some());
        runtime.key(KeyEvent {
            key: Key::Command(','),
            mods: rune::Mods {
                cmd: true,
                ..Default::default()
            },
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
    fn palette_filters_and_takes_keyboard_navigation_with_reduced_motion() {
        let mut state = State::default();
        home::preview(&mut state);
        let mut rt = app()
            .init(move || state)
            .on_key_capture(shortcut)
            .headless_runtime((720.0, 510.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        let cmd_k = KeyEvent {
            key: Key::Command('k'),
            mods: rune::Mods {
                cmd: true,
                ..Default::default()
            },
        };
        rt.key(cmd_k.clone());
        rt.frame(0.016);
        assert!(rt.find("command-palette").is_some());
        rt.key(KeyEvent {
            key: Key::Up,
            mods: rune::Mods::default(),
        });
        rt.frame(0.016);
        assert_eq!(rt.state.palette.as_ref().unwrap().1, 21);
        rt.key(KeyEvent {
            key: Key::Down,
            mods: rune::Mods::default(),
        });
        rt.frame(0.016);
        assert_eq!(rt.state.palette.as_ref().unwrap().1, 0);
        for expected in [
            palette::Filter::Chats,
            palette::Filter::Actions,
            palette::Filter::Pages,
            palette::Filter::People,
            palette::Filter::Routines,
            palette::Filter::Settings,
            palette::Filter::Results,
            palette::Filter::All,
        ] {
            rt.key(KeyEvent {
                key: Key::Tab,
                mods: Default::default(),
            });
            rt.frame(0.016);
            assert_eq!(rt.state.filter, expected);
        }
        for ch in ["r", "t", "n"] {
            rt.key(KeyEvent {
                key: Key::Text(ch.into()),
                mods: rune::Mods::default(),
            });
            rt.frame(0.016);
        }
        assert_eq!(rt.state.palette.as_ref().unwrap().0.text, "rtn");
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: rune::Mods::default(),
        });
        rt.frame(0.016);
        assert!(rt.state.page == Page::Routines);
        assert!(rt.state.palette.is_none());
        rt.key(cmd_k);
        rt.frame(0.016);
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(0.016);
        assert!(rt.state.palette.is_none());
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
                .filter(|text| **text == "Search · Downloads · 12 found")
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
            .on_key_capture(shortcut)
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
        assert!(rt.find("email-revise-email-jordan").is_some());
        for page in ['2', '1'] {
            rt.key(KeyEvent {
                key: Key::Command(page),
                mods: rune::Mods {
                    cmd: true,
                    ..Default::default()
                },
            });
            rt.frame(0.0);
            assert!(rt.find("email-revise-email-jordan").is_some());
            assert!(rt.find("email-send-email-jordan").is_none());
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
    fn real_task_titles_do_not_leak_internal_prompt_lines_into_recents() {
        assert_eq!(
            state::recent_title(
                "<surface>desktop</surface>\nGoal: Save report.md\nInputs:\nprivate prompt"
            ),
            "Save report.md"
        );
        assert_eq!(state::recent_title("  \n  "), "Untitled chat");
        assert_eq!(
            state::recent_title("Draft release notes\nSecond line"),
            "Draft release notes"
        );
    }

    #[test]
    fn shell_keeps_navigation_reachable_under_large_recents_resize_and_key_repeat() {
        let mut rt = app()
            .init(|| {
                let mut s = State::default();
                home::preview(&mut s);
                let conversations = (0..1_024).map(|i| serde_json::json!({
                    "session_id": format!("conversation-{i}"),
                    "title": if i == 0 { "Aleksandra’s 東京 launch review ".repeat(8) } else if i == 1 { String::new() } else { format!("Conversation {i}") },
                })).collect::<Vec<_>>();
                s.docs.insert("sessions", serde_json::json!({"conversations":conversations}));
                s.draft = TextEdit::new("Keep this draft across resize.");
                s
            })
            .headless_runtime((1120.0, 780.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("recent-conversation-1023").is_some());
        let ([x, y, w, h], _) = rt.presented("Settings").unwrap();
        assert!(x + w <= 240.0 && y + h <= 780.0);
        let enter = KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        };
        rt.update(|_, tx| tx.focus("toggle-sidebar", true));
        rt.frame(0.0);
        rt.key(enter.clone());
        rt.frame(0.0);
        assert!(rt.state.sidebar_collapsed);
        rt.repeat_key(enter.clone());
        rt.frame(0.0);
        assert!(
            rt.state.sidebar_collapsed,
            "held key flipped the rail twice"
        );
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
        assert!(rt.state.page == Page::Settings);
        assert_eq!(rt.state.draft.text, "Keep this draft across resize.");
        assert!(!rt.state.busy);
    }

    #[test]
    fn sidebar_toggles_between_expanded_and_collapsed() {
        let mut state = State::default();
        home::preview(&mut state);
        let mut rt = app()
            .init(move || state)
            .headless_runtime((1120.0, 780.0), Env::default());
        rt.frame(0.0);
        assert!(!rt.state.sidebar_collapsed);
        let (wide, _) = rt.presented("sidebar").unwrap();
        assert!((wide[2] - 240.0).abs() < 1.0);

        rt.click("toggle-sidebar");
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        assert!(rt.state.sidebar_collapsed);
        let (slim, _) = rt.presented("sidebar").unwrap();
        assert!((slim[2] - 52.0).abs() < 1.0, "slim={slim:?}");
    }
}
