use rune::{El, Tx, col, row};
use serde_json::{Value, json};

use crate::{
    actions::{ComponentAction, dispatch},
    cards, chat,
    components::{permission_card, render_surface, task_bar},
    questions,
    state::{Page, State},
    theme::{CARD_HEAD, META, Theme, ghost_icon, inline, label, space},
};

pub fn view(s: &State, t: Theme, width: f32) -> El {
    let narrow = width < 680.0;
    let states_mode = s.flags.contains("gallery-states");
    let icons_mode = s.flags.contains(crate::icon_gallery::MODE);
    let sun = "M10 5.5a4.5 4.5 0 1 1 0 9 4.5 4.5 0 0 1 0-9Z M10 2v1 M10 17v1 M2 10h1 M17 10h1 M4.4 4.4l.8.8 M14.8 14.8l.8.8 M4.4 15.6l.8-.8 M14.8 5.2l.8-.8";
    let moon = "M16.5 12A7 7 0 1 1 8 3.5a7 7 0 1 0 8.5 8.5Z";

    let header = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(label(
                    if icons_mode {
                        "Component Gallery · Motion Icons"
                    } else if states_mode {
                        "Component Gallery · State Matrix"
                    } else {
                        "Component Gallery · Personal Assistant Primitives"
                    },
                    CARD_HEAD,
                    t.ink,
                )
                .w_full()
                .wrap_anywhere())
                .child(label(
                    if icons_mode {
                        "Choose an icon to play its motion."
                    } else {
                        "Schema v2 primitives, 8-state work lifecycle, authorization boundaries, and Stitch design tokens."
                    },
                    META,
                    t.secondary,
                )
                .w_full()
                .wrap_anywhere()),
        )
        .child(
            inline(if icons_mode || states_mode { "Show Primitives" } else { "Show States" }, t)
                .key("gallery-toggle-mode")
                .shrink_by(0.0)
                .on_press(|st: &mut State, tx: &mut Tx| {
                    if st.flags.remove(crate::icon_gallery::MODE) {
                        st.flags.remove("gallery-states");
                        return;
                    }
                    dispatch(
                        st,
                        tx,
                        ComponentAction::ToggleFlag {
                            key: "gallery-states".into(),
                        },
                    );
                }),
        )
        .child(
            ghost_icon("gallery-toggle-icons", "Motion icons", crate::icon_gallery::SPARK, t)
                .press_on_return()
                .on_press(|st: &mut State| {
                    if !st.flags.remove(crate::icon_gallery::MODE) { st.flags.insert(crate::icon_gallery::MODE.into()); }
                }),
        )
        .child(
            ghost_icon(
                "gallery-toggle-theme",
                if t.dark { "Switch to light appearance" } else { "Switch to dark appearance" },
                if t.dark { sun } else { moon },
                t,
            )
                .on_press(move |st: &mut State| {
                    let target = if t.dark { "light" } else { "dark" };
                    st.docs.insert(
                        "settings",
                        json!({
                            "owner_name": "Alex",
                            "appearance": {"theme": "studio", "mode": target}
                        }),
                    );
                }),
        );

    let columns = if icons_mode {
        crate::icon_gallery::view(s, t, width)
    } else if states_mode {
        states_columns(s, t, narrow).key("gallery-state-matrix")
    } else {
        showcase_columns(s, t, narrow).key("gallery-primitives")
    };

    crate::scroll(
        col()
            .w_full()
            .max_w(1080.0)
            .px(16.0)
            .pt(14.0)
            .gap(8.0)
            .child(header)
            .children((!icons_mode && !states_mode).then(|| crate::backdrop::gallery(s, t)))
            .child(columns),
    )
}

fn showcase_columns(s: &State, t: Theme, narrow: bool) -> El {
    let mut left = col().grow(1.0).min_w(0.0).gap(8.0);
    for surface in s.snapshot.surfaces.iter().take(4) {
        left = left.child(render_surface(s, surface, t));
    }
    for req in s
        .snapshot
        .pending_approvals
        .iter()
        .filter(|item| item["tool"] == "ask_user")
    {
        left = left.child(questions::view(s, req, t));
    }

    let mut right = col().grow(1.0).min_w(0.0).gap(8.0);
    if let Some(tasks) = task_bar(s, t) {
        right = right.child(tasks);
    }
    if !s.activities.is_empty() {
        right = right.children(cards::activity(s, &s.activities, t));
    }
    for item in s
        .snapshot
        .pending_approvals
        .iter()
        .filter(|item| item["tool"] != "ask_user")
    {
        right = right.child(cards::approval(s, item, t));
    }
    for setup in &s.snapshot.pending_setup {
        right = right.child(permission_card(s, setup, t));
    }
    for surface in s.snapshot.surfaces.iter().skip(4) {
        right = right.child(render_surface(s, surface, t));
    }

    if narrow {
        col()
            .w_full()
            .gap(12.0)
            .child(left.w_full())
            .child(right.w_full())
    } else {
        row()
            .w_full()
            .gap(12.0)
            .items_start()
            .child(left)
            .child(right)
            .child(space().max_w(0.0))
    }
}

fn states_columns(s: &State, t: Theme, narrow: bool) -> El {
    if narrow {
        return col().w_full().gap(8.0).children(
            s.snapshot
                .surfaces
                .iter()
                .map(|surface| render_surface(s, surface, t)),
        );
    }
    let mut left = col().grow(1.0).min_w(0.0).gap(8.0);
    let mut right = col().grow(1.0).min_w(0.0).gap(8.0);
    for (idx, surface) in s.snapshot.surfaces.iter().enumerate() {
        if idx % 2 == 0 {
            left = left.child(render_surface(s, surface, t));
        } else {
            right = right.child(render_surface(s, surface, t));
        }
    }
    row()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(left)
        .child(right)
}

fn showcase_surfaces() -> Vec<Value> {
    serde_json::from_str(
        r#"[
        {
            "schema_version": 2,
            "surface_id": "kyoto-contacts-events",
            "surface": "both",
            "title": "Family Trip to Kyoto",
            "status": "awaiting_input",
            "summary": "Choose who should get the draft itinerary and check Thursday availability.",
            "progress": 0.65,
            "revision": 2,
            "root": {
                "kind": "stack",
                "direction": "vertical",
                "gap": "md",
                "children": [
                    {
                        "kind": "choice_list",
                        "title": "Which Alex should receive the Kyoto itinerary?",
                        "selection_mode": "single",
                        "allow_skip": true,
                        "options": [
                            {"id": "alex-chen", "label": "Alex Chen", "subtitle": "alex.chen@icloud.com · Family", "detail": "Recent", "selected": true},
                            {"id": "alex-rivera", "label": "Alex Rivera", "subtitle": "alex@kyototours.jp · Travel Planner", "detail": "Work"}
                        ]
                    },
                    {
                        "kind": "event_list",
                        "title": "Thursday schedule & open windows",
                        "items": [
                            {"title": "Dentist checkup", "date_month": "DEC", "date_day": "17", "time_range": "2:00 – 2:45 PM", "location": "Oak Street Dental", "attendees": ["Dr. Patel"], "status": "confirmed"},
                            {"title": "Open window for call", "date_month": "DEC", "date_day": "17", "time_range": "3:15 – 4:30 PM", "status": "free"}
                        ]
                    }
                ]
            }
        },
        {
            "schema_version": 2,
            "surface_id": "kyoto-photos",
            "surface": "chat",
            "title": "Ryokan Candidates",
            "status": "awaiting_input",
            "root": {
                "kind": "photo_collection",
                "title": "Compare courtyard rooms",
                "layout": "compare",
                "items": [
                    {"title": "Gion Garden Wing", "path": "trips/photos/gion-courtyard.jpg", "caption": "Quiet private garden · Dec 18–21", "metadata": "4032×3024 · JPEG", "selected": true},
                    {"title": "Higashiyama Terrace", "path": "trips/photos/higashiyama.jpg", "caption": "Morning sun · Near Kiyomizu", "metadata": "4032×3024 · JPEG"}
                ]
            }
        },
        {
            "schema_version": 2,
            "surface_id": "trip-files",
            "surface": "chat",
            "title": "Workspace Documents",
            "status": "completed",
            "root": {
                "kind": "file_list",
                "title": "Saved for your trip & home remodel",
                "items": [
                    {"name": "Kitchen Remodel Quote.pdf", "path": "home/kitchen-quote.pdf", "entry_kind": "file", "size_label": "420 KB", "modified_label": "Today 9:15 AM"},
                    {"name": "Kyoto Bookings", "path": "trips/kyoto", "entry_kind": "folder", "modified_label": "Yesterday"}
                ]
            }
        },
        {
            "schema_version": 2,
            "surface_id": "household-budget",
            "surface": "both",
            "title": "December Trip Budget",
            "status": "completed",
            "root": {
                "kind": "card",
                "title": "Kyoto Estimates",
                "subtitle": "Flights, ryokan, and rail passes",
                "shader_backdrop": true,
                "children": [
                    {
                        "kind": "stack",
                        "direction": "horizontal",
                        "gap": "md",
                        "children": [
                            {"kind": "metric", "label": "ESTIMATED TOTAL", "value": "$3,420", "delta": "$280 under cap", "tone": "good"},
                            {"kind": "metric", "label": "HELD", "value": "$1,950", "delta": "2 bookings", "tone": "warn"}
                        ]
                    },
                    {
                        "kind": "breakdown",
                        "title": "Allocation",
                        "unit": "USD",
                        "items": [
                            {"label": "Flights", "value": 1820.0},
                            {"label": "Ryokan", "value": 1150.0, "tone": "good"},
                            {"label": "JR Pass", "value": 450.0, "tone": "warn"}
                        ]
                    }
                ]
            }
        },
        {
            "schema_version": 2,
            "surface_id": "sent-receipt",
            "surface": "chat",
            "title": "Recent Authorization Receipt",
            "status": "completed",
            "root": {
                "kind": "receipt",
                "label": "Confirmed dentist appointment for Thu Dec 17",
                "decision": "approved",
                "status": "confirmed",
                "decided_at": "11:12 AM",
                "detail": "Added to Personal Calendar · Invitee notified",
                "reversible_grant_tool": "create_event"
            }
        },
        {
            "schema_version": 2,
            "surface_id": "trip-notes-artifact",
            "surface": "chat",
            "title": "Packing Checklist",
            "status": "completed",
            "root": {
                "kind": "artifact",
                "title": "kyoto-packing.md",
                "path": "trips/kyoto-packing.md",
                "kind_label": "Markdown",
                "language": "markdown",
                "excerpt": "Carry-on essentials\n- Passports & JR voucher\n- ICOCA card on Apple Wallet"
            }
        },
        {
            "schema_version": 2,
            "surface_id": "flight-recover",
            "surface": "chat",
            "title": "Flight Fare Watcher",
            "status": "interrupted",
            "root": {
                "kind": "status_notice",
                "state": "interrupted",
                "title": "Fare check paused before booking",
                "detail": "Morning nonstop dropped $90, waiting on seat selection.",
                "progress": 0.5,
                "recoverable": true,
                "retry_prompt": "Resume the morning Kyoto flight fare check."
            }
        }
    ]"#,
    )
    .expect("valid showcase surfaces")
}

fn state_matrix_surfaces() -> Vec<Value> {
    serde_json::from_str(
        r#"[
        {"schema_version":2,"surface_id":"st-preparing","title":"1. Preparing","status":"preparing",
         "root":{"kind":"status_notice","state":"preparing","title":"Gathering calendar availability","detail":"Reading Personal and Family calendars."}},
        {"schema_version":2,"surface_id":"st-working","title":"2. Working (Loading)","status":"working","progress":0.62,
         "root":{"kind":"status_notice","state":"working","title":"Comparing contractor quotes","detail":"Checking 3 PDFs in home/remodel.","progress":0.62}},
        {"schema_version":2,"surface_id":"st-awaiting-input","title":"3. Awaiting Input","status":"awaiting_input",
         "root":{"kind":"choice_list","title":"Preferred callback time","selection_mode":"multiple","allow_skip":true,
          "options":[{"id":"morn","label":"Morning (9–11 AM)","selected":true},{"id":"aft","label":"Afternoon (2–4 PM)"},{"id":"eve","label":"Evening (Disabled)","disabled":true}]}},
        {"schema_version":2,"surface_id":"st-awaiting-approval","title":"4. Awaiting Approval","status":"awaiting_approval",
         "root":{"kind":"diff","reference":"Personal Calendar · Move dentist appointment","rows":[{"label":"When","before":"Tue 10:00 AM","after":"Thu 2:00 PM"},{"label":"Status","before":"Requested","after":"Ready"}]}},
        {"schema_version":2,"surface_id":"st-completed","title":"5. Completed & Receipt","status":"completed",
         "root":{"kind":"receipt","label":"Saved contractor reply draft","decision":"approved","status":"confirmed","decided_at":"10:45 AM","reversible_grant_tool":"draft_reply"}},
        {"schema_version":2,"surface_id":"st-interrupted","title":"6. Interrupted & Recoverable","status":"interrupted",
         "root":{"kind":"status_notice","state":"interrupted","title":"Itinerary export paused","detail":"Connection dropped mid-sync.","progress":0.4,"recoverable":true,"retry_prompt":"Resume exporting Kyoto itinerary"}},
        {"schema_version":2,"surface_id":"st-failed","title":"7. Failed & Empty States","status":"failed","error":"Calendar permission expired.",
         "root":{"kind":"stack","children":[
            {"kind":"file_list","title":"Empty file list","items":[]},
            {"kind":"event_list","title":"Empty calendar window","items":[]}
         ]}},
        {"schema_version":2,"surface_id":"st-cancelled","title":"8. Cancelled & Long Content","status":"cancelled",
         "root":{"kind":"markdown","body":"Cancelled old flight watch. This paragraph intentionally tests long multi-line prose wrapping inside a component surface so Stitch visual comparisons catch clipping, line height, and overflow behavior cleanly across light and dark appearances."}},
        {"schema_version":2,"surface_id":"badpath","title":"Malformed Card Test","status":"failed",
         "root":{"kind":"artifact","title":"Blocked escape","path":"../.env"}}
    ]"#,
    )
    .expect("valid state matrix surfaces")
}

fn init_gallery(s: &mut State, mode: &str, states_matrix: bool) {
    chat::preview(s);
    s.snoozed.clear();
    s.dismissed.clear();
    s.flags.clear();
    if states_matrix {
        s.flags.insert("gallery-states".into());
    }
    s.page = Page::Gallery;
    s.docs.insert(
        "settings",
        json!({
            "owner_name": "Alex",
            "appearance": {"theme": "studio", "mode": mode}
        }),
    );

    if states_matrix {
        s.snapshot.surfaces = state_matrix_surfaces();
        s.snapshot.pending_approvals.clear();
        s.snapshot.pending_setup.clear();
        s.snapshot.background_items.clear();
        s.activities.clear();
        return;
    }

    s.snapshot.surfaces = showcase_surfaces();
    s.snapshot.background_items = vec![json!({
        "id": 7,
        "title": "Indexing Kyoto photo folder",
        "status": "preparing"
    })];
    s.snapshot.pending_setup = vec![json!({
        "capability": "calendar",
        "label": "Google Calendar",
        "reason": "Connect Google Calendar so Bud can check Thursday afternoon slots.",
        "url": "https://accounts.google.com"
    })];
    let body = "Hi Sam,\n\nThanks for updating the tile allowance. Thursday at 2:30 PM works to review the final quote.\n\nBest,\nAlex";
    s.snapshot.pending_approvals = vec![
        json!({
            "approval_id": "kitchen-email",
            "tool": "send_email",
            "args": {"to":["sam@oakwoodbuilders.com"],"body":body,"subject":"Re: Kitchen quote revisions"},
            "preview": {
                "kind": "email",
                "source": "gmail",
                "sender_name": "Sam Morales",
                "subject": "Re: Kitchen quote revisions",
                "messages": [{"sender":"Sam Morales","body_text":"Can we review the new quote on Thursday?"}],
                "proposed_body_text": body
            }
        }),
        json!({
            "approval_id": "dentist-move",
            "tool": "move_event",
            "title": "Move dentist appointment",
            "grantable": true,
            "reference": "Oak Street Dental · Thursday afternoon",
            "preview": {
                "rows": [
                    {"label": "Time", "before": "Tue Dec 15 · 10:00 AM", "after": "Thu Dec 17 · 2:00 PM"},
                    {"label": "Status", "before": "Requested", "after": "Confirmed"}
                ]
            },
            "args": {"time": {"before": "Tue", "after": "Thu"}}
        }),
        json!({
            "approval_id": "meal-pref",
            "tool": "ask_user",
            "args": {"questions": [{
                "header": "Dinner",
                "question": "Any dietary preferences for the ryokan dinner?",
                "context": "The inn prepares seasonal kaiseki menus 48 hours ahead.",
                "options": [
                    {"label": "Traditional kaiseki", "description": "Chef seasonal menu"},
                    {"label": "Vegetarian kaiseki", "description": "No fish or meat"}
                ]
            }]}
        }),
    ];
}

pub fn preview_dark(s: &mut State) {
    init_gallery(s, "dark", false);
}

pub fn preview_light(s: &mut State) {
    init_gallery(s, "light", false);
}

pub fn preview_states_light(s: &mut State) {
    init_gallery(s, "light", true);
}

pub fn preview_states_dark(s: &mut State) {
    init_gallery(s, "dark", true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Env;

    #[test]
    fn narrow_gallery_has_a_full_width_stack_and_reachable_appearance_button() {
        let mut rt = crate::app()
            .init(|| {
                let mut state = State::default();
                preview_light(&mut state);
                state
            })
            .headless_runtime((320.0, 760.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        let ([x, _, w, _], _) = rt.presented("gallery-toggle-theme").unwrap();
        assert!(x >= 0.0 && x + w <= 320.0);
        rt.click("gallery-toggle-theme");
        assert_eq!(rt.state.doc("settings")["appearance"]["mode"], "dark");
        rt.click("gallery-toggle-mode");
        assert!(rt.state.flags.contains("gallery-states"));
    }

    #[test]
    fn gallery_showcase_and_state_matrix_render_and_handle_interactions() {
        for scene in [
            preview_light,
            preview_dark,
            preview_states_light,
            preview_states_dark,
        ] {
            let mut state = State::default();
            scene(&mut state);
            let mut rt = crate::app()
                .init(move || state)
                .headless_runtime((1120.0, 780.0), Env::default());
            rt.frame(0.0);
            assert!(rt.find("gallery-page").is_some());
        }

        let mut st = State::default();
        preview_light(&mut st);
        let mut rt = crate::app()
            .init(move || st)
            .headless_runtime((1120.0, 780.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("task-bar").is_some());
        assert!(rt.find("setup-calendar").is_some());
        rt.click("kyoto-contacts-events-choice-1-alex-rivera");
        rt.frame(0.0);
        assert_eq!(
            rt.state
                .choices
                .get("kyoto-contacts-events-choice-1")
                .map(Vec::as_slice),
            Some(&["alex-rivera".to_owned()][..])
        );

        let mut matrix = State::default();
        preview_states_light(&mut matrix);
        let mut rt_states = crate::app()
            .init(move || matrix)
            .headless_runtime((1120.0, 780.0), Env::default());
        rt_states.frame(0.0);
        assert!(rt_states.find("surface-fallback").is_some());
        assert!(
            rt_states
                .find("st-interrupted-status-notice-1-retry")
                .is_some()
        );
    }
}
