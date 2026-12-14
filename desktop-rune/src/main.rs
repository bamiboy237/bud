#![forbid(unsafe_code)]

mod api;
mod cards;
mod chat;
mod components;
mod home;
mod onboarding;
mod palette;
mod questions;
mod routines;
mod settings;
mod state;
mod theme;

use std::path::Path;

use rune::render::{cpu_boot, write_png};
use rune::{App, AppSpec, Cx, El, Env, Key, KeyEvent, Runtime, ScrollSpec, Tx, col, row};
use state::{Page, State, browser_active, items, string};
use theme::{
    BODY, LABEL, META, TITLE, Theme, button, content, hairline, icon_button, label, space,
};

const HOME: &str = "M2.9 9.2 10 3l7.1 6.2 M4.7 8v8.5h4.1v-4.8h2.4v4.8h4.1V8";
const CHAT: &str = "M16.9 9.3a6.9 6.9 0 0 1-7 6.6c-.9 0-1.8-.2-2.6-.5L3 16.7l1.2-3.6A6.7 6.7 0 0 1 3 9.3a7 7 0 0 1 13.9 0Z";
const ROUTINES: &str = "M16.8 10a6.8 6.8 0 1 1-13.6 0 6.8 6.8 0 0 1 13.6 0Z M10 6v4l2.6 1.8";
const SETTINGS: &str = "M8.6 3h2.8l.5 2 1.3.6 1.9-1 2 2-1 1.9.5 1.4 2 .5v2.7l-2 .5-.6 1.3 1 1.8-1.9 1.9-1.9-.9-1.3.5-.5 2H8.6l-.5-2-1.3-.5-1.9.9L3 16.7l1-1.8-.6-1.3-2-.5v-2.7l2-.5.5-1.4-1-1.9 2-2 1.9 1L8 5z M12.3 11.7a2.3 2.3 0 1 1-4.6 0 2.3 2.3 0 0 1 4.6 0Z";
const BROWSER: &str =
    "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0Z M3 10h14 M10 3c4 4 4 10 0 14-4-4-4-10 0-14Z";

fn rail(s: &State, t: Theme) -> El {
    let nav = |title, icon, page| {
        icon_button(title, icon, t, s.page == page).on_press(move |s: &mut State| s.navigate(page))
    };
    let mut rail = col()
        .key("rail")
        .w(52.0)
        .h_full()
        .shrink_by(0.0)
        .py(12.0)
        .gap(7.0)
        .items_center()
        .fill(t.rail)
        .child(nav("Home", HOME, Page::Home))
        .child(nav("Chat", CHAT, Page::Chat))
        .child(nav("Routines", ROUTINES, Page::Routines))
        .child(space());
    if browser_active(s.doc("browser/view")) {
        rail = rail.child(nav("Browser", BROWSER, Page::Browser));
    }
    rail.child(nav("Settings", SETTINGS, Page::Settings))
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = Theme::new(&s.doc("settings")["appearance"], cx.system_dark())
        .reduced_motion(cx.system_reduced_motion());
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
            Page::Home => home::view(s, t).key("home-page"),
            Page::Chat => chat::view(s, t).key("chat-page"),
            Page::Routines => routines::view(s, t).key("routines-page"),
            Page::Settings => settings::view(s, t).key("settings-page"),
            Page::Browser => browser(s, t).key("browser-page"),
            Page::Gallery => components::gallery_view(s, t).key("gallery-page"),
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
        .radius(10.0)
        .clip_rounded(10.0)
        .items_center()
        .child(page);
    if let Some(error) = &s.error {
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
                .child(theme::paragraph(error, t.error).grow(1.0))
                .child(button("Dismiss", t, false).on_press(|s: &mut State| s.error = None)),
        );
    }
    let mut app = row().w_full().h_full().fill(t.rail);
    app = if !s.session.is_empty() && !s.needs_onboarding {
        app.child(rail(s, t))
    } else {
        app.pl(8.0)
    };
    app = app.child(panel);
    if let Some(menu) = s.model_menu {
        app = app.child(settings::model_popover(s, menu, t));
    }
    if let Some((edit, selection)) = &s.palette {
        app = app.child(palette::view(s, t, edit, *selection));
    }
    app
}

fn browser(s: &State, t: Theme) -> El {
    let doc = s.doc("browser/view");
    let mut body = content(640.0)
        .pt(44.0)
        .gap(18.0)
        .child(label("Browser", TITLE, t.ink));
    if doc["private"] == true {
        body = body.child(label(
            "Bud paused browser access for private input.",
            BODY,
            t.secondary,
        ));
    } else {
        body = body.children(items(&doc["tabs"]).iter().map(|tab| {
            col()
                .key(string(tab, "id"))
                .gap(6.0)
                .child(hairline(t))
                .child(label(string(tab, "title"), LABEL, t.ink))
                .child(label(string(tab, "host"), META, t.secondary))
        }));
    }
    scroll(body)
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
    if palette::key(s, event, tx) {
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
    s.onboarding_open = false;
    s.navigate(page);
    true
}

fn spec() -> AppSpec<State> {
    AppSpec {
        min_size: Some((720.0, 510.0)),
        fonts: &[
            include_bytes!("../assets/fonts/InterVariable.ttf"),
            include_bytes!("../assets/fonts/OpenMono-Regular.ttf"),
        ],
        families: ("Inter", "OpenMono"),
        scenes: &[
            ("home", home::preview),
            ("chat", chat::preview),
            ("gallery", components::gallery_preview),
            ("gallery-light", components::gallery_light_preview),
            ("question", questions::preview),
            ("settings", settings::preview),
            ("settings-general", settings::preview),
            ("settings-appearance", settings::preview_appearance),
            ("palette", palette::preview),
        ],
        ..AppSpec::new("Bud", (1120.0, 780.0), State::default, view)
    }
}

fn app() -> App<State> {
    App::new(spec()).font_smoothing(rune::FontSmoothing::Off)
}

fn cpu_frame(rt: &mut Runtime<State>, size: (u32, u32)) -> Result<Vec<u8>, String> {
    rt.set_renderer_kind(rune::RendererKind::Cpu);
    cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);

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
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--snap-cpu")) {
        let (Some(scene), Some(path), None) = (args.next(), args.next(), args.next()) else {
            return Err("Usage: bud-rune --snap-cpu SCENE PATH".into());
        };
        let spec = spec();
        let (_, setup) = spec
            .scenes
            .iter()
            .find(|(name, _)| scene == *name)
            .ok_or("Unknown screenshot scene.")?;
        let mut state = State::default();
        setup(&mut state);
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut runtime = app()
            .init(move || state)
            .headless_runtime((1120.0, 780.0), env);
        let (w, h) = (2240, 1560);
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
        assert_eq!(rt.state.palette.as_ref().unwrap().1, 10);
        rt.key(KeyEvent {
            key: Key::Down,
            mods: rune::Mods::default(),
        });
        rt.frame(0.016);
        assert_eq!(rt.state.palette.as_ref().unwrap().1, 0);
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
    fn chat_activity_discloses_and_model_picker_stays_above_the_composer() {
        let mut state = State::default();
        chat::preview(&mut state);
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
        rt.click("composer-model");
        let (menu, _) = rt.presented("model-popover").unwrap();
        let (trigger, _) = rt.presented("composer-model").unwrap();
        assert!(menu[1] + menu[3] <= trigger[1]);
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(0.016);
        assert!(rt.state.model_menu.is_none());
    }
}
