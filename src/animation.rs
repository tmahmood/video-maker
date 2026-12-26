//! Animation evaluation.
//!
//! Entry, exit and sub-animations are independent and can be combined when
//! they overlap. Each animation produces a small transform state that is
//! applied to the image before it is composited onto the canvas.

use image::Rgba;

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
    /// Fraction of a clockwise sweep visible from 12 o'clock.
    pub circular_sweep: f64,
    pub sweep_random_start: bool,
    pub sweep_random_radius: bool,
    pub sweep_sideways: bool,
    pub sweep_vary_pace: bool,
    pub sweep_wedges: u32,
    pub sweep_seed: u64,
    pub sweep_exit: bool,
    /// Blur sigma applied to the animated (incoming) image during a sweep.
    pub sweep_image_blur: f64,
    /// Blur sigma applied to the backdrop (next image) behind an exiting image.
    pub sweep_backdrop_blur: f64,
    /// How far the image has shattered apart: 0 is intact, 1 is fully away.
    pub break_away: f64,
    pub break_columns: u32,
    pub break_rows: u32,
    pub break_distance: f64,
    pub break_rotation: f64,
    pub break_seed: u64,
    /// Fraction of the image revealed by the liquid-streaks mask (1 = all).
    pub liquid_streaks: f64,
    pub streak_count: u32,
    pub streak_angle: f32,
    pub streak_seed: u64,
    /// Fraction of the image revealed by the liquid-drops mask (1 = all).
    pub liquid_drops: f64,
    pub drop_count: u32,
    pub drop_size: f32,
    pub drop_seed: u64,
    /// Fraction of the image revealed by the liquid-swirl mask (1 = all).
    pub liquid_swirl: f64,
    pub swirl_count: u32,
    pub swirl_twist: f32,
    pub swirl_seed: u64,
    /// Fraction of the image revealed by the pixel mask (1 = all).
    pub pixel: f64,
    pub pixel_width: u32,
    pub pixel_height: u32,
    /// Fraction of the image visible through the curtain mask (1 = all).
    pub curtain: f64,
    pub curtain_direction: Direction,
    pub curtain_softness: f64,
    /// Blur sigma applied to the animated (incoming) image.
    pub curtain_image_blur: f64,
    /// Blur sigma applied to the backdrop (incoming next image) behind an
    /// exiting image.
    pub curtain_backdrop_blur: f64,
    pub curtain_exit: bool,
    /// Fraction of the image assembled by the 3D card-wipe mask (1 = all).
    pub card_wipe: f64,
    pub card_columns: u32,
    pub card_rows: u32,
    pub card_depth: f64,
    pub card_rotation: f64,
    pub card_distance: f64,
    pub card_direction: Direction,
    pub card_seed: u64,
    /// Fraction of the image not yet hidden/revealed by the burn mask
    /// (1 = all).
    pub burn: f64,
    pub burn_direction: Direction,
    pub burn_raggedness: f64,
    pub burn_char: f64,
    pub burn_embers: f64,
    pub burn_glow: f64,
    pub burn_fire_color: Rgba<u8>,
    pub burn_seed: u64,
    pub burn_exit: bool,
    /// Fraction of a `corner-converge` image settled into one picture
    /// (1 = single image in place, 0 = copies fully off-screen at the corners).
    pub corner_converge: f64,
    pub converge_scale: f64,
    pub converge_center_image: bool,
    pub converge_center_scale: f64,
    pub converge_distance: f64,
    pub converge_rotation: f64,
    pub converge_stagger: f64,
    pub converge_border: f64,
    pub converge_border_color: Rgba<u8>,
    pub converge_exit: bool,
    pub converge_seed: u64,
}

impl Default for AnimationState {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            scale: 1.0,
            rotation_deg: 0.0,
            offset_x: 0.0,
            offset_y: 0.0,
            circular_sweep: 1.0,
            sweep_random_start: false,
            sweep_random_radius: false,
            sweep_sideways: false,
            sweep_vary_pace: false,
            sweep_wedges: 8,
            sweep_seed: 0,
            sweep_exit: false,
            sweep_image_blur: 0.0,
            sweep_backdrop_blur: 0.0,
            break_away: 0.0,
            break_columns: 4,
            break_rows: 4,
            break_distance: 0.6,
            break_rotation: 20.0,
            break_seed: 0,
            liquid_streaks: 1.0,
            streak_count: 12,
            streak_angle: 0.0,
            streak_seed: 0,
            liquid_drops: 1.0,
            drop_count: 24,
            drop_size: 0.18,
            drop_seed: 0,
            liquid_swirl: 1.0,
            swirl_count: 6,
            swirl_twist: 1.5,
            swirl_seed: 0,
            pixel: 1.0,
            pixel_width: 16,
            pixel_height: 16,
            curtain: 1.0,
            curtain_direction: Direction::Left,
            curtain_softness: 0.08,
            curtain_image_blur: 0.0,
            curtain_backdrop_blur: 0.0,
            curtain_exit: false,
            card_wipe: 1.0,
            card_columns: 10,
            card_rows: 6,
            card_depth: 1.0,
            card_rotation: 60.0,
            card_distance: 0.4,
            card_direction: Direction::Left,
            card_seed: 0,
            burn: 1.0,
            burn_direction: Direction::Left,
            burn_raggedness: 0.09,
            burn_char: 0.1,
            burn_embers: 0.03,
            burn_glow: 1.0,
            burn_fire_color: Rgba([255, 122, 26, 255]),
            burn_seed: 0,
            burn_exit: false,
            corner_converge: 1.0,
            converge_scale: 0.65,
            converge_center_image: false,
            converge_center_scale: 0.4,
            converge_distance: 1.0,
            converge_rotation: 15.0,
            converge_stagger: 0.15,
            converge_border: 0.025,
            converge_border_color: Rgba([255, 255, 255, 255]),
            converge_exit: false,
            converge_seed: 0,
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
            circular_sweep: self.circular_sweep.clamp(0.0, 1.0),
            sweep_random_start: self.sweep_random_start,
            sweep_random_radius: self.sweep_random_radius,
            sweep_sideways: self.sweep_sideways,
            sweep_vary_pace: self.sweep_vary_pace,
            sweep_wedges: self.sweep_wedges.max(1),
            sweep_seed: self.sweep_seed,
            sweep_exit: self.sweep_exit,
            sweep_image_blur: self.sweep_image_blur.max(0.0),
            sweep_backdrop_blur: self.sweep_backdrop_blur.max(0.0),
            break_away: self.break_away.clamp(0.0, 1.0),
            break_columns: self.break_columns.clamp(1, 16),
            break_rows: self.break_rows.clamp(1, 16),
            break_distance: self.break_distance.max(0.0),
            break_rotation: self.break_rotation,
            break_seed: self.break_seed,
            liquid_streaks: self.liquid_streaks.clamp(0.0, 1.0),
            streak_count: self.streak_count.clamp(1, 64),
            streak_angle: self.streak_angle,
            streak_seed: self.streak_seed,
            liquid_drops: self.liquid_drops.clamp(0.0, 1.0),
            drop_count: self.drop_count.clamp(1, 128),
            drop_size: self.drop_size.clamp(0.01, 2.0),
            drop_seed: self.drop_seed,
            liquid_swirl: self.liquid_swirl.clamp(0.0, 1.0),
            swirl_count: self.swirl_count.clamp(1, 64),
            swirl_twist: self.swirl_twist.clamp(-6.0, 6.0),
            swirl_seed: self.swirl_seed,
            pixel: self.pixel.clamp(0.0, 1.0),
            pixel_width: self.pixel_width.max(1),
            pixel_height: self.pixel_height.max(1),
            curtain: self.curtain.clamp(0.0, 1.0),
            curtain_direction: self.curtain_direction,
            curtain_softness: self.curtain_softness.clamp(0.0, 0.5),
            curtain_image_blur: self.curtain_image_blur.max(0.0),
            curtain_backdrop_blur: self.curtain_backdrop_blur.max(0.0),
            curtain_exit: self.curtain_exit,
            card_wipe: self.card_wipe.clamp(0.0, 1.0),
            card_columns: self.card_columns.clamp(1, 32),
            card_rows: self.card_rows.clamp(1, 32),
            card_depth: self.card_depth.clamp(0.0, 5.0),
            card_rotation: self.card_rotation.clamp(0.0, 180.0),
            card_distance: self.card_distance.clamp(0.0, 5.0),
            card_direction: self.card_direction,
            card_seed: self.card_seed,
            burn: self.burn.clamp(0.0, 1.0),
            burn_direction: self.burn_direction,
            burn_raggedness: self.burn_raggedness.clamp(0.0, 0.35),
            burn_char: self.burn_char.clamp(0.0, 0.5),
            burn_embers: self.burn_embers.clamp(0.005, 0.15),
            burn_glow: self.burn_glow.clamp(0.0, 2.0),
            burn_fire_color: self.burn_fire_color,
            burn_seed: self.burn_seed,
            burn_exit: self.burn_exit,
            corner_converge: self.corner_converge.clamp(0.0, 1.0),
            converge_scale: self.converge_scale.clamp(0.1, 3.0),
            converge_center_image: self.converge_center_image,
            converge_center_scale: self.converge_center_scale.clamp(0.1, 3.0),
            converge_distance: self.converge_distance.clamp(0.0, 2.0),
            converge_rotation: self.converge_rotation.clamp(0.0, 180.0),
            converge_stagger: self.converge_stagger.clamp(0.0, 0.5),
            converge_border: self.converge_border.clamp(0.0, 0.25),
            converge_border_color: self.converge_border_color,
            converge_exit: self.converge_exit,
            converge_seed: self.converge_seed,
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

    if animation.kind == AnimationKind::NodeGraph {
        let reveal = if entry { eased } else { 1.0 - eased };
        if let Some(graph) = animation.node_graph.as_deref() {
            let contribution = crate::node_graph::evaluate(
                graph,
                crate::node_graph::GraphContext {
                    progress,
                    eased,
                    reveal,
                    entry,
                },
            );
            merge_state(state, &contribution);
        }
        return;
    }

    let reveal = if entry { eased } else { 1.0 - eased };
    apply_reveal(state, animation, reveal, entry);
}

/// Apply a concrete animation with an already-oriented reveal value: `0` is
/// the animation's start state (fully hidden/off-screen) and `1` is its
/// settled state. Entry and exit evaluate the same curve with opposite
/// orientation, so node-graph effect nodes can reuse this directly.
pub(crate) fn apply_reveal(
    state: &mut AnimationState,
    animation: &ResolvedAnimation,
    reveal: f64,
    entry: bool,
) {
    match animation.kind {
        AnimationKind::None | AnimationKind::NodeGraph => {}
        AnimationKind::Fade => {
            state.opacity *= reveal;
        }
        AnimationKind::CircularSweep => {
            let visible = reveal.clamp(0.0, 1.0);
            if visible < state.circular_sweep {
                state.circular_sweep = visible;
                state.sweep_random_start = animation.sweep_random_start;
                state.sweep_random_radius = animation.sweep_random_radius;
                state.sweep_sideways = animation.sweep_sideways;
                state.sweep_vary_pace = animation.sweep_vary_pace;
                state.sweep_wedges = animation.sweep_wedges;
                state.sweep_seed = animation.sweep_seed;
                state.sweep_exit = !entry;
                let blur_reveal = if entry { visible } else { 1.0 - visible };
                let blur = animation.sweep_blur as f64 * (1.0 - blur_reveal) * (1.0 - blur_reveal);
                state.sweep_image_blur = if entry { blur } else { 0.0 };
                state.sweep_backdrop_blur = if entry { 0.0 } else { blur };
            }
        }
        AnimationKind::Slide => {
            // At `reveal == 0` the image is fully off-screen; at `reveal == 1`
            // it is in place.
            let amount = (1.0 - reveal) * animation.distance as f64;

            let (x, y) = match animation.direction {
                Direction::Left => (-1.0, 0.0),
                Direction::Right => (1.0, 0.0),
                Direction::Up => (0.0, -1.0),
                Direction::Down => (0.0, 1.0),
            };
            state.offset_x += x * amount;
            state.offset_y += y * amount;
        }
        AnimationKind::ZoomIn | AnimationKind::ZoomOut => {
            let scale = animation.scale as f64;
            state.scale *= lerp(scale, 1.0, reveal);
            state.opacity *= reveal;
        }
        AnimationKind::Rotate => {
            let degrees = animation.degrees as f64;
            let signed = if entry { -degrees } else { degrees };
            state.rotation_deg += signed * (1.0 - reveal);
            state.opacity *= reveal;
        }
        AnimationKind::BreakAway => {
            let strength = (1.0 - reveal).clamp(0.0, 1.0);
            if strength > state.break_away {
                state.break_away = strength;
                state.break_columns = animation.break_columns;
                state.break_rows = animation.break_rows;
                state.break_distance = animation.break_distance as f64;
                state.break_rotation = animation.break_rotation as f64;
                state.break_seed = animation.break_seed;
            }
        }
        AnimationKind::LiquidStreaks => {
            let visible = reveal.clamp(0.0, 1.0);
            if visible < state.liquid_streaks {
                state.liquid_streaks = visible;
                state.streak_count = animation.streak_count;
                state.streak_angle = animation.streak_angle;
                state.streak_seed = animation.streak_seed;
            }
        }
        AnimationKind::LiquidDrops => {
            let visible = reveal.clamp(0.0, 1.0);
            if visible < state.liquid_drops {
                state.liquid_drops = visible;
                state.drop_count = animation.drop_count;
                state.drop_size = animation.drop_size;
                state.drop_seed = animation.drop_seed;
            }
        }
        AnimationKind::LiquidSwirl => {
            let visible = reveal.clamp(0.0, 1.0);
            if visible < state.liquid_swirl {
                state.liquid_swirl = visible;
                state.swirl_count = animation.swirl_count;
                state.swirl_twist = animation.swirl_twist;
                state.swirl_seed = animation.swirl_seed;
            }
        }
        AnimationKind::Pixel => {
            let visible = reveal.clamp(0.0, 1.0);
            if visible < state.pixel {
                state.pixel = visible;
                state.pixel_width = animation.pixel_width;
                state.pixel_height = animation.pixel_height;
            }
        }
        AnimationKind::Curtain => {
            let visible = reveal.clamp(0.0, 1.0);
            if visible < state.curtain {
                state.curtain = visible;
                state.curtain_direction = animation.direction;
                state.curtain_softness = animation.curtain_softness as f64;
                let blur_reveal = if entry { visible } else { 1.0 - visible };
                let blur =
                    animation.curtain_blur as f64 * (1.0 - blur_reveal) * (1.0 - blur_reveal);
                state.curtain_image_blur = if entry { blur } else { 0.0 };
                state.curtain_backdrop_blur = if entry { 0.0 } else { blur };
                state.curtain_exit = !entry;
            }
        }
        AnimationKind::CardWipe => {
            let visible = reveal.clamp(0.0, 1.0);
            if visible < state.card_wipe {
                state.card_wipe = visible;
                state.card_columns = animation.card_columns;
                state.card_rows = animation.card_rows;
                state.card_depth = animation.card_depth as f64;
                state.card_rotation = animation.card_rotation as f64;
                state.card_distance = animation.card_distance as f64;
                state.card_direction = animation.direction;
                state.card_seed = animation.card_seed;
            }
        }
        AnimationKind::Burn => {
            let visible = reveal.clamp(0.0, 1.0);
            if visible < state.burn {
                state.burn = visible;
                state.burn_direction = animation.direction;
                state.burn_raggedness = animation.burn_raggedness as f64;
                state.burn_char = animation.burn_char as f64;
                state.burn_embers = animation.burn_embers as f64;
                state.burn_glow = animation.burn_glow as f64;
                state.burn_fire_color = animation.burn_fire_color;
                state.burn_seed = animation.burn_seed;
                state.burn_exit = !entry;
            }
        }
        AnimationKind::CornerConverge => {
            let visible = reveal.clamp(0.0, 1.0);
            if visible < state.corner_converge {
                state.corner_converge = visible;
                state.converge_scale = animation.converge_scale as f64;
                state.converge_center_image = animation.converge_center_image;
                state.converge_center_scale = animation.converge_center_scale as f64;
                state.converge_distance = animation.converge_distance as f64;
                state.converge_rotation = animation.converge_rotation as f64;
                state.converge_stagger = animation.converge_stagger as f64;
                state.converge_border = animation.converge_border as f64;
                state.converge_border_color = animation.converge_border_color;
                state.converge_exit = !entry;
                state.converge_seed = animation.converge_seed;
            }
        }
    }
}

/// Combine an animation state contribution into `state` using the same rules
/// as sequential animation evaluation: transforms compose, while masks keep
/// the least-visible animation and take that animation's parameters.
pub(crate) fn merge_state(state: &mut AnimationState, contribution: &AnimationState) {
    state.opacity *= contribution.opacity;
    state.scale *= contribution.scale;
    state.rotation_deg += contribution.rotation_deg;
    state.offset_x += contribution.offset_x;
    state.offset_y += contribution.offset_y;

    if contribution.circular_sweep < state.circular_sweep {
        state.circular_sweep = contribution.circular_sweep;
        state.sweep_random_start = contribution.sweep_random_start;
        state.sweep_random_radius = contribution.sweep_random_radius;
        state.sweep_sideways = contribution.sweep_sideways;
        state.sweep_vary_pace = contribution.sweep_vary_pace;
        state.sweep_wedges = contribution.sweep_wedges;
        state.sweep_seed = contribution.sweep_seed;
        state.sweep_exit = contribution.sweep_exit;
        state.sweep_image_blur = contribution.sweep_image_blur;
        state.sweep_backdrop_blur = contribution.sweep_backdrop_blur;
    }
    if contribution.break_away > state.break_away {
        state.break_away = contribution.break_away;
        state.break_columns = contribution.break_columns;
        state.break_rows = contribution.break_rows;
        state.break_distance = contribution.break_distance;
        state.break_rotation = contribution.break_rotation;
        state.break_seed = contribution.break_seed;
    }
    if contribution.liquid_streaks < state.liquid_streaks {
        state.liquid_streaks = contribution.liquid_streaks;
        state.streak_count = contribution.streak_count;
        state.streak_angle = contribution.streak_angle;
        state.streak_seed = contribution.streak_seed;
    }
    if contribution.liquid_drops < state.liquid_drops {
        state.liquid_drops = contribution.liquid_drops;
        state.drop_count = contribution.drop_count;
        state.drop_size = contribution.drop_size;
        state.drop_seed = contribution.drop_seed;
    }
    if contribution.liquid_swirl < state.liquid_swirl {
        state.liquid_swirl = contribution.liquid_swirl;
        state.swirl_count = contribution.swirl_count;
        state.swirl_twist = contribution.swirl_twist;
        state.swirl_seed = contribution.swirl_seed;
    }
    if contribution.pixel < state.pixel {
        state.pixel = contribution.pixel;
        state.pixel_width = contribution.pixel_width;
        state.pixel_height = contribution.pixel_height;
    }
    if contribution.curtain < state.curtain {
        state.curtain = contribution.curtain;
        state.curtain_direction = contribution.curtain_direction;
        state.curtain_softness = contribution.curtain_softness;
        state.curtain_image_blur = contribution.curtain_image_blur;
        state.curtain_backdrop_blur = contribution.curtain_backdrop_blur;
        state.curtain_exit = contribution.curtain_exit;
    }
    if contribution.card_wipe < state.card_wipe {
        state.card_wipe = contribution.card_wipe;
        state.card_columns = contribution.card_columns;
        state.card_rows = contribution.card_rows;
        state.card_depth = contribution.card_depth;
        state.card_rotation = contribution.card_rotation;
        state.card_distance = contribution.card_distance;
        state.card_direction = contribution.card_direction;
        state.card_seed = contribution.card_seed;
    }
    if contribution.burn < state.burn {
        state.burn = contribution.burn;
        state.burn_direction = contribution.burn_direction;
        state.burn_raggedness = contribution.burn_raggedness;
        state.burn_char = contribution.burn_char;
        state.burn_embers = contribution.burn_embers;
        state.burn_glow = contribution.burn_glow;
        state.burn_fire_color = contribution.burn_fire_color;
        state.burn_seed = contribution.burn_seed;
        state.burn_exit = contribution.burn_exit;
    }
    if contribution.corner_converge < state.corner_converge {
        state.corner_converge = contribution.corner_converge;
        state.converge_scale = contribution.converge_scale;
        state.converge_center_image = contribution.converge_center_image;
        state.converge_center_scale = contribution.converge_center_scale;
        state.converge_distance = contribution.converge_distance;
        state.converge_rotation = contribution.converge_rotation;
        state.converge_stagger = contribution.converge_stagger;
        state.converge_border = contribution.converge_border;
        state.converge_border_color = contribution.converge_border_color;
        state.converge_exit = contribution.converge_exit;
        state.converge_seed = contribution.converge_seed;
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
            sweep_random_start: false,
            sweep_random_radius: false,
            sweep_sideways: false,
            sweep_vary_pace: false,
            sweep_wedges: 8,
            sweep_seed: 0,
            sweep_blur: 16.0,
            break_columns: 4,
            break_rows: 4,
            break_distance: 0.6,
            break_rotation: 20.0,
            break_seed: 0,
            streak_count: 12,
            streak_angle: 0.0,
            streak_seed: 0,
            drop_count: 24,
            drop_size: 0.18,
            drop_seed: 0,
            swirl_count: 6,
            swirl_twist: 1.5,
            swirl_seed: 0,
            pixel_width: 16,
            pixel_height: 16,
            curtain_blur: 16.0,
            curtain_softness: 0.08,
            card_columns: 10,
            card_rows: 6,
            card_depth: 1.0,
            card_rotation: 60.0,
            card_distance: 0.4,
            card_seed: 0,
            burn_raggedness: 0.09,
            burn_char: 0.1,
            burn_embers: 0.03,
            burn_glow: 1.0,
            burn_fire_color: Rgba([255, 122, 26, 255]),
            burn_seed: 0,
            converge_scale: 0.65,
            converge_center_image: false,
            converge_center_scale: 0.4,
            converge_distance: 1.0,
            converge_rotation: 15.0,
            converge_stagger: 0.15,
            converge_border: 0.025,
            converge_border_color: Rgba([255, 255, 255, 255]),
            converge_seed: 0,
            node_graph: None,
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
    fn circular_sweep_entry_exit_and_overlap() {
        let sweep = animation(AnimationKind::CircularSweep, 2.0);
        let none = animation(AnimationKind::None, 0.0);
        for (t, expected) in [(0.0, 0.0), (0.5, 0.25), (2.0, 1.0), (4.0, 1.0)] {
            assert_eq!(
                evaluate(&sweep, &none, &[], t, 4.0).circular_sweep,
                expected
            );
        }
        for (t, expected) in [(0.0, 1.0), (2.0, 1.0), (3.0, 0.5), (4.0, 0.0)] {
            assert_eq!(
                evaluate(&none, &sweep, &[], t, 4.0).circular_sweep,
                expected
            );
        }
        assert_eq!(evaluate(&sweep, &sweep, &[], 1.5, 3.0).circular_sweep, 0.75);

        let mut eased = sweep.clone();
        eased.easing = Easing::EaseInQuad;
        assert_eq!(evaluate(&eased, &none, &[], 1.0, 4.0).circular_sweep, 0.25);
        let fade = animation(AnimationKind::Fade, 2.0);
        let state = evaluate(&sweep, &fade, &[], 3.0, 4.0);
        assert_eq!((state.circular_sweep, state.opacity), (1.0, 0.5));
    }

    #[test]
    fn circular_sweep_sub_animation_modes() {
        let none = animation(AnimationKind::None, 0.0);
        for (mode, expected) in [
            (SubAnimationMode::In, [1.0, 0.0, 0.5, 1.0, 1.0]),
            (SubAnimationMode::Out, [1.0, 1.0, 0.5, 0.0, 0.0]),
            (SubAnimationMode::Pulse, [1.0, 1.0, 0.0, 1.0, 1.0]),
        ] {
            let sub = [sub_animation(AnimationKind::CircularSweep, 1.0, mode)];
            for (t, expected) in [0.5, 1.0, 1.5, 2.0, 2.5].into_iter().zip(expected) {
                assert_eq!(
                    evaluate(&none, &none, &sub, t, 3.0).circular_sweep,
                    expected
                );
            }
        }
    }

    #[test]
    fn circular_sweep_entry_exit_and_progressive_blur() {
        let none = animation(AnimationKind::None, 0.0);
        let mut sweep = animation(AnimationKind::CircularSweep, 2.0);
        sweep.sweep_blur = 12.0;

        for (t, expected) in [(0.0, 0.0), (0.5, 0.25), (1.0, 0.5), (2.0, 1.0), (3.0, 1.0)] {
            let state = evaluate(&sweep, &none, &[], t, 4.0);
            assert!((state.circular_sweep - expected).abs() < 1e-9);
            if t < 2.0 {
                let blur = 12.0 * (1.0 - expected) * (1.0 - expected);
                assert!((state.sweep_image_blur - blur).abs() < 1e-9);
                assert!(!state.sweep_exit);
            } else {
                assert!(state.sweep_image_blur.abs() < 1e-9);
            }
            assert!(state.sweep_backdrop_blur.abs() < 1e-9);
        }
        for (t, expected) in [(2.0, 1.0), (2.5, 0.75), (3.0, 0.5), (4.0, 0.0)] {
            let state = evaluate(&none, &sweep, &[], t, 4.0);
            assert!((state.circular_sweep - expected).abs() < 1e-9);
            if t > 2.0 {
                let blur = 12.0 * expected * expected;
                assert!((state.sweep_backdrop_blur - blur).abs() < 1e-9);
                assert!(state.sweep_exit);
            }
            assert!(state.sweep_image_blur.abs() < 1e-9);
        }
        let mut disabled = sweep;
        disabled.sweep_blur = 0.0;
        let state = evaluate(&none, &disabled, &[], 2.5, 4.0);
        assert!(state.sweep_backdrop_blur.abs() < 1e-9);
    }

    #[test]
    fn sweep_options_follow_the_most_restrictive_animation() {
        let mut entry = animation(AnimationKind::CircularSweep, 2.0);
        entry.sweep_random_start = true;
        entry.sweep_sideways = true;
        entry.sweep_vary_pace = true;
        entry.sweep_wedges = 3;
        entry.sweep_seed = 17;
        entry.sweep_blur = 10.0;
        let mut exit = entry.clone();
        exit.sweep_random_start = false;
        exit.sweep_random_radius = true;
        exit.sweep_sideways = false;
        exit.sweep_vary_pace = false;
        exit.sweep_wedges = 12;
        exit.sweep_seed = 42;
        exit.sweep_blur = 4.0;
        let state = evaluate(&entry, &exit, &[], 1.0, 3.0);
        assert!(state.sweep_sideways);
        assert!(state.sweep_vary_pace);
        assert_eq!(state.sweep_wedges, 3);
        assert_eq!(
            (
                state.circular_sweep,
                state.sweep_random_start,
                state.sweep_seed
            ),
            (0.5, true, 17)
        );
        assert!((state.sweep_image_blur - 2.5).abs() < 1e-9);
        assert!(state.sweep_backdrop_blur.abs() < 1e-9);
        let state = evaluate(&entry, &exit, &[], 2.0, 3.0);
        assert!(!state.sweep_sideways);
        assert!(!state.sweep_vary_pace);
        assert_eq!(state.sweep_wedges, 12);
        assert_eq!(
            (
                state.circular_sweep,
                state.sweep_random_radius,
                state.sweep_seed
            ),
            (0.5, true, 42)
        );
        assert!((state.sweep_backdrop_blur - 1.0).abs() < 1e-9);
        assert!(state.sweep_image_blur.abs() < 1e-9);
        let sub = [ResolvedSubAnimation {
            start: 1.0,
            mode: SubAnimationMode::In,
            animation: exit,
        }];
        let none = animation(AnimationKind::None, 0.0);
        let state = evaluate(&none, &none, &sub, 2.0, 4.0);
        assert_eq!(
            (
                state.circular_sweep,
                state.sweep_random_radius,
                state.sweep_seed
            ),
            (0.5, true, 42)
        );
    }

    #[test]
    fn sweep_direction_follows_winning_animation_and_out_sub_animation() {
        let sweep = animation(AnimationKind::CircularSweep, 2.0);
        let none = animation(AnimationKind::None, 0.0);
        assert!(!evaluate(&sweep, &none, &[], 1.0, 3.0).sweep_exit);
        assert!(evaluate(&none, &sweep, &[], 2.0, 3.0).sweep_exit);
        let sub = [ResolvedSubAnimation {
            start: 0.0,
            mode: SubAnimationMode::Out,
            animation: sweep,
        }];
        assert!(evaluate(&none, &none, &sub, 1.0, 3.0).sweep_exit);
    }

    #[test]
    fn break_away_entry_exit_and_options() {
        let mut break_away = animation(AnimationKind::BreakAway, 2.0);
        break_away.break_columns = 3;
        break_away.break_rows = 5;
        break_away.break_distance = 0.9;
        break_away.break_rotation = 45.0;
        break_away.break_seed = 99;
        let none = animation(AnimationKind::None, 0.0);

        for (t, expected) in [(0.0, 1.0), (1.0, 0.5), (2.0, 0.0), (3.0, 0.0)] {
            let state = evaluate(&break_away, &none, &[], t, 4.0);
            assert!((state.break_away - expected).abs() < 1e-9);
        }
        let state = evaluate(&break_away, &none, &[], 1.0, 4.0);
        assert_eq!(
            (state.break_columns, state.break_rows, state.break_seed),
            (3, 5, 99)
        );
        assert!((state.break_distance - 0.9).abs() < 1e-6);
        assert!((state.break_rotation - 45.0).abs() < 1e-6);

        for (t, expected) in [(2.0, 0.0), (3.0, 0.5), (4.0, 1.0)] {
            let state = evaluate(&none, &break_away, &[], t, 4.0);
            assert!((state.break_away - expected).abs() < 1e-9);
        }
    }

    #[test]
    fn break_away_sub_animation_modes() {
        let none = animation(AnimationKind::None, 0.0);
        for (mode, expected) in [
            (SubAnimationMode::In, [0.0, 1.0, 0.5, 0.0, 0.0]),
            (SubAnimationMode::Out, [0.0, 0.0, 0.5, 1.0, 1.0]),
            (SubAnimationMode::Pulse, [0.0, 0.0, 1.0, 0.0, 0.0]),
        ] {
            let sub = [sub_animation(AnimationKind::BreakAway, 1.0, mode)];
            for (t, expected) in [0.5, 1.0, 1.5, 2.0, 2.5].into_iter().zip(expected) {
                assert!((evaluate(&none, &none, &sub, t, 3.0).break_away - expected).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn liquid_transitions_entry_exit_and_options() {
        let none = animation(AnimationKind::None, 0.0);
        let mut streaks = animation(AnimationKind::LiquidStreaks, 2.0);
        streaks.streak_count = 7;
        streaks.streak_angle = 35.0;
        streaks.streak_seed = 99;
        for (t, expected) in [(0.0, 0.0), (0.5, 0.25), (1.0, 0.5), (2.0, 1.0), (3.0, 1.0)] {
            let state = evaluate(&streaks, &none, &[], t, 4.0);
            assert!((state.liquid_streaks - expected).abs() < 1e-9);
            assert_eq!(state.liquid_drops, 1.0);
        }
        let state = evaluate(&streaks, &none, &[], 1.0, 4.0);
        assert_eq!(
            (state.streak_count, state.streak_angle, state.streak_seed),
            (7, 35.0, 99)
        );
        for (t, expected) in [(0.0, 1.0), (2.0, 1.0), (3.0, 0.5), (4.0, 0.0)] {
            let state = evaluate(&none, &streaks, &[], t, 4.0);
            assert!((state.liquid_streaks - expected).abs() < 1e-9);
        }
        let exit_state = evaluate(&none, &streaks, &[], 3.0, 4.0);
        assert_eq!(
            (
                exit_state.streak_count,
                exit_state.streak_angle,
                exit_state.streak_seed
            ),
            (7, 35.0, 99)
        );

        let mut drops = animation(AnimationKind::LiquidDrops, 2.0);
        drops.drop_count = 9;
        drops.drop_size = 0.4;
        drops.drop_seed = 77;
        for (t, expected) in [(0.0, 0.0), (1.0, 0.5), (2.0, 1.0)] {
            let state = evaluate(&drops, &none, &[], t, 4.0);
            assert!((state.liquid_drops - expected).abs() < 1e-9);
            assert_eq!(state.liquid_streaks, 1.0);
        }
        let state = evaluate(&drops, &none, &[], 1.0, 4.0);
        assert_eq!(
            (state.drop_count, state.drop_size, state.drop_seed),
            (9, 0.4, 77)
        );
        for (t, expected) in [(0.0, 1.0), (2.0, 1.0), (3.0, 0.5), (4.0, 0.0)] {
            let state = evaluate(&none, &drops, &[], t, 4.0);
            assert!((state.liquid_drops - expected).abs() < 1e-9);
        }
    }

    #[test]
    fn liquid_swirl_transition_and_options() {
        let none = animation(AnimationKind::None, 0.0);
        let mut swirl = animation(AnimationKind::LiquidSwirl, 2.0);
        swirl.swirl_count = 9;
        swirl.swirl_twist = -2.5;
        swirl.swirl_seed = 123;
        for (t, expected) in [(0.0, 0.0), (0.5, 0.25), (1.0, 0.5), (2.0, 1.0), (3.0, 1.0)] {
            let state = evaluate(&swirl, &none, &[], t, 4.0);
            assert!((state.liquid_swirl - expected).abs() < 1e-9);
            assert_eq!(state.liquid_streaks, 1.0);
            assert_eq!(state.liquid_drops, 1.0);
        }
        let state = evaluate(&swirl, &none, &[], 1.0, 4.0);
        assert_eq!(
            (state.swirl_count, state.swirl_twist, state.swirl_seed),
            (9, -2.5, 123)
        );
        for (t, expected) in [(0.0, 1.0), (2.0, 1.0), (3.0, 0.5), (4.0, 0.0)] {
            let state = evaluate(&none, &swirl, &[], t, 4.0);
            assert!((state.liquid_swirl - expected).abs() < 1e-9);
        }
        let exit_state = evaluate(&none, &swirl, &[], 3.0, 4.0);
        assert_eq!(
            (
                exit_state.swirl_count,
                exit_state.swirl_twist,
                exit_state.swirl_seed
            ),
            (9, -2.5, 123)
        );
    }

    #[test]
    fn liquid_transitions_support_sub_animation_modes() {
        let none = animation(AnimationKind::None, 0.0);
        for kind in [
            AnimationKind::LiquidStreaks,
            AnimationKind::LiquidDrops,
            AnimationKind::LiquidSwirl,
        ] {
            let read = |state: &AnimationState| match kind {
                AnimationKind::LiquidStreaks => state.liquid_streaks,
                AnimationKind::LiquidDrops => state.liquid_drops,
                AnimationKind::LiquidSwirl => state.liquid_swirl,
                _ => unreachable!(),
            };
            for (mode, expected) in [
                (SubAnimationMode::In, [1.0, 0.0, 0.5, 1.0, 1.0]),
                (SubAnimationMode::Out, [1.0, 1.0, 0.5, 0.0, 0.0]),
                (SubAnimationMode::Pulse, [1.0, 1.0, 0.0, 1.0, 1.0]),
            ] {
                let sub = [sub_animation(kind, 1.0, mode)];
                for (t, expected) in [0.5, 1.0, 1.5, 2.0, 2.5].into_iter().zip(expected) {
                    let state = evaluate(&none, &none, &sub, t, 3.0);
                    assert!(
                        (read(&state) - expected).abs() < 1e-9,
                        "{kind:?} {mode:?} at {t}: expected {expected}, got {state:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn pixel_transition_entry_exit_and_sub_animation_modes() {
        let none = animation(AnimationKind::None, 0.0);
        let mut pixel = animation(AnimationKind::Pixel, 2.0);
        pixel.pixel_width = 24;
        pixel.pixel_height = 12;
        for (t, expected) in [(0.0, 0.0), (0.5, 0.25), (1.0, 0.5), (2.0, 1.0), (3.0, 1.0)] {
            let state = evaluate(&pixel, &none, &[], t, 4.0);
            assert!((state.pixel - expected).abs() < 1e-9);
        }
        let state = evaluate(&pixel, &none, &[], 1.0, 4.0);
        assert_eq!((state.pixel_width, state.pixel_height), (24, 12));
        for (t, expected) in [(0.0, 1.0), (2.0, 1.0), (3.0, 0.5), (4.0, 0.0)] {
            let state = evaluate(&none, &pixel, &[], t, 4.0);
            assert!((state.pixel - expected).abs() < 1e-9);
        }
        let exit_state = evaluate(&none, &pixel, &[], 3.0, 4.0);
        assert_eq!((exit_state.pixel_width, exit_state.pixel_height), (24, 12));

        for (mode, expected) in [
            (SubAnimationMode::In, [1.0, 0.0, 0.5, 1.0, 1.0]),
            (SubAnimationMode::Out, [1.0, 1.0, 0.5, 0.0, 0.0]),
            (SubAnimationMode::Pulse, [1.0, 1.0, 0.0, 1.0, 1.0]),
        ] {
            let sub = [sub_animation(AnimationKind::Pixel, 1.0, mode)];
            for (t, expected) in [0.5, 1.0, 1.5, 2.0, 2.5].into_iter().zip(expected) {
                let state = evaluate(&none, &none, &sub, t, 3.0);
                assert!(
                    (state.pixel - expected).abs() < 1e-9,
                    "{mode:?} at {t}: expected {expected}, got {}",
                    state.pixel
                );
            }
        }
    }

    #[test]
    fn curtain_entry_exit_and_progressive_blur() {
        let none = animation(AnimationKind::None, 0.0);
        let mut curtain = animation(AnimationKind::Curtain, 2.0);
        curtain.direction = Direction::Right;
        curtain.curtain_blur = 12.0;
        curtain.curtain_softness = 0.2;

        for (t, expected) in [(0.0, 0.0), (0.5, 0.25), (1.0, 0.5), (2.0, 1.0), (3.0, 1.0)] {
            let state = evaluate(&curtain, &none, &[], t, 4.0);
            assert!((state.curtain - expected).abs() < 1e-9);
            if t < 2.0 {
                let blur = 12.0 * (1.0 - expected) * (1.0 - expected);
                assert!((state.curtain_image_blur - blur).abs() < 1e-9);
                assert_eq!(state.curtain_direction, Direction::Right);
                assert!((state.curtain_softness - 0.2).abs() < 1e-6);
                assert!(!state.curtain_exit);
            }
            assert!(state.curtain_backdrop_blur.abs() < 1e-9);
        }
        for (t, expected) in [(2.0, 1.0), (2.5, 0.75), (3.0, 0.5), (4.0, 0.0)] {
            let state = evaluate(&none, &curtain, &[], t, 4.0);
            assert!((state.curtain - expected).abs() < 1e-9);
            let blur = 12.0 * expected * expected;
            if t > 2.0 {
                assert!((state.curtain_backdrop_blur - blur).abs() < 1e-9);
                assert_eq!(state.curtain_direction, Direction::Right);
                assert!((state.curtain_softness - 0.2).abs() < 1e-6);
                assert!(state.curtain_exit);
            }
            assert!(state.curtain_image_blur.abs() < 1e-9);
        }
    }

    #[test]
    fn curtain_sub_animation_modes() {
        let none = animation(AnimationKind::None, 0.0);
        for (mode, expected) in [
            (SubAnimationMode::In, [1.0, 0.0, 0.5, 1.0, 1.0]),
            (SubAnimationMode::Out, [1.0, 1.0, 0.5, 0.0, 0.0]),
            (SubAnimationMode::Pulse, [1.0, 1.0, 0.0, 1.0, 1.0]),
        ] {
            let sub = [sub_animation(AnimationKind::Curtain, 1.0, mode)];
            for (t, expected) in [0.5, 1.0, 1.5, 2.0, 2.5].into_iter().zip(expected) {
                let state = evaluate(&none, &none, &sub, t, 3.0);
                assert!(
                    (state.curtain - expected).abs() < 1e-9,
                    "{mode:?} at {t}: expected {expected}, got {}",
                    state.curtain
                );
            }
        }
    }

    #[test]
    fn card_wipe_entry_exit_and_sub_animation_modes() {
        let none = animation(AnimationKind::None, 0.0);
        let mut card = animation(AnimationKind::CardWipe, 2.0);
        card.card_columns = 7;
        card.card_rows = 5;
        card.card_depth = 1.5;
        card.card_rotation = 45.0;
        card.card_distance = 0.25;
        card.direction = Direction::Right;
        card.card_seed = 11;

        for (t, expected) in [(0.0, 0.0), (0.5, 0.25), (1.0, 0.5), (2.0, 1.0), (3.0, 1.0)] {
            let state = evaluate(&card, &none, &[], t, 4.0);
            assert!((state.card_wipe - expected).abs() < 1e-9);
            if t < 2.0 {
                assert_eq!(state.card_columns, 7);
                assert_eq!(state.card_rows, 5);
                assert!((state.card_depth - 1.5).abs() < 1e-9);
                assert!((state.card_rotation - 45.0).abs() < 1e-9);
                assert!((state.card_distance - 0.25).abs() < 1e-9);
                assert_eq!(state.card_direction, Direction::Right);
                assert_eq!(state.card_seed, 11);
            }
        }
        for (t, expected) in [(0.0, 1.0), (2.0, 1.0), (3.0, 0.5), (4.0, 0.0)] {
            let state = evaluate(&none, &card, &[], t, 4.0);
            assert!((state.card_wipe - expected).abs() < 1e-9);
        }
        let exit_state = evaluate(&none, &card, &[], 3.0, 4.0);
        assert_eq!(exit_state.card_columns, 7);
        assert_eq!(exit_state.card_direction, Direction::Right);

        for (mode, expected) in [
            (SubAnimationMode::In, [1.0, 0.0, 0.5, 1.0, 1.0]),
            (SubAnimationMode::Out, [1.0, 1.0, 0.5, 0.0, 0.0]),
            (SubAnimationMode::Pulse, [1.0, 1.0, 0.0, 1.0, 1.0]),
        ] {
            let sub = [sub_animation(AnimationKind::CardWipe, 1.0, mode)];
            for (t, expected) in [0.5, 1.0, 1.5, 2.0, 2.5].into_iter().zip(expected) {
                let state = evaluate(&none, &none, &sub, t, 3.0);
                assert!(
                    (state.card_wipe - expected).abs() < 1e-9,
                    "{mode:?} at {t}: expected {expected}, got {}",
                    state.card_wipe
                );
            }
        }
    }

    #[test]
    fn burn_entry_exit_and_sub_animation_modes() {
        let none = animation(AnimationKind::None, 0.0);
        let mut burn = animation(AnimationKind::Burn, 2.0);
        burn.direction = Direction::Up;
        burn.burn_raggedness = 0.14;
        burn.burn_char = 0.22;
        burn.burn_embers = 0.06;
        burn.burn_glow = 1.5;
        burn.burn_fire_color = Rgba([0, 128, 255, 255]);
        burn.burn_seed = 17;

        for (t, expected) in [(0.0, 0.0), (0.5, 0.25), (1.0, 0.5), (2.0, 1.0), (3.0, 1.0)] {
            let state = evaluate(&burn, &none, &[], t, 4.0);
            assert!((state.burn - expected).abs() < 1e-9);
            if t > 0.0 && t < 2.0 {
                assert!(!state.burn_exit);
                assert_eq!(state.burn_direction, Direction::Up);
                assert!((state.burn_raggedness - 0.14).abs() < 1e-6);
                assert!((state.burn_char - 0.22).abs() < 1e-6);
                assert!((state.burn_embers - 0.06).abs() < 1e-6);
                assert!((state.burn_glow - 1.5).abs() < 1e-6);
                assert_eq!(state.burn_fire_color, Rgba([0, 128, 255, 255]));
                assert_eq!(state.burn_seed, 17);
            }
        }
        for (t, expected) in [(0.0, 1.0), (2.0, 1.0), (2.5, 0.75), (3.0, 0.5), (4.0, 0.0)] {
            let state = evaluate(&none, &burn, &[], t, 4.0);
            assert!((state.burn - expected).abs() < 1e-9);
            if t > 2.0 && t < 4.0 {
                assert!(state.burn_exit);
                assert_eq!(state.burn_direction, Direction::Up);
                assert_eq!(state.burn_fire_color, Rgba([0, 128, 255, 255]));
                assert_eq!(state.burn_seed, 17);
            }
        }
        let exit_state = evaluate(&none, &burn, &[], 3.0, 4.0);
        assert!(exit_state.burn_exit);
        assert_eq!(exit_state.burn_direction, Direction::Up);

        for (mode, expected) in [
            (SubAnimationMode::In, [1.0, 0.0, 0.5, 1.0, 1.0]),
            (SubAnimationMode::Out, [1.0, 1.0, 0.5, 0.0, 0.0]),
            (SubAnimationMode::Pulse, [1.0, 1.0, 0.0, 1.0, 1.0]),
        ] {
            let sub = [sub_animation(AnimationKind::Burn, 1.0, mode)];
            for (t, expected) in [0.5, 1.0, 1.5, 2.0, 2.5].into_iter().zip(expected) {
                let state = evaluate(&none, &none, &sub, t, 3.0);
                assert!(
                    (state.burn - expected).abs() < 1e-9,
                    "{mode:?} at {t}: expected {expected}, got {}",
                    state.burn
                );
            }
        }
    }

    #[test]
    fn corner_converge_entry_exit_and_sub_animation_modes() {
        let none = animation(AnimationKind::None, 0.0);
        let mut converge = animation(AnimationKind::CornerConverge, 2.0);
        converge.converge_scale = 0.5;
        converge.converge_center_image = true;
        converge.converge_center_scale = 0.25;
        converge.converge_distance = 1.4;
        converge.converge_rotation = 40.0;
        converge.converge_stagger = 0.25;
        converge.converge_border = 0.05;
        converge.converge_border_color = Rgba([0, 255, 0, 255]);
        converge.converge_seed = 23;

        for (t, expected) in [(0.0, 0.0), (0.5, 0.25), (1.0, 0.5), (2.0, 1.0), (3.0, 1.0)] {
            let state = evaluate(&converge, &none, &[], t, 4.0);
            assert!((state.corner_converge - expected).abs() < 1e-9);
            if t > 0.0 && t < 2.0 {
                assert!((state.converge_scale - 0.5).abs() < 1e-6);
                assert!(state.converge_center_image);
                assert!((state.converge_center_scale - 0.25).abs() < 1e-6);
                assert!(!state.converge_exit);
                assert!((state.converge_distance - 1.4).abs() < 1e-6);
                assert!((state.converge_rotation - 40.0).abs() < 1e-6);
                assert!((state.converge_stagger - 0.25).abs() < 1e-6);
                assert!((state.converge_border - 0.05).abs() < 1e-6);
                assert_eq!(state.converge_border_color, Rgba([0, 255, 0, 255]));
                assert_eq!(state.converge_seed, 23);
            }
        }
        for (t, expected) in [(0.0, 1.0), (2.0, 1.0), (2.5, 0.75), (3.0, 0.5), (4.0, 0.0)] {
            let state = evaluate(&none, &converge, &[], t, 4.0);
            assert!((state.corner_converge - expected).abs() < 1e-9);
            if t > 2.0 && t < 4.0 {
                assert_eq!(state.converge_seed, 23);
                assert!((state.converge_scale - 0.5).abs() < 1e-6);
                assert!(state.converge_center_image);
                assert!((state.converge_center_scale - 0.25).abs() < 1e-6);
                assert!(state.converge_exit);
            }
        }

        // Overlapping converge animations keep the least settled state.
        let mut shorter_exit = converge.clone();
        shorter_exit.duration = 1.0;
        shorter_exit.converge_seed = 99;
        let state = evaluate(&converge, &shorter_exit, &[], 1.5, 2.0);
        assert!((state.corner_converge - 0.5).abs() < 1e-9);
        assert_eq!(state.converge_seed, 99);

        for (mode, expected) in [
            (SubAnimationMode::In, [1.0, 0.0, 0.5, 1.0, 1.0]),
            (SubAnimationMode::Out, [1.0, 1.0, 0.5, 0.0, 0.0]),
            (SubAnimationMode::Pulse, [1.0, 1.0, 0.0, 1.0, 1.0]),
        ] {
            let sub = [sub_animation(AnimationKind::CornerConverge, 1.0, mode)];
            for (t, expected) in [0.5, 1.0, 1.5, 2.0, 2.5].into_iter().zip(expected) {
                let state = evaluate(&none, &none, &sub, t, 3.0);
                assert!(
                    (state.corner_converge - expected).abs() < 1e-9,
                    "{mode:?} at {t}: expected {expected}, got {}",
                    state.corner_converge
                );
            }
        }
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
