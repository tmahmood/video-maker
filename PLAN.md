# Plan

This file tracks change requests and their status so work can be resumed
immediately.

Status values: `planned`, `in progress`, `done`, `blocked`.

## Change requests

### CR-001 — Global image effects

- **Status:** done (merged in `c6c7a09`)
- **Request:** add a usrcfg option for a global image effect applied to every
  image, on top of image-specific effects.
- **Implementation:** top-level `[effects]` section; resolved as
  `ResolvedConfig.global_effects`; applied after `[images.effects]` in
  `render::prepare_image`.
- **Verification:** unit + integration tests, clippy, rustdoc, real CLI render.

### CR-002 — Sub-animations with image-relative timing

- **Status:** done (`feature/sub-animations`)
- **Request:** allow additional sub-animations under an individual image
  section; the time is specified relative to that image's start time.
- **Design:**
  - New repeated section `[[images.sub_animations]]` (alias
    `[[images.animations]]`).
  - Required `start` in seconds, relative to the image's slot start.
  - Animation keys are the same as entry/exit (`type`, `duration`, `easing`,
    `direction`, `scale`, `degrees`, `distance`).
  - `type` is required for sub-animations.
  - Optional `mode`: `pulse` (default), `in`, or `out`.
    - `pulse`: identity → effect → identity during the window.
    - `in`: effect start state → identity during the window (entry-like).
    - `out`: identity → effect end state, holding after the window.
  - `start + duration` is clamped to the image slot; sub-animations starting at
    or after the end of the image are skipped with a warning.
  - Multiple active sub-animations combine with entry/exit using the existing
    additive/multiplicative state composition.
- **Implementation:**
  - `SubAnimationConfig`, `SubAnimationMode`, `ResolvedSubAnimation` in
    `src/config.rs`; `ResolvedImage.sub_animations`; validated by
    `resolve_sub_animations`.
  - `animation::evaluate` takes the sub-animation slice and adds `pulse`, `in`
    and `out` handling (`apply_pulse` for the emphasis mode).
  - Re-exported from `src/lib.rs`; `init` hints, README and crate docs updated.
- **Tasks:**
  - [x] Add config types and resolution.
  - [x] Add `pulse` evaluation to the animation engine.
  - [x] Wire into `ResolvedImage` and preview/render paths.
  - [x] Update generated `init` hints, README and crate docs.
  - [x] Add unit/integration tests for relative timing, modes and rendering.
  - [x] Run fmt, clippy, tests, rustdoc; then merge to `main`.
- **Verification:** 38 unit tests + 5 integration tests, clippy `-D warnings`,
  rustdoc with warnings denied, and a real CLI render with two sub-animations
  verified with `ffprobe`.

### CR-003 — Crossfade between image slots

- **Status:** in progress (`feature/crossfade`; implementation verified, merge pending)
- **Request:** add a crossfade between image slots, with a usrcfg option to
  enable it.
- **Design:**
  - New optional top-level `[transition]` section in the usrcfg.
  - `crossfade` accepts either a boolean or a number:
    - `true` enables it with the application default duration,
    - `false` disables it; omission inherits the application default (off by default),
    - a number sets the duration in seconds (`0` disables).
  - Optional `easing` for the blend curve, defaulting to the app config.
  - Crossfade is a true overlap: the incoming image's first N frames are
    rendered on top of the outgoing image's last N frames, so the total video
    gets shorter by the sum of the crossfades.
  - Each transition is clamped to half the shorter adjacent image slot so
    transitions cannot overlap each other and at most two images are blended at
    once.
  - The blend is done on two full canvases rendered over the background, so
    `contain` letterboxing fades correctly.
  - App config gains `defaults.crossfade` (bool, default false),
    `defaults.crossfade_duration` (default 0.5) and `defaults.crossfade_easing`
    (default `linear`).
  - The single-image preview API stays image-local (no crossfade).
- **Tasks:**
  - [x] Add transition config types, app defaults and resolution.
  - [x] Add frame-level transition timing to `ResolvedConfig`.
  - [x] Restructure the render loop to overlap and blend adjacent slots.
  - [x] Update `init` hints, README, crate docs and example app config.
  - [x] Add unit/integration tests and a real end-to-end render check.
  - [x] Run fmt, clippy, tests and rustdoc.
  - [ ] Commit and merge to `main` (pending user authorization to commit).
- **Verification:** 47 unit tests, 6 integration tests including an ffmpeg
  render checked with ffprobe, and 1 doctest; fmt, clippy and rustdoc pass.

## Known follow-ups / ideas

- Optional audio track.
- Animated effects (effects that change over time).
