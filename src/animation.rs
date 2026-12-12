//! Animation evaluation.
//!
//! Entry, exit and sub-animations are independent and can be combined when
//! they overlap. Each animation produces a small transform state that is
//! applied to the image before it is composited onto the canvas.

use crate::config::{
    easing_function, AnimationKind, Direction, ResolvedAnimation, ResolvedSubAnimation,
    SubAnimationMode,
};

/// State produced by an animation at a point in time.
///
/// `offset_x` and `offset_y` are in units of "half the canvas plus half the
/// image", so a value of `-1.0` moves the image completely off the left/top
/// side. The renderer converts them to pixels once the transformed image size
/// is known.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimationState {
    pub opacity: f64,
    pub scale: f64,
    pub rotation_deg: f64,
    pub offset_x: f64,
    pub offset_y: f64,
}

impl Default for AnimationState {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            scale: 1.0,
            rotation_deg: 0.0,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }
}

impl AnimationState {
    fn normalized(self) -> Self {
        Self {
            opacity: self.opacity.clamp(0.0, 1.0),
            scale: self.scale.max(0.001),
            rotation_deg: self.rotation_deg,
            offset_x: self.offset_x,
            offset_y: self.offset_y,
        }
    }
}

/// Evaluate the entry, exit and sub-animations at `t` seconds into an image
/// slot of `duration` seconds.
pub fn evaluate(
    entry: &ResolvedAnimation,
    exit: &ResolvedAnimation,
    sub_animations: &[ResolvedSubAnimation],
    t: f64,
    duration: f64,
) -> AnimationState {
    let mut state = AnimationState::default();

    if entry.is_active() {
        let progress = (t / entry.duration).clamp(0.0, 1.0);
        apply(&mut state, entry, progress, true);
    }

    if exit.is_active() {
        let start = duration - exit.duration;
        let progress = ((t - start) / exit.duration).clamp(0.0, 1.0);
        apply(&mut state, exit, progress, false);
    }

    for sub_animation in sub_animations {
        let animation = &sub_animation.animation;
        if !animation.is_active() {
            continue;
        }

        let start = sub_animation.start;
        let end = start + animation.duration;

        match sub_animation.mode {
            SubAnimationMode::Pulse => {
                if t >= start && t <= end {
                    let progress = (t - start) / animation.duration;
                    apply_pulse(&mut state, animation, progress);
                }
            }
            SubAnimationMode::In => {
                if t >= start && t <= end {
                    let progress = (t - start) / animation.duration;
                    apply(&mut state, animation, progress, true);
                }
            }
            SubAnimationMode::Out => {
                // Out effects start from the normal state and hold their final
                // state once the animation finishes.
                if t >= start {
                    let progress = ((t - start) / animation.duration).min(1.0);
                    apply(&mut state, animation, progress, false);
                }
            }
        }
    }

    state.normalized()
}

fn apply(state: &mut AnimationState, animation: &ResolvedAnimation, progress: f64, entry: bool) {
    let eased = easing_function(animation.easing)(progress as f32) as f64;

    match animation.kind {
        AnimationKind::None => {}
        AnimationKind::Fade => {
            if entry {
                state.opacity *= eased;
            } else {
                state.opacity *= 1.0 - eased;
            }
        }
        AnimationKind::Slide => {
            // At `progress == 0` an entry animation is fully off-screen; at
            // `progress == 1` it is in place. An exit animation does the
            // reverse.
            let amount = if entry { 1.0 - eased } else { eased } * animation.distance as f64;

            let (x, y) = match animation.direction {
                Direction::Left => (-1.0, 0.0),
                Direction::Right => (1.0, 0.0),
                Direction::Up => (0.0, -1.0),
                Direction::Down => (0.0, 1.0),
            };
            state.offset_x += x * amount;
            state.offset_y += y * amount;
        }
        AnimationKind::ZoomIn => {
            let scale = animation.scale as f64;
            if entry {
                state.scale *= lerp(scale, 1.0, eased);
                state.opacity *= eased;
            } else {
                state.scale *= lerp(1.0, scale, eased);
                state.opacity *= 1.0 - eased;
            }
        }
        AnimationKind::ZoomOut => {
            let scale = animation.scale as f64;
            if entry {
                state.scale *= lerp(scale, 1.0, eased);
                state.opacity *= eased;
            } else {
                state.scale *= lerp(1.0, scale, eased);
                state.opacity *= 1.0 - eased;
            }
        }
        AnimationKind::Rotate => {
            let degrees = animation.degrees as f64;
            if entry {
                state.rotation_deg += lerp(-degrees, 0.0, eased);
                state.opacity *= eased;
            } else {
                state.rotation_deg += lerp(0.0, degrees, eased);
                state.opacity *= 1.0 - eased;
            }
        }
    }
}

/// Apply an animation as an emphasis pulse: identity at `progress == 0`, full
/// effect halfway through, and identity again at `progress == 1`.
///
/// Entry animations already run from "full effect" to "identity", so the pulse
/// strength is turned into the equivalent entry progress.
fn apply_pulse(state: &mut AnimationState, animation: &ResolvedAnimation, progress: f64) {
    let strength = 1.0 - (2.0 * progress - 1.0).abs();
    apply(state, animation, 1.0 - strength, true);
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Easing;

    fn animation(kind: AnimationKind, duration: f64) -> ResolvedAnimation {
        ResolvedAnimation {
            kind,
            duration,
            easing: Easing::Linear,
            direction: Direction::Left,
            scale: 0.75,
            degrees: 12.0,
            distance: 1.0,
        }
    }

    #[test]
    fn no_animation_is_identity() {
        let entry = animation(AnimationKind::None, 0.0);
        let exit = animation(AnimationKind::None, 0.0);
        let state = evaluate(&entry, &exit, &[], 0.5, 3.0);
        assert_eq!(state, AnimationState::default());
    }

    #[test]
    fn fade_entry_and_exit_reach_endpoints() {
        let entry = animation(AnimationKind::Fade, 1.0);
        let exit = animation(AnimationKind::Fade, 1.0);

        assert!((evaluate(&entry, &exit, &[], 0.0, 3.0).opacity - 0.0).abs() < 1e-9);
        assert!((evaluate(&entry, &exit, &[], 1.0, 3.0).opacity - 1.0).abs() < 1e-9);
        assert!((evaluate(&entry, &exit, &[], 2.0, 3.0).opacity - 1.0).abs() < 1e-9);
        assert!((evaluate(&entry, &exit, &[], 2.5, 3.0).opacity - 0.5).abs() < 1e-9);
        assert!((evaluate(&entry, &exit, &[], 3.0, 3.0).opacity - 0.0).abs() < 1e-9);
    }

    #[test]
    fn slide_moves_from_and_to_the_requested_side() {
        let entry = animation(AnimationKind::Slide, 1.0);
        let exit = animation(AnimationKind::None, 0.0);

        let start = evaluate(&entry, &exit, &[], 0.0, 3.0);
        assert!((start.offset_x - -1.0).abs() < 1e-9);
        let end = evaluate(&entry, &exit, &[], 1.0, 3.0);
        assert!(end.offset_x.abs() < 1e-9);

        let exit = animation(AnimationKind::Slide, 1.0);
        let entry = animation(AnimationKind::None, 0.0);
        let end = evaluate(&entry, &exit, &[], 3.0, 3.0);
        assert!((end.offset_x - -1.0).abs() < 1e-9);
    }

    #[test]
    fn zoom_and_rotate_reach_endpoints() {
        let entry = animation(AnimationKind::ZoomIn, 1.0);
        let exit = animation(AnimationKind::None, 0.0);
        let state = evaluate(&entry, &exit, &[], 0.0, 3.0);
        assert!((state.scale - 0.75).abs() < 1e-6);
        let state = evaluate(&entry, &exit, &[], 1.0, 3.0);
        assert!((state.scale - 1.0).abs() < 1e-6);

        let entry = animation(AnimationKind::Rotate, 1.0);
        let state = evaluate(&entry, &exit, &[], 0.0, 3.0);
        assert!((state.rotation_deg - -12.0).abs() < 1e-6);
        let state = evaluate(&entry, &exit, &[], 1.0, 3.0);
        assert!(state.rotation_deg.abs() < 1e-6);
    }

    #[test]
    fn overlapping_animations_are_combined() {
        let entry = animation(AnimationKind::Fade, 2.0);
        let exit = animation(AnimationKind::Fade, 2.0);
        let state = evaluate(&entry, &exit, &[], 2.0, 3.0);
        // Entry is complete, exit is halfway.
        assert!((state.opacity - 0.5).abs() < 1e-9);
    }

    fn sub_animation(
        kind: AnimationKind,
        start: f64,
        mode: SubAnimationMode,
    ) -> ResolvedSubAnimation {
        ResolvedSubAnimation {
            start,
            mode,
            animation: animation(kind, 1.0),
        }
    }

    #[test]
    fn pulse_fades_out_and_back_within_its_window() {
        let none = animation(AnimationKind::None, 0.0);
        let sub = [sub_animation(
            AnimationKind::Fade,
            1.0,
            SubAnimationMode::Pulse,
        )];

        // Outside the window the image is untouched.
        assert!((evaluate(&none, &none, &sub, 0.5, 3.0).opacity - 1.0).abs() < 1e-9);
        assert!((evaluate(&none, &none, &sub, 2.5, 3.0).opacity - 1.0).abs() < 1e-9);
        // The pulse starts and ends at the normal state...
        assert!((evaluate(&none, &none, &sub, 1.0, 3.0).opacity - 1.0).abs() < 1e-9);
        assert!((evaluate(&none, &none, &sub, 2.0, 3.0).opacity - 1.0).abs() < 1e-9);
        // ...and reaches the full effect halfway through.
        assert!(evaluate(&none, &none, &sub, 1.5, 3.0).opacity.abs() < 1e-9);
    }

    #[test]
    fn in_sub_animation_settles_into_the_normal_state() {
        let none = animation(AnimationKind::None, 0.0);
        let sub = [sub_animation(
            AnimationKind::Fade,
            2.0,
            SubAnimationMode::In,
        )];

        assert!(evaluate(&none, &none, &sub, 2.0, 3.0).opacity.abs() < 1e-9);
        assert!((evaluate(&none, &none, &sub, 2.5, 3.0).opacity - 0.5).abs() < 1e-9);
        assert!((evaluate(&none, &none, &sub, 3.0, 3.0).opacity - 1.0).abs() < 1e-9);
    }

    #[test]
    fn out_sub_animation_holds_its_final_state() {
        let none = animation(AnimationKind::None, 0.0);
        let sub = [sub_animation(
            AnimationKind::Fade,
            1.0,
            SubAnimationMode::Out,
        )];

        assert!((evaluate(&none, &none, &sub, 1.0, 3.0).opacity - 1.0).abs() < 1e-9);
        assert!((evaluate(&none, &none, &sub, 1.5, 3.0).opacity - 0.5).abs() < 1e-9);
        assert!(evaluate(&none, &none, &sub, 2.0, 3.0).opacity.abs() < 1e-9);
        assert!(evaluate(&none, &none, &sub, 2.9, 3.0).opacity.abs() < 1e-9);
    }
}
