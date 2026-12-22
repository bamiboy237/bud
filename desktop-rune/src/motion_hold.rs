use std::time::Duration;

use rune::{El, Live, PointerButton, PointerEvent, Tween, Tx, el};
use serde_json::Value;

use crate::{
    state::{Page, State},
    theme::{LABEL, Theme, action, label},
};

pub const DURATION: Duration = Duration::from_millis(600);
const SLOP: f32 = 4.0;

/// The native long-press recognizer owns authorization. This stores the exact visible
/// request that started it and independently drives the paint-only progress track.
pub struct Hold {
    active: Option<Active>,
    empty: Live<f32>,
}

impl Default for Hold {
    fn default() -> Self {
        Self {
            active: None,
            empty: Live::new(0.0),
        }
    }
}

struct Active {
    guard: Guard,
    start: [f32; 2],
    clear_at: f64,
    fill: Option<Tween<f32>>,
}

#[derive(Clone)]
pub struct Guard {
    session: String,
    page: Page,
    key: String,
    revision: String,
    request: Value,
    mail_edit: Option<Value>,
}

impl Guard {
    pub fn new(s: &State, key: &str, revision: &str, request: &Value) -> Self {
        Self {
            session: s.session.clone(),
            page: s.page,
            key: key.to_owned(),
            revision: revision.to_owned(),
            request: request.clone(),
            mail_edit: None,
        }
    }

    pub fn with_mail_edit(mut self, edit: Option<Value>) -> Self {
        self.mail_edit = edit;
        self
    }

    pub(crate) fn is_current(&self, s: &State) -> bool {
        self.session == s.session
            && self.page == s.page
            && crate::cards::can_approve_with_edit(s, &self.request, self.mail_edit.as_ref())
    }

    fn matches(&self, other: &Self) -> bool {
        self.session == other.session
            && self.page == other.page
            && self.key == other.key
            && self.revision == other.revision
    }
}

impl Hold {
    pub fn clear(&mut self) -> bool {
        self.active.take().is_some()
    }

    pub(crate) fn invalidate_pending(&mut self, pending: &[Value]) -> bool {
        if self
            .active
            .as_ref()
            .is_some_and(|a| !pending.contains(&a.guard.request))
        {
            self.clear()
        } else {
            false
        }
    }

    fn clear_guard(&mut self, guard: &Guard, tx: &mut Tx) {
        if self.active.as_ref().is_some_and(|a| a.guard.matches(guard)) {
            self.clear();
            tx.cancel_pointer();
        } else {
            tx.live_only();
        }
    }
}

/// Native recognition is necessary, and the exact same request must still be active.
/// Consuming the active gesture also precludes repeated approvals.
pub fn complete(s: &mut State, guard: &Guard) -> bool {
    let Some(active) = s.approval_hold.active.as_ref() else {
        return false;
    };
    if !active.guard.matches(guard) {
        return false;
    }
    let current = active.guard.is_current(s);
    s.approval_hold.clear();
    current
}

fn within(p: PointerEvent) -> bool {
    (0.0..p.w).contains(&p.x) && (0.0..p.h).contains(&p.y)
}

pub fn control(s: &State, t: Theme, title: &str, visible: &str, guard: &Guard) -> El {
    let enabled = guard.is_current(s);
    let active = s
        .approval_hold
        .active
        .as_ref()
        .filter(|a| a.guard.matches(guard) && enabled);
    let start = guard.clone();
    let movement = guard.clone();
    let drag = guard.clone();
    let leave = guard.clone();
    let blur = guard.clone();
    let mut control = action(title, t)
        .key(&guard.key)
        .label(title)
        .help(title)
        .description("Hold to proceed, or press Enter or Space to show Confirm and Cancel.")
        .center()
        .h(28.0)
        .min_w(44.0)
        .px(10.0)
        .radius(t.radius.md)
        .fill(if enabled { t.primary } else { t.send_idle })
        .border(1.0, if enabled { t.primary } else { t.send_idle })
        .clip_rounded(t.radius.md)
        .hover_fill(t.primary.alpha(0.90))
        .press_fill(t.primary.alpha(0.88))
        .disabled(!enabled)
        .click_slop(SLOP)
        .on_any_press(move |s: &mut State, button, p, tx| {
            if !enabled || !within(p) || !tx.is_hovered(&start.key) {
                tx.live_only();
                return;
            }
            if button != PointerButton::Primary || !start.is_current(s) {
                s.approval_hold.clear_guard(&start, tx);
                return;
            }
            // Only press-down starts the visual; crossing back over the button does not re-arm.
            s.approval_hold.active = Some(Active {
                guard: start.clone(),
                start: [p.window_x, p.window_y],
                clear_at: tx.clock() + DURATION.as_secs_f64() + 0.080,
                fill: (!t.reduced_motion).then(|| Tween::linear(0.0, 1.0, DURATION)),
            });
            tx.wake_after(DURATION + Duration::from_millis(80));
        })
        .on_pointer_move_local(move |s: &mut State, p, tx| {
            if s.approval_hold.active.as_ref().is_some_and(|a| {
                a.guard.matches(&movement)
                    && (!within(p)
                        || (p.window_x - a.start[0]).abs() > SLOP
                        || (p.window_y - a.start[1]).abs() > SLOP)
            }) {
                s.approval_hold.clear_guard(&movement, tx);
            } else {
                tx.live_only();
            }
        })
        // Ordinary hover is frozen by Rune while there is pointer capture. Drag
        // events still report leaving it, even when the current hit is another card.
        .on_drag(move |s: &mut State, d, tx| {
            if d.phase == rune::Phase::Move
                && (d.dx.abs() > SLOP
                    || d.dy.abs() > SLOP
                    || !(0.0..d.w).contains(&d.x)
                    || !(0.0..d.h).contains(&d.y))
            {
                s.approval_hold.clear_guard(&drag, tx);
            } else {
                tx.live_only();
            }
        })
        .on_hover_change(move |s: &mut State, hovering, tx| {
            if hovering {
                tx.live_only();
            } else {
                s.approval_hold.clear_guard(&leave, tx);
            }
        })
        .on_focus_change(move |s: &mut State, focused, tx| {
            if focused {
                tx.live_only();
            } else {
                s.approval_hold.clear_guard(&blur, tx);
            }
        });
    if !t.reduced_motion {
        let fill = el()
            .key(format!("{}-hold-fill", guard.key))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .origin(0.0, 0.5)
            .fill(t.on_primary.alpha(0.25))
            .a11y_hidden();
        let fill = if let Some(track) = active.and_then(|a| a.fill.as_ref()) {
            fill.live_w_frac(track)
        } else {
            fill.live_w_frac(&s.approval_hold.empty)
        };
        control = control.child(fill);
    }
    control.child(label(
        visible,
        LABEL,
        if enabled {
            t.on_primary
        } else {
            t.disabled_ink
        },
    ))
}

pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(a) = &s.approval_hold.active else {
        return false;
    };
    if now >= a.clear_at || !a.guard.is_current(s) {
        tx.cancel_pointer();
        s.approval_hold.clear()
    } else {
        false
    }
}

pub fn disarm(s: &mut State) -> bool {
    let pointer = s.approval_hold.clear();
    s.flags.retain(|key| !key.starts_with("confirm:"));
    pointer
}

pub fn focus(s: &mut State, focused: bool, tx: &mut Tx) {
    if !focused && disarm(s) {
        tx.cancel_pointer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{App, AppSpec, Cx, Env, Runtime, col};
    use serde_json::json;

    fn view(s: &State, _: &mut Cx<State>) -> El {
        let item = &s.snapshot.pending_approvals[0];
        let revision = item["args"]["body"].as_str().unwrap();
        let guard = Guard::new(s, "send", revision, item);
        let t = Theme::new(&Value::Null, false).accessibility(
            s.flags.contains("reduced"),
            false,
            false,
        );
        col().padding(20.0).items_start().child(
            control(s, t, "Send email", "Hold to send", &guard)
                .long_press_delay(DURATION)
                .on_long_press(move |s: &mut State, _, _| {
                    if complete(s, &guard) {
                        s.flags.insert("approved-once".into());
                    }
                })
                .on_press(|s: &mut State| {
                    s.approval_hold.clear();
                    s.flags.insert("clicked".into());
                }),
        )
    }

    fn app(reduced: bool) -> Runtime<State> {
        let mut spec = AppSpec::new("Hold test", (400.0, 160.0), State::default, view);
        spec.poll = Some(poll);
        let mut rt = App::new(spec)
            .on_focus(focus)
            .init(move || {
                let mut s = State::default();
                s.session = "fixture".into();
                s.snapshot
                    .pending_approvals
                    .push(json!({"approval_id":"test","tool":"send_email",
                    "args":{"to":"owner@example.test","subject":"Draft","body":"Draft content"}}));
                if reduced {
                    s.flags.insert("reduced".into());
                }
                s
            })
            .headless_runtime((400.0, 160.0), Env::default());
        rt.window_focus(true);
        rt.frame(0.0);
        rt
    }

    fn down(rt: &mut Runtime<State>) -> (f32, f32) {
        let ([x, y, w, h], _) = rt.presented("send").unwrap();
        let pos = (x + w / 2.0, y + h / 2.0);
        rt.pointer_move(pos.0, pos.1);
        rt.frame(0.0);
        rt.pointer_down(pos.0, pos.1);
        rt.frame(0.0);
        pos
    }

    fn fill_width(rt: &Runtime<State>) -> f32 {
        rt.presented("send-hold-fill")
            .map_or(0.0, |([_, _, width, _], _)| width)
    }

    #[test]
    fn the_fill_advances_before_authorization_and_clears_after_one_hold() {
        let mut rt = app(false);
        let (x, y) = down(&mut rt);
        assert!(rt.state.approval_hold.active.is_some());
        rt.frame(0.30);
        assert!(!rt.state.flags.contains("approved-once"));
        let ([_, _, full, _], _) = rt.presented("send").unwrap();
        let ([_, _, filled, _], _) = rt.presented("send-hold-fill").unwrap();
        assert!(
            (0.35..0.65).contains(&(filled / full)),
            "expected midpoint: {filled}/{full}"
        );
        rt.frame(0.31);
        assert!(rt.state.flags.remove("approved-once"));
        assert!(fill_width(&rt) < 0.5);
        rt.frame(1.0);
        assert!(!rt.state.flags.contains("approved-once"));
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(!rt.state.flags.contains("clicked"));
    }

    #[test]
    fn stale_completion_from_another_control_does_not_disarm_current_hold() {
        let mut rt = app(false);
        down(&mut rt);
        let other = Guard::new(
            &rt.state,
            "previous-control",
            "previous-revision",
            &rt.state.snapshot.pending_approvals[0],
        );
        assert!(!complete(&mut rt.state, &other));
        assert!(rt.state.approval_hold.active.is_some());
        rt.frame(0.61);
        assert!(rt.state.flags.contains("approved-once"));
        assert!(rt.state.approval_hold.active.is_none());
    }

    #[test]
    fn a_revised_request_disarms_even_if_the_original_returns_before_the_next_frame() {
        let mut rt = app(false);
        let (x, y) = down(&mut rt);
        rt.frame(0.3);
        assert!(rt.state.approval_hold.active.is_some());
        rt.update(|s, _| {
            let original = s.snapshot.pending_approvals.clone();
            assert!(!s.approval_hold.invalidate_pending(&original));
            let mut changed = original.clone();
            changed[0]["args"]["body"] = json!("Changed draft");
            assert!(s.approval_hold.invalidate_pending(&changed));
            assert!(!s.approval_hold.invalidate_pending(&original));
        });
        rt.frame(0.31);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(!rt.state.flags.contains("approved-once"));
        assert!(rt.state.approval_hold.active.is_none());
    }

    #[test]
    fn reduced_motion_keeps_the_deadline_and_has_no_progress_animation() {
        let mut rt = app(true);
        down(&mut rt);
        rt.frame(0.30);
        assert!(rt.state.approval_hold.active.is_some());
        assert!(rt.presented("send-hold-fill").is_none());
        assert!(!rt.state.flags.contains("approved-once"));
        rt.frame(0.31);
        assert!(rt.state.flags.contains("approved-once"));
    }

    #[test]
    fn release_leave_focus_loss_and_revision_disarm_without_authorizing() {
        for action in ["release", "leave", "window", "revise", "navigate"] {
            let mut rt = app(false);
            let (x, y) = down(&mut rt);
            rt.frame(0.21);
            match action {
                "release" => rt.pointer_up(x, y),
                "leave" => rt.pointer_move(x + 200.0, y),
                "window" => rt.window_focus(false),
                "revise" => rt.update(|s, _| {
                    s.snapshot.pending_approvals[0]["args"]["body"] = json!("Different draft");
                }),
                "navigate" => rt.update(|s, _| {
                    s.navigate(Page::Settings);
                    s.navigate(Page::Chat);
                }),
                _ => unreachable!(),
            }
            rt.frame(0.0);
            assert!(
                rt.state.approval_hold.active.is_none(),
                "{action}: active gesture"
            );
            assert!(fill_width(&rt) < 0.5, "{action}: {}", fill_width(&rt));
            if action == "leave" {
                rt.pointer_move(x, y);
            }
            rt.frame(0.70);
            assert!(!rt.state.flags.contains("approved-once"), "{action}");
        }
    }
}
