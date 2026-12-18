//! Bud's timing tokens. Use them on intentional UI transitions, never on data refreshes.
use rune::{Anim, Curve, Easing, El, LoopSpec, Transition};

use crate::theme::Theme;

fn enter() -> Curve {
    Curve::tween(0.17, Easing::EASE_OUT)
}

fn exit() -> Curve {
    Curve::tween(0.12, Easing::EASE_IN)
}

/// Layout moves on a short, interruptible ease. A stable key keeps existing controls in place.
pub(crate) fn surface(el: El, t: Theme) -> El {
    if t.reduced_motion {
        el.frame_motion(Anim::INSTANT)
    } else {
        el.frame_motion(Curve::tween(0.20, Easing::EASE_IN_OUT))
    }
}

pub(crate) fn interaction(el: El, t: Theme) -> El {
    if t.reduced_motion {
        el.hover_motion(Anim::INSTANT, Anim::INSTANT)
    } else {
        el.hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.11, Easing::EASE_OUT),
        )
    }
}

/// An anchored disclosure, not a new overlay window. Exit nodes never own hit targets.
pub(crate) fn reveal(el: El, t: Theme) -> El {
    let el = surface(el, t);
    if t.reduced_motion {
        el.transition(Transition::none())
            .transition_motion(Anim::INSTANT, Anim::INSTANT)
    } else {
        el.transition(Transition::offset(0.0, 4.0).combined(Transition::opacity()))
            .transition_motion(enter(), exit())
    }
}

/// Neutral read-only affordances can enter; discard the outgoing pixels immediately.
pub(crate) fn reveal_without_exit(el: El, t: Theme) -> El {
    let el = surface(el, t);
    if t.reduced_motion {
        el.transition(Transition::none())
            .transition_motion(Anim::INSTANT, Anim::INSTANT)
    } else {
        el.transition(Transition::asymmetric(
            Transition::offset(0.0, 3.0).combined(Transition::opacity()),
            Transition::none(),
        ))
        .transition_motion(enter(), Anim::INSTANT)
    }
}

pub(crate) fn running(el: El, t: Theme) -> El {
    if t.reduced_motion {
        el
    } else {
        el.looping(LoopSpec::opacity(1.6, 0.0, 0.58, 1.0))
    }
}

/// On a confirmed removal Rune paints an outgoing ghost, never an interactive
/// copy. Existing sibling keys keep their positions interruptible during reflow.
pub(crate) fn home_row(el: El, t: Theme) -> El {
    let el = surface(el, t);
    if t.reduced_motion {
        el.transition(Transition::none())
            .transition_motion(Anim::INSTANT, Anim::INSTANT)
    } else {
        el.transition(Transition::asymmetric(
            Transition::none(),
            Transition::offset(0.0, -4.0).combined(Transition::opacity()),
        ))
        .transition_motion(Anim::INSTANT, exit())
    }
}

pub(crate) fn home_review(el: El, t: Theme) -> El {
    if t.reduced_motion {
        el.transition(Transition::none())
            .transition_motion(Anim::INSTANT, Anim::INSTANT)
    } else {
        let within_slot = Transition::reveal(rune::Edge::Top).combined(Transition::opacity());
        el.transition(Transition::asymmetric(
            within_slot.combined(Transition::offset(0.0, 8.0)),
            within_slot,
        ))
        .transition_motion(
            Curve::tween(0.25, Easing::EASE_OUT),
            Curve::tween(0.28, Easing::EASE_IN_OUT),
        )
    }
}

pub(crate) fn home_receipt(el: El, t: Theme) -> El {
    if t.reduced_motion {
        el
    } else {
        el.transition(Transition::asymmetric(
            Transition::opacity(),
            Transition::none(),
        ))
        .transition_motion(Curve::tween(0.14, Easing::EASE_OUT), Anim::INSTANT)
    }
}
