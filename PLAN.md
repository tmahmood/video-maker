# Plan

This file tracks change requests and their status so work can be resumed
immediately.

Status values: `planned`, `in progress`, `done`, `blocked`, `removed`.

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

### CR-004 — Circular sweep animation

- **Status:** done (`feature/circular-sweep`; uncommitted, merge pending authorization)
- **Request:** reveal an image with a circular drawing animation. The user
  clarified that this is a single sweep around the center.
- **Design:** `circular-sweep` rotates clockwise from the upward radius and
  reveals the whole rectangular image, with existing timing and easing.
- **Implementation:** animation state and rendering support entry, exit and
  sub-animations, including composition with other transforms.
- **Verification:** 51 unit tests, 7 integration tests, 1 doctest; fmt,
  clippy and rustdoc pass. Preview tests verify clockwise reveal and corners.

### CR-005 — Random circular sweep variation

- **Status:** done (`feature/random-sweep`; uncommitted, merge pending authorization)
- **Request:** allow circular drawing to start at random angles with different
  random radial lengths, while completing the image.
- **Design:** opt-in seeded starting angle and jagged growing edge; deterministic
  across frames and previews, with a fully revealed endpoint.
- **Implementation:** configurable random angle, jagged radius and optional
  seed for entry, exit and sub-animations; defaults preserve the original sweep.
- **Verification:** 53 unit tests, 8 integration tests and 1 doctest pass;
  formatting, clippy, rustdoc and diff checks pass.

### CR-006 — Random circular-sweep exit angle

- **Status:** done (`feature/random-exit-sweep`; uncommitted, merge pending authorization).
- **Request:** use a random sweep angle for the image exit too.
- **Implementation:** circular-sweep exits default to a seeded random angle;
  an explicit `sweep_random_start = false` retains the fixed angle.
- **Verification:** 53 unit tests, 9 integration tests and 1 doctest pass;
  formatting, clippy and diff checks pass.

### CR-007 — Fewer sweep edges and disjoint exit segments

- **Status:** done (`feature/disjoint-sweep-exit`; uncommitted, merge pending authorization).
- **Request:** use fewer radial segments and separate exit wedges with gaps.
- **Design:** eight radial segments; widening exit gaps preserve full and empty endpoints.
- **Verification:** 55 unit tests, 10 integration tests and 1 doctest pass;
  formatting, clippy and diff checks pass.

### CR-008 — Sideways wedge growth

- **Status:** done (`feature/sideways-sweep`; uncommitted, merge pending authorization).
- **Request:** add an option to widen circular-sweep wedges sideways rather than grow outward.
- **Implementation:** `sweep_sideways` widens eight full-radius wedges; seeded random radius varies their growth rates.
- **Verification:** 57 unit tests, 11 integration tests and 1 doctest pass; formatting, clippy and diff checks pass.

### CR-009 — Configurable sweep wedges

- **Status:** done (`feature/custom-wedges`; uncommitted, merge pending authorization).
- **Request:** allow the number of circular-sweep wedges to be customized.
- **Implementation:** `sweep_wedges` is a positive integer, defaulting to eight.
- **Verification:** 58 unit tests, 12 integration tests and 1 doctest pass; formatting, clippy and diff checks pass.

### CR-010 — Single-line random sweep growth

- **Status:** done (`feature/single-line-sweep`; uncommitted, merge pending authorization).
- **Request:** start the sweep from a single line and grow randomly from there.
- **Design:** `sweep_sideways` grows seeded radial bands sideways from one line; `sweep_random_radius` independently controls random outward lengths, and both can be combined.
- **Verification:** 58 unit tests, 12 integration tests and 1 doctest pass; formatting, clippy and diff checks pass.

### CR-011 — User configuration schema

- **Status:** done (`feature/usrcfg-schema`; uncommitted, merge pending authorization).
- **Request:** generate a schema for `usrcfg` and keep it current as configuration changes.
- **Design:** derive JSON Schema from Serde configuration types, provide a regeneration command, and fail a test if the checked-in schema drifts.
- **Verification:** 58 unit tests, 12 render integration tests, 2 schema tests and 1 doctest pass; formatting, Clippy and diff checks pass.
- **Limitation:** semantic validation remains in the application.

### CR-012 — Include Serde aliases in user configuration schema

- **Status:** done (`feature/usrcfg-schema-aliases`; uncommitted, merge pending authorization).
- **Request:** include Serde aliases in the generated user configuration schema.
- **Design:** describe `global_effects` and `animations` with the same schemas as their canonical names, and reject duplicate names; update schema transforms when aliases change.
- **Verification:** schema regression tests cover aliases, duplicate names, and synchronization.

### CR-013 — Different wedge growth rates

- **Status:** done (`feature/wedge-pacing`; uncommitted, unmerged).
- **Request:** make the wedges grow at different paces.
- **Design:** opt-in `sweep_vary_pace` gives angular wedges seeded outward rates while preserving the original sweep by default and the single-line start.
- **Verification:** 60 unit tests, 15 integration tests, and 1 doctest pass; formatting, Clippy, and diff checks pass.

### CR-014 — Default sweep variations

- **Status:** done (`feature/sweep-default-variation`; uncommitted, unmerged).
- **Request:** enable wedge pacing, random starting angle, and random radius by default.
- **Design:** apply defaults to entries, exits, and sub-animations; preserve explicit overrides and radius precedence.
- **Verification:** 62 unit tests, 15 integration tests, and 1 doctest pass; formatting, Clippy, and diff checks pass.

### CR-015 — Next image as transition backdrop

- **Status:** done (merged to `main`).
- **Request:** when transitioning from one image to another, use the next image
  as the background instead of the configured background colour, including
  entry/exit reveals without a crossfade.
- **Design:**
  - Each image is composited over the next image fitted with `cover` and sharp,
    so the configured background is not exposed during reveals.
  - The last image keeps the configured background because it has no next image.
  - The backdrop includes the next image's own and global effects.
  - The single-image preview API uses the same backdrop as the render loop.
- **Implementation:**
  - `PreparedImage` holds the configured-fit foreground and the cover-fit
    backdrop, produced from one decode.
  - `prepared_pair` loads the current image and its next-image backdrop.
  - `render_frame_with_backdrop` fills the canvas with the background colour and
    composites the optional backdrop before the animated image.
  - Refined by CR-017: the backdrop is now shown only during the exit animation,
    not during entry.
- **Verification:** 63 unit tests, 13 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`) and rustdoc with warnings
  denied pass. A real CLI render confirmed the first image's letterbox shows the
  next image while the last image keeps the configured background.

### CR-016 — Built-in web UI for sessions

- **Status:** done (merged to `main`).
- **Request:** build a simple, mobile-friendly web UI to add images and
  customise the usrcfg, with the server built into the app. Save sessions in
  SQLite so the last sessions can be listed and resumed.
- **Design:**
  - `animation_builder serve [--bind] [--port] [--data-dir]` starts an embedded
    axum server serving one self-contained HTML page.
  - SQLite (`rusqlite`, bundled) stores session id, name, JSON usrcfg,
    image count, timestamps and the last rendered video file.
  - Each session gets `<data-dir>/sessions/<id>/` with `images/`, a generated
    `usrcfg.toml` and rendered output.
  - Uploaded images are sanitised to supported extensions and unique names;
    config paths are rewritten to `images/<name>` so they cannot escape the
    session directory.
  - The UI exposes output settings, crossfade, global and per-image effects,
    duration/fit, entry/exit animations and sub-animations. Reordering happens
    client-side and is saved with the config.
  - Rendering reuses `Engine::render_user_config` on a blocking worker; the
    rendered video is streamed back with byte-range support for in-browser
    preview, seeking and download.
  - JSON API under `/api/sessions`: create/list/get/update/delete, image
    upload/delete/serve, usrcfg export, render and video streaming.
- **Implementation:**
  - New `src/web.rs` and embedded `src/web/index.html`.
  - `web` module exported as `serve_web` / `WebOptions`.
  - `Serve` subcommand in `src/main.rs`.
  - SQLite dependencies added: axum, tokio, tokio-util, rusqlite, uuid,
    mime_guess.
- **Verification:** 68 unit tests, 13 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`) and embedded JS syntax check
  pass. Live API smoke test covered create, upload, update, render (18-frame
  MP4), usrcfg export, list, delete and HTTP byte-range video streaming, plus
  400 responses for invalid uploads and configs. A headless Chromium run
  exercised the UI: session list, opening the editor, thumbnail, save, adding a
  sub-animation, rendering, in-browser video playback and the video badge.

### CR-017 — Show the next-image backdrop only during exit

- **Status:** done (merged to `main`).
- **Request:** the next image should only be visible during the current
  image's exit animation, not on its entry animation.
- **Design:**
  - The cover-fit next-image backdrop is composited only while the current
    image's exit animation is running (`t >= duration - exit.duration` and the
    exit is active).
  - Entry animations and the hold between entry and exit use the configured
    background colour, so a next image no longer leaks into an entry reveal or
    letterbox before the exit starts.
  - An image with no exit animation never shows a backdrop; the last image
    keeps the background because it has no next image.
  - The same rule is applied to the main render loop, the crossfade overlap
    canvas and `render_preview_frame`.
- **Implementation:**
  - New `shows_exit_backdrop` helper in `src/render.rs`; `prepared_pair` is only
    asked for the next image once the exit window opens.
  - README transition notes and render pipeline description updated.
  - Integration test replaced with entry/hold/exit pixel checks.
- **Verification:** 68 unit tests, 13 integration tests, 3 schema tests and 1
  doctest pass; formatting and Clippy (`-D warnings`) pass. A CLI render of a
  two-image usrcfg confirmed the `contain` letterbox keeps the background colour
  during entry and hold (frames 1 and 5) and shows the next image only from the
  exit animation onwards (frames 8 and 9).

### CR-018 — Size the video from the first image

- **Status:** done (merged to `main`).
- **Request:** set the video size from the first image, both for the generated
  usrcfg and in the web UI.
- **Design:**
  - `animation_builder init` writes `output.width`/`output.height` from the
    first image in natural sort order instead of the application defaults.
  - In the web UI, uploading the first image of an empty session sets the
    canvas size to that image's pixel dimensions. Later uploads do not resize
    the session, and the fields remain editable.
  - Uploaded dimensions are read from the image header, so no full decode is
    needed to size the session.
  - `resolve` still fills omitted dimensions from the application config for
    hand-written usrcfgs; generated usrcfgs now carry explicit sizes.
- **Implementation:**
  - `UserConfig::generate_from_directory` reads the first image's dimensions
    and writes them into `[output]`.
  - `src/web.rs` gains `image_dimensions` and `apply_first_image_size`; the
    upload handler applies the size before appending the image.
  - Unit and integration tests updated; README documents the behaviour.
- **Verification:** 70 unit tests, 13 integration tests, 3 schema tests and 1
  doctest pass; formatting and Clippy (`-D warnings`) pass. CLI `init` on
  `1.png` (20x20), `2.png` (40x30) and `10.png` (64x48) wrote a 20x20 usrcfg
  and rendered a 20x20 MP4. The web API sized a new session to 160x90 from its
  first upload, kept 160x90 after a second 300x100 upload, and rendered a
  160x90 MP4.

### CR-019 — Circular-sweep options in the web UI

- **Status:** done (merged to `main`).
- **Request:** add configuration options for circular-sweep in the web UI.
- **Design:**
  - Entry, exit and sub-animation editors show a "Circular sweep" section only
    while the animation type is `circular-sweep`.
  - Exposed fields: random start, random radius, sideways growth and vary pace
    as Default/On/Off selects (so omitted values keep the app defaults), plus
    wedges (minimum 1) and an optional seed (minimum 0).
  - Switching to another type hides the section without discarding its values,
    so switching back restores them.
- **Implementation:**
  - New `integerControl`, `booleanControl` and `sweepOptionsEditor` helpers in
    `src/web/index.html`; the type selects call `sync()` to toggle the section.
  - The circular-sweep section is appended to both animation boxes and each
    sub-animation row, with a small separator style.
- **Verification:** JavaScript syntax check and a headless Chromium run passed:
  the defaults were hidden, entry/exit/sub-animation sweeps were configured,
  saved and confirmed through the API, the section hid and restored across type
  changes, a render succeeded, and the values reappeared after reloading the
  page. 70 unit tests, 13 integration tests, 3 schema tests and 1 doctest pass;
  formatting and Clippy (`-D warnings`) pass.

### CR-020 — Image reordering in the web UI

- **Status:** done (merged to `main`).
- **Request:** image reordering in the web UI is not working.
- **Root cause:** the `h()` helper wrote `disabled` with `setAttribute`, so both
  move buttons were rendered with `disabled="false"`. Any presence of the
  attribute disables a button, so every move-up/move-down button was disabled.
- **Fix:** treat `disabled` as a DOM boolean property (like `checked` and
  `selected`) so `false` clears the attribute.
- **Verification:** JavaScript syntax check and a headless Chromium run with
  three images passed: only the edge buttons were disabled, repeated up/down
  moves reordered the cards, saving persisted the new order in the API and in
  the session `usrcfg.toml` (`c`, `b`, `a`), and reloading the page kept it.
  70 unit tests, 13 integration tests, 3 schema tests and 1 doctest pass;
  formatting and Clippy (`-D warnings`) pass.

### CR-021 — Break-away animation

- **Status:** done (merged to `main`).
- **Request:** add a break-away animation.
- **Design:**
  - New `break-away` animation type for entry, exit and sub-animations.
  - The image is split into a grid of pieces that fly away from its centre,
    spin and fade out. An entry runs the reverse: scattered pieces assemble.
  - Options: `break_columns` and `break_rows` (1–16 each, default 4),
    `break_distance` (piece travel as a fraction of fully off-screen, default
    0.6), `break_rotation` (maximum piece spin in degrees, default 20) and
    `break_seed` for a reproducible scatter.
  - The scatter is seeded and stable across frames and preview renders.
- **Implementation:**
  - `AnimationKind::BreakAway`, `AnimationConfig` and `ResolvedAnimation`
    fields; `resolve_animation` validates the grid size (1–16) and derives a
    stable seed from the animation label when none is given.
  - `AnimationState` carries the dispersion and its options; `evaluate` keeps
    the strongest active break-away.
  - `render::composite_broken` crops the image into pieces, offsets each one
    away from the centre with seeded jitter, spins it about its own centre and
    fades the pieces as the break completes.
  - The web UI shows a "Break away" section (columns, rows, distance, rotation
    and seed) only for `break-away` entries, exits and sub-animations.
- **Tasks:**
  - [x] Add the animation kind, config fields and resolution.
  - [x] Evaluate break-away into the animation state.
  - [x] Render the shattered pieces.
  - [x] Expose the options in the web UI.
  - [x] Update `init` hints, README and schema.
  - [x] Add unit, integration and schema tests.
  - [x] Run fmt, clippy, tests and rustdoc; verify the web UI.
  - [x] Commit.
- **Verification:** 74 unit tests, 14 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`) and rustdoc (`-D warnings`)
  pass. A real 320x180 render with break-away entry and exit produced 96 frames
  and the expected assemble/break-apart frames. A headless Chromium run set
  columns, rows, distance, rotation and seed for an entry and a sub-animation,
  saved and confirmed them through the API and the session `usrcfg.toml`,
  rendered the video, and restored the values after reloading.

### CR-022 — Text watermark

- **Status:** merged to `main` at `c88df1d`.
- **Request:** add a text-based watermark with a position that stays in every
  frame for the whole video, with configurable font, text size and letter
  spacing.
- **Design:**
  - Optional top-level `[watermark]` section with `text`, `font`, `size`,
    `letter_spacing`, `color`, `opacity`, `position` and `margin`.
  - Nine named anchors (corners, edge centres and centre); `margin` keeps the
    text away from the edges.
  - An embedded DejaVu Sans font is the default; a `.ttf`/`.otf` file can be
    configured relative to the usrcfg.
  - The watermark is drawn after every frame is composited (including crossfades
    and the next-image backdrop) and is included in preview frames too.
  - The web UI has a Watermark card and font uploads stored in the session's
    `fonts/` directory.
- **Tasks:**
  - [x] Add the config, resolution and embedded font.
  - [x] Implement glyph layout with letter spacing and frame drawing.
  - [x] Draw on rendered and preview frames.
  - [x] Add the web UI card and font upload endpoint.
  - [x] Update `init` hints, README and schema.
  - [x] Add tests and run fmt, clippy, tests and rustdoc.
  - [x] Merge to `main`.

### CR-023 — Edge bevel effect

- **Status:** implementation verified on `feature/bevel-effect`; commit and merge pending authorization.
- **Request:** add an edge bevel effect so an image gets a raised or inset 3D border along its silhouette.
- **Design:**
  - New `bevel_width` (pixels, 0 disables) and `bevel_strength` (0 is flat) keys on both `[effects]` and `[images.effects]`.
  - Resolved into `ResolvedEffects.bevel_width` / `ResolvedEffects.bevel_strength`; included in `is_identity`.
  - Applied after blur → colour adjustments → vignette → edge bevel in `src/effects.rs`.
  - The bevel follows the alpha silhouette, using fixed upper-left lighting for a raised appearance. Inset lighting is not supported.
  - Exposed in the web UI's effects editor for both global and per-image effects.
- **Tasks:**
  - [x] Add the config fields and resolution.
  - [x] Implement the edge bevel in `src/effects.rs`.
  - [x] Expose the options in the web UI.
  - [x] Update `init` hints, README and schema.
  - [x] Add unit/integration tests and run fmt, clippy, tests and rustdoc.
  - [x] Commit and merge to `main` (pending explicit authorization to commit).
- **Verification:** 87 unit tests, 16 integration tests, 3 schema tests and 1 doctest pass; formatting, Clippy and rustdoc pass.

### CR-024 — Continuous motion / live image animation

- **Status:** in progress (`feature/live-motion`; implementation verified, merge pending authorization).
- **Request:** add an animation effect applied to the current image while it is
  displayed, separate from entry/exit animations, so images feel alive:
  moving around, lens effect, wave passing by, and similar ambient motion.
- **Design:**
  - New optional top-level `[motion]` section applies continuous motion to every
    image; `[images.motion]` overrides it completely (`type = "none"` disables
    inherited motion).
  - Motion kinds: `ken-burns`, `float`, `wave`, `lens` and `shimmer`.
  - Motion runs for the whole image slot, independent of entry/exit transforms;
    geometric motion composes with entry/exit movement, and pixel motion is
    applied after static effects each frame.
  - Options are kind-specific with sensible defaults: `strength`, `speed`,
    `seed`, `zoom`, `distance`, `direction`, `degrees`, `scale`, `amplitude`,
    `wavelength`, `radius`, `magnification` and `width`.
  - Preview frames and the main render loop both evaluate motion; crossfade
    incoming frames use the incoming image's motion.
  - Web UI gains a Global motion card and a per-image Motion editor with
    inherit/override semantics and kind-specific fields.
- **Implementation:**
  - `MotionConfig`, `MotionKind` and `ResolvedMotion` in `src/config.rs`, with
    resolution/validation in `resolve_motion` and per-image inheritance.
  - New `src/motion.rs` for deterministic transforms (`ken-burns`, `float`) and
    per-frame pixel effects (`wave`, `lens`, `shimmer`).
  - `src/render.rs` applies motion in `render_frame_with_motion`.
  - `src/web/index.html` adds global and per-image motion editors.
  - `init` hints, README, crate docs, `src/lib.rs` exports and regenerated
    `usrcfg.schema.json` updated.
- **Verification:** 94 unit tests, 18 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`) and rustdoc (`-D warnings`)
  pass. A real 160x120 CLI render (lens on image one, global wave on image two)
  produced 30 frames and distinct hold frames. Web API upload/update/export/render
  smoke test confirmed motion config round-trips and renders. Web JS syntax check
  passes.

### CR-025 — Clear motion before the exit animation

- **Status:** superseded by CR-029 (`feature/exit-current-state`); the current
  moving frame is now frozen as the exit image instead of clearing motion.
- **Request:** clear the continuous motion before the exit animation runs so
  the exit animation is not lost under the moving/distorted image.
- **Design:**
  - Motion is evaluated during entry and the hold, but as soon as the exit
    window opens (`t >= duration - exit.duration` when the exit is active),
    the frame is rendered with no motion and the exit animation starts from
    the image's normal identity state.
  - Applies to all motion kinds, single-image previews, the main render loop
    and crossfade incoming frames.
- **Implementation:**
  - `render::exit_is_running` and `render::motion_for_frame` centralise the
    exit-window check; render calls pass `None` motion while exiting.
  - README motion notes updated.
- **Verification:** 94 unit tests, 18 integration tests, 3 schema tests and 1
  doctest pass; formatting and Clippy pass. Integration test checks all motion
  kinds stay active before exit and match the static image from the first
  exit frame onwards.
- **Follow-up:** CR-026 replaces the abrupt clear with a smooth fade-out and a
  short no-motion timeout before the exit animation.

### CR-026 — Fade motion out before a timeout and exit

- **Status:** superseded by CR-029 (`feature/exit-current-state`); the fade-out
  and pre-exit timeout were replaced by freezing the current motion state.
- **Request:** motion animation should fade away instead of ending abruptly.
  Add a small timeout before the exit animation starts, without changing the
  actual exit animation time.
- **Design:**
  - Motion strength is scaled by a smoothstep fade envelope over the 0.35s
    (`MOTION_FADE_OUT_SECONDS`) before an exit, easing every motion kind back
    to the static image.
  - After the fade, a 0.15s (`EXIT_ANIMATION_TIMEOUT_SECONDS`) no-motion
    timeout precedes the exit animation.
  - The exit animation itself keeps its configured start time
    (`duration - exit.duration`) and full duration; the fade and timeout are
    taken from the pre-exit motion/hold time. Very short slots share that time
    proportionally instead of overlapping or shortening the exit.
  - Entrance animations are unchanged.
- **Implementation:**
  - `render::motion_for_frame` computes the fade envelope and timeout for
    previews, the render loop and crossfade incoming frames.
  - `render_frame_with_motion` applies the envelope to the motion strength.
  - `render::rotate_about_center_stable` keeps the rotation canvas parity
    aligned with the source, so small continuous/fading rotations do not shift
    the image by half a pixel when the bounding box crosses an odd size.
  - README motion behavior and pipeline notes updated.
- **Verification:** 95 unit tests, 18 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`) and rustdoc (`-D warnings`)
  pass. Integration test checks motion is active at full strength, still
  present midway through the fade, nearly gone by the fade end, exactly
  motionless during the timeout, and matching the static image throughout the
  exit animation with unchanged exit timing.

### CR-027 — Watermark coordinate positioning

- **Status:** in progress (`feature/watermark-coordinates`).
- **Request:** allow the user to position the watermark using coordinates.
- **Design:**
  - Optional `x` and `y` keys on `[watermark]` set the top-left corner of the
    text box in canvas pixels (0–10000), measured from the canvas's top-left.
  - Each coordinate overrides only its own axis; unset axes continue to follow
    the named `position` anchor and `margin`. Both coordinates together
    position the watermark directly.
  - Invalid/non-finite coordinates are rejected during config resolution.
  - The web UI Watermark card exposes X and Y coordinate inputs alongside the
    existing anchor/margin controls.
- **Implementation:**
  - `WatermarkConfig` and `ResolvedWatermark` gain `x`/`y`; `resolve_watermark`
    validates and carries them through.
  - `watermark::Watermark::origin` applies coordinate overrides per axis.
  - `src/web/index.html` adds the coordinate fields and bindings; `init` hints,
    README and `usrcfg.schema.json` updated.
- **Tasks:**
  - [x] Add config fields, resolution and validation.
  - [x] Apply coordinates when drawing previews and rendered frames.
  - [x] Expose coordinate inputs in the web UI.
  - [x] Update init hints, README and schema.
  - [x] Add unit, integration and schema tests.
  - [x] Run fmt, clippy, tests and rustdoc.
- **Verification:** 96 unit tests, 18 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`) and
  web JS syntax checks pass. Unit tests cover per-axis coordinate overrides,
  config resolution and invalid ranges; the integration test renders a
  watermark at explicit `x`/`y` coordinates and checks painted pixels stay
  inside that region.

### CR-028 — Liquid streaks and liquid drops transitions

- **Status:** implementation verified on `feature/liquid-transitions`; merge
  pending authorization.
- **Request:** implement liquid streaks and liquid drops video transitions.
- **Design:**
  - Two new entry/exit and sub-animation kinds: `liquid-streaks` and
    `liquid-drops`, both usable as `in`, `out` or `pulse` sub-animations.
  - `liquid-streaks` reveals the image with seeded parallel streams flowing at
    `streak_angle`, each with its own pace and a rounded, pulsing liquid tongue.
    Config keys: `streak_count` (1–64, default `12`), `streak_angle`
    (`-360..=360`, default `0`), `streak_seed` (derived by default).
  - `liquid-drops` reveals the image through a jittered grid of growing,
    merging circular droplets with a soft liquid rim and late fill for small
    drops. Config keys: `drop_count` (1–128, default `24`), `drop_size`
    (`0.01..=2.0` fraction of the shorter side, default `0.18`), `drop_seed`
    (derived by default).
  - Both masks are deterministic per seed, monotonic over progress and reach
    exact hidden/visible endpoints, with antialiased boundaries and a subtle
    bright liquid rim at active fronts.
- **Implementation:**
  - `AnimationKind::{LiquidStreaks, LiquidDrops}` and six config fields in
    `src/config.rs`, with resolution, defaults and validation.
  - `AnimationState` carries both reveal fractions and their options;
    `src/animation.rs` maps entry/exit/sub progress to each mask.
  - `src/render.rs` adds `LiquidStreakField`, `LiquidDropField` and
    `liquid_mask`, applied during pixel compositing alongside the sweep mask.
  - `src/web/index.html` adds the two types and their option editors for
    entry/exit and sub-animations; `init` hints, README and
    `usrcfg.schema.json` updated.
- **Tasks:**
  - [x] Add animation kinds, config fields, resolution and validation.
  - [x] Evaluate entry, exit and sub-animation timing.
  - [x] Render seeded liquid streak and droplet masks with rim highlight.
  - [x] Expose the options in the web UI.
  - [x] Update init hints, README and schema.
  - [x] Add unit, integration and schema tests.
  - [x] Run fmt, clippy, tests and rustdoc.
- **Verification:** 101 unit tests, 19 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`) and
  web JS syntax checks pass. Unit tests cover option defaults/validation, entry,
  exit, sub-animation modes, monotonic masks, endpoints, seeds and option
  effects; integration tests preview both transitions as entries and exits with
  mixed visible/hidden halfway frames.

### CR-029 — Freeze current motion state as the exit image

- **Status:** implementation verified on `feature/exit-current-state`; merge
  pending authorization.
- **Request:** when starting an exit animation, instead of resetting to the
  static image, use the current state as the exit image and apply the exit
  animation on that.
- **Design:**
  - Continuous motion runs normally through entry and the hold.
  - Once the exit window opens (`t >= duration - exit.duration` with an active
    exit), the motion is sampled at the exit-start time and frozen. That frame
    becomes the exit image; the exit animation transform/reveal/opacity is
    applied on top of it.
  - Exit timing and duration are unchanged, and the behavior applies to all
    motion kinds, previews, the main render loop and crossfade frames.
- **Implementation:**
  - `render::motion_for_frame` freezes its motion sample time at
    `duration - exit.duration` while `exit_is_running`; the previous fade
    envelope and pre-exit timeout were removed, along with
    `MOTION_FADE_OUT_SECONDS` and `EXIT_ANIMATION_TIMEOUT_SECONDS`.
  - `render::MotionAt` no longer carries an envelope and
    `render_frame_with_motion` uses the sampled motion directly.
  - README motion behavior and pipeline notes updated.
- **Tasks:**
  - [x] Freeze motion at the exit start instead of clearing/fading it.
  - [x] Apply exit animations on top of the frozen state.
  - [x] Update documentation and `PLAN.md`.
  - [x] Replace the motion-exit integration test.
- **Verification:** 101 unit tests, 19 integration tests, 3 schema tests and 1
  doctest pass. The integration test checks every motion kind (`ken-burns`,
  `float`, `wave`, `lens`, `shimmer`) remains fully active before the exit,
  equals the motion frame at the exit start from the first exit frame onward,
  differs from the static image at the exit start, applies a linear exit fade
  on the frozen frame at the halfway point (within rounding tolerance), differs
  from continued motion underneath the exit, and reaches the background at the
  end of the exit.

### CR-030 — Wave motion clear-center radius

- **Status:** implementation verified on `feature/wave-motion-radius`; merge
  pending authorization.
- **Request:** on wave motion, add another parameter `radius`, which only
  applies the animation outside that area.
- **Design:**
  - Reuse the shared motion `radius` key for `wave`: it is a clear-center
    radius as a fraction of the image's shorter side, centered on the image.
    Pixels inside the circle are left untouched; the wave applies outside with
    a soft falloff at the boundary.
  - `wave` defaults `radius` to `0.0` (disabled, preserving existing behavior)
    and accepts `0.0 ..= 1.0`; `lens` keeps its `0.01 ..= 0.5` range and
    `0.22` default.
- **Implementation:**
  - `src/motion.rs` attenuates wave displacement outside the radius and copies
    pixels inside it directly.
  - `src/config.rs` adds kind-specific default/validation and updated `radius`
    docs/init hints; `src/web/index.html` adds a Clear radius field to the
    Wave editor.
  - README and `usrcfg.schema.json` updated.
- **Verification:** 102 unit tests, 20 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`) and
  web JS syntax checks pass. Unit/config tests cover defaults, overrides,
  range validation, untouched-center behavior, outside animation, wider radius
  differences and `radius = 0.0` disabling the clear area. The integration test
  renders a preview and checks all pixels inside the radius match the still
  image while outside pixels animate.

### CR-031 — Wave clear-area position

- **Status:** implementation verified on `feature/wave-radius-position`; merge
  pending authorization.
- **Request:** for wave motion, allow positioning the clear radius area.
- **Design:**
  - `MotionConfig.position` (also in `[images.motion]`) accepts the same nine
    anchors as the watermark (`top-left` … `bottom-right`) and places the
    center of the wave clear circle at that image anchor.
  - Defaults to `center`, preserving existing wave behavior; coordinates are
    proportional to the fitted image so it works at any size.
- **Implementation:**
  - `MotionConfig` and `ResolvedMotion` carry `position`; `src/motion.rs`
    computes the wave clear-circle center from the selected anchor.
  - `src/web/index.html` adds a Clear position selector to the Wave editor.
  - README, init hints, schema and tests updated.
- **Verification:** 103 unit tests, 20 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`) and
  web JS syntax checks pass. Tests cover default/override/invalid positions,
  untouched clear circle at a corner anchor, animated pixels outside it, and
  preview rendering with both centered and top-left clear areas.

### CR-032 — Wave clear-area coordinates

- **Status:** implementation verified on `feature/wave-radius-coordinates`;
  merge pending authorization.
- **Request:** users can provide coordinates for the wave clear-area position.
- **Design:**
  - Optional `x` and `y` keys on `[motion]` / `[images.motion]` place the
    wave clear-area center in pixels from the fitted image's top-left
    (`0 ..= 10000`).
  - Each coordinate overrides only its own axis; unset axes still follow the
    `position` anchor. Both together position the circle directly.
  - Invalid or non-finite coordinates are rejected during motion resolution.
- **Implementation:**
  - `MotionConfig` and `ResolvedMotion` carry `x`/`y`;
    `resolve_motion` validates the range, and `src/motion.rs` uses them as
    per-axis overrides for the clear-circle center.
  - `src/web/index.html` adds Clear X / Clear Y inputs to the Wave editor.
  - README, init hints, schema and tests updated.
- **Verification:** 104 unit tests, 20 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`) and
  web JS syntax checks pass. Tests cover coordinate defaults/overrides/range
  validation, exact equivalence between explicit center coordinates and the
  center anchor, per-axis override behavior, and preview rendering matching
  the corresponding anchor position.

### CR-033 — Reusable image templates

- **Status:** removed (reverted; not merged)
- **Request:** build a template system where a user can create multiple
  transitions using one image.
- **Outcome:** removed at user request. The template config types, resolution
  merge, web backend/UI support, tests, docs and schema entries were removed;
  the wave clear-area position/coordinates work (CR-031 and CR-032) from the
  same branch was preserved.

### CR-034 — Session templates

- **Status:** implementation verified on `feature/session-templates`; merge
  pending authorization.
- **Request:** add a session template system where a user can create multiple
  transitions and add one image that is used on all of them. A session can
  start from a template, and adding an image replaces the template image.
- **Design:**
  - Templates are stored in the web database (`templates` table) and have their
    own directory under `<data-dir>/templates/<id>/`.
  - A template holds a full session-style config (output, transition,
    watermark, global motion/effects) plus an ordered list of transitions.
    Transitions can be edited before any image exists; each transition shares
    one template image once uploaded.
  - Uploading/replacing a template image assigns that image to every
    transition and records its dimensions when output size is unset.
  - Starting a session from a template copies the template config and image,
    marks the session as awaiting its replacement image, and defaults the
    session name to the template name.
  - The first image uploaded to a template-derived session replaces the shared
    template image on every transition instead of adding a new slot; the old
    template image is deleted when unreferenced.
  - Removing a transition/image only deletes the image file when no remaining
    transition references it.
- **Implementation:**
  - `src/web.rs`: template CRUD, template image/font upload, template image
    serving, `/api/sessions` `template_id` support, session migration column
    `template_pending_image`, shared-file retention, and backend tests.
  - `src/web/index.html`: templates list on home, template editor with multiple
    transitions and a shared template image card, "Start" action to create a
    session from a template, and a hint on template-derived sessions.
  - `README.md` web interface documentation updated.
- **Tasks:**
  - [x] Add template storage, API and migration for existing databases.
  - [x] Add template-to-session creation and first-upload image replacement.
  - [x] Add template list/editor/start UI.
  - [x] Update README and `PLAN.md`.
  - [x] Add backend unit test and run the full suite, Clippy and JS syntax check.
  - [x] Live API render smoke test (template with two transitions, replacement
        upload on session, video render, template deletion keeps session).
- **Verification:** 105 unit tests (including the template flow test), 20
  integration tests, 3 schema tests and 1 doctest pass; formatting, Clippy
  (`-D warnings`), rustdoc (`-D warnings`) and web JS syntax checks pass. A live
  server smoke test created a two-transition template, started a session,
  replaced its template image on upload, rendered a 30-frame video, and deleted
  the template without affecting the session. Headless Chromium loaded the
  home page and exercised creating a template, adding a second transition and
  saving it through the UI.

### CR-035 — Pixel transition with configurable block size

- **Status:** implementation verified on `feature/pixel-transition`; merge pending.
- **Request:** add a pixel transition customizable by width and height.
- **Design:**
  - New `pixel` animation kind for entry, exit and sub-animations.
  - Reveals the image as a grid of rectangular blocks, each popping in as a
    whole in a deterministic scattered order; exits reverse the reveal.
  - `pixel_width` and `pixel_height` set the block size in image pixels,
    defaulting to `16` each and required to be positive; `width` and `height`
    are accepted as aliases.
  - Works with existing easing, sub-animation modes, crossfade and next-image
    backdrop handling.
- **Implementation:**
  - `AnimationKind::Pixel`, `AnimationConfig` fields and `ResolvedAnimation`
    fields in `src/config.rs`; schema generated with alias properties.
  - `AnimationState.pixel` / `pixel_width` / `pixel_height` in
    `src/animation.rs` with entry, exit and pulse evaluation.
  - `PixelField` block mask in `src/render.rs` integrated into compositing.
  - `src/web/index.html` adds the type and a Pixel section with block width
    and height inputs for entry, exit and sub-animations.
  - `init` hints, README, schema and tests updated.
- **Tasks:**
  - [x] Add the animation kind, config fields, resolution and validation.
  - [x] Evaluate entry, exit and sub-animation timing.
  - [x] Render the pixel-block reveal mask.
  - [x] Expose the options in the web UI.
  - [x] Update init hints, README and schema.
  - [x] Add unit, integration and schema tests.
  - [x] Run fmt, clippy, tests and rustdoc.
- **Verification:** 107 unit tests, 21 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`) and
  web JS syntax checks pass. Tests cover defaults, overrides, `width`/`height`
  aliases, invalid zero sizes, entry/exit/sub-animation endpoints and modes,
  deterministic mixed frames, and distinct rendering for different block sizes.

### CR-036 — Inline animation previews with current settings

- **Status:** implementation verified on `feature/animation-preview`; merge pending.
- **Request:** add a preview for each animation with current settings.
- **Design:**
  - Each entry, exit and sub-animation editor in the web UI gets a Preview
    button that renders a looping GIF using the current unsaved config.
  - The preview isolates the selected animation (the other entry/exit/sub
    animations are disabled for the preview) and samples both endpoints of its
    actual timeline window, so entry, exit and sub-animation modes show their
    real behavior.
  - The preview reuses the normal resolved render pipeline, including image
    fit/effects, background, watermark and privacy-safe session/template image
    paths; frames are capped at 24 fps / 40 intervals and downscaled to at most
    400×300 for responsive display.
  - Session previews use `/api/sessions/{id}/preview`; template previews use
    `/api/templates/{id}/preview` and require the shared template image.
- **Implementation:**
  - `src/render.rs`: cached multi-frame preview rendering
    (`render_preview_frames`) reusing the prepared image and watermark.
  - `src/web.rs`: preview payload and routes, config isolation, GIF sampling /
    scaling / encoding, no-store GIF responses and tests.
  - `src/web/index.html`: Preview controls and inline preview images on every
    entry, exit and sub-animation editor.
- **Tasks:**
  - [x] Add a server endpoint for session and template animation previews.
  - [x] Render and encode previews from the current config with isolated
        animation timing.
  - [x] Add inline Preview controls to each animation editor in the web UI.
  - [x] Update README and PLAN.
  - [x] Add unit/endpoint tests and run fmt, clippy, tests, rustdoc and JS
        syntax checks.
- **Verification:** 110 unit tests (including preview GIF rendering and both
  preview endpoints), 21 integration tests, 3 schema tests and 1 doctest pass;
  formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`) and web JS syntax
  checks pass. Preview tests cover endpoint frames/headers, animation
  isolation, settings changes altering the GIF, session/template endpoints,
  missing template-image errors, bounded frames and endpoint sampling.

### CR-037 — Toggle previews at the top of animation sections

- **Status:** done on `feature/animation-preview`; merge pending.
- **Request:** allow the user to toggle the preview and put it at the top of
  each animation section.
- **Implementation:**
  - `src/web/index.html`: moved preview controls above the animation fields for
    entry, exit and each sub-animation; the button now toggles the preview
    body between hidden and shown, caches the rendered GIF for the same
    settings, and re-renders when settings change or when the preview is
    cancelled while loading.
  - `README.md` updated.
- **Verification:** web JS syntax check passes; full Rust suite unaffected.

### CR-038 — Auto-update visible animation previews on change

- **Status:** done on `feature/animation-preview`; merge pending.
- **Request:** auto-update preview on change.
- **Implementation:**
  - `src/web/index.html`: document-level `input`/`change` listeners debounce
    visible preview refreshes while typing, then re-render any preview whose
    settings changed; unchanged previews reuse the cached GIF. Refreshes keep
    the previous frame visible while updating, cancel stale in-flight requests,
    and prune detached editors. Programmatic watermark font updates trigger a
    refresh as well.
  - `README.md` updated.
- **Verification:** web JS syntax check passes; full Rust suite unaffected.

### CR-039 — Water ripple motion

- **Status:** done on `feature/ripple-motion`; merge pending authorization.
- **Request:** add a water-ripple-like animation as a continuous motion effect.
- **Design:**
  - New `ripple` motion kind: concentric rings expand outward from a centre point,
    refracting the image radially with a soft specular highlight along the rings.
  - Ring amplitude decays toward a configurable reach so the ripple fades out
    smoothly instead of covering the image uniformly.
  - Reuses the shared motion keys: `amplitude` (displacement as a fraction of
    the shorter side), `wavelength`, `speed`, `strength`, `seed`, plus
    `radius` (reach as a fraction of the shorter side, default `1.0`,
    `0.01..=2.0`), `position`, `x` and `y` for the ripple centre.
  - Works with the existing exit freeze, previews, crossfade and web UI.
- **Implementation:**
  - `MotionKind::Ripple` in `src/config.rs` with kind-specific `radius` default
    and range; `MotionConfig` docs, `init` hints and schema updated.
  - `src/motion.rs` adds `ripple_image` and shared `anchor_centre`, selected in
    `apply_pixels`.
  - `src/web/index.html` adds the `ripple` kind and a Ripple editor (amplitude,
    wavelength, reach radius, centre position and coordinates).
- **Tasks:**
  - [x] Add the motion kind, defaults and validation.
  - [x] Implement the radial ripple pixel effect.
  - [x] Expose it in the web UI.
  - [x] Update `init` hints, README, crate docs and schema.
  - [x] Add unit, integration and schema tests.
  - [x] Run fmt, clippy, tests and rustdoc.
- **Verification:** 112 unit tests, 22 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`) and
  web JS syntax checks pass. A 160x120 30-frame CLI render with ripple motion
  produced distinct early and late frames. Tests cover time evolution, seeds,
  alpha preservation, reach clipping, anchor/coordinate centres, defaults,
  validation, preview rendering and exit-state freeze.

### CR-040 — Multi-ripple motion

- **Status:** done on `feature/multi-ripple`; merge pending authorization.
- **Request:** add a multi-ripple option whose ripples appear in random order,
  with the number of ripples random or set as a range, centres spread across the
  image, and a clear radius where no ripple is created.
- **Design:**
  - `ripple_multi = true` enables multiple ripple sources across the image;
    `ripple_count` accepts either a fixed count (`5`) or an inclusive range
    (`[2, 6]`) chosen deterministically from the motion `seed`. Without a count,
    multi mode uses the random default range `2..=6`; setting a count or range
    above one also enables multi mode. Counts are validated in `1..=12`.
  - Sources are placed on a seeded, jittered grid covering the whole image and
    shuffled, so centres spread across the image. Each source gets a shuffled
    activation slot in the ripple cycle and a seeded active window/phase, so
    ripples occur in random order and overlap naturally.
  - `clear_radius` (fraction of the shorter side, `0.0..=1.0`, default `0`)
    defines an untouched circular area centred at `position`/`x`/`y` (default
    `center`). No source is placed inside it and pixels inside it are copied
    unchanged, with a soft falloff outside the boundary.
  - Single-ripple behaviour is preserved when multi mode is off.
- **Implementation:**
  - `RippleCount` (`Fixed(u32)` or `Range([u32; 2])`), `MotionConfig` and
    `ResolvedMotion` multi/clear fields and validation in `src/config.rs`.
  - `src/motion.rs` adds seeded source-count selection, jittered-grid placement
    excluding the clear area, shuffled activation slots, eased active windows and
    a combined multi-source radial refraction pass. Single ripple also respects
    `clear_radius` when set.
  - `src/web/index.html` adds Multi ripple, Count / range and Clear radius fields
    to the Ripple editor.
  - `init` hints, README, `lib.rs` exports and `usrcfg.schema.json` updated.
- **Tasks:**
  - [x] Add `RippleCount`, multi/clear config fields, resolution and validation.
  - [x] Implement seeded multi-source placement, ordering, timing and rendering.
  - [x] Expose multi, count range and clear radius in the web UI.
  - [x] Update `init` hints, README, crate docs and schema.
  - [x] Add unit, integration and schema tests.
  - [x] Run fmt, clippy, tests and rustdoc.
- **Verification:** 115 unit tests, 23 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`) and
  web JS syntax checks pass. A 160x120 30-frame CLI render with `ripple_multi`,
  `ripple_count = [3, 6]` and `clear_radius = 0.25` produced distinct early and
  late frames. Tests cover fixed/range/default counts, seeded spread and clear
  area exclusion, shuffled activation order, untouched clear pixels, clear-area
  position/coordinates, config validation and schema generation.

### CR-041 — Curtain transition with progressive blur

- **Status:** done on `feature/curtain-transition`; merge pending authorization.
- **Request:** add a curtain transition that sweeps from one side to another to
  reveal the next image, with the incoming next image blurred and progressively
  sharpened as more of it is revealed.
- **Design:**
  - New `curtain` animation kind for entry, exit and sub-animations, using
    `direction` (`left`/`right`/`up`/`down`) as the side the reveal starts from;
    the soft-edged curtain then travels toward the opposite side.
  - On exit the outgoing image is masked away from that side, exposing the next
    image backdrop. The backdrop starts blurred by `curtain_blur` (alias
    `blur`, default `16`) and the blur decreases to zero as more is revealed.
  - On entry the animated incoming image itself is revealed and sharpened the
    same way.
  - `curtain_softness` controls the edge ramp as a fraction of the image
    width/height (default `0.08`, range `0..=0.5`).
- **Implementation:**
  - `src/config.rs`: `AnimationKind::Curtain`, `curtain_blur` (alias `blur`),
    `curtain_softness`, resolved fields, defaults, validation, schema aliases
    and `init` hints.
  - `src/animation.rs`: curtain state (`curtain`, direction, softness, image
    and backdrop blur, exit flag) with a quadratic blur ramp that is maximal at
    the reveal start and reaches zero at completion.
  - `src/render.rs`: soft-edged travelling curtain mask for horizontal and
    vertical directions, plus fast Gaussian blur of the incoming animated image
    (entry) or the next-image backdrop (exit).
  - `src/web/index.html`, `README.md` and generated `usrcfg.schema.json`
    updated.
- **Tasks:**
  - [x] Add config fields, resolution, validation, schema alias and defaults.
  - [x] Add animation evaluation state and recurring blur ramp.
  - [x] Add curtain masking and progressive image/backdrop blur in render.
  - [x] Expose curtain and its options in the web UI.
  - [x] Update `init` hints, README and crate docs.
  - [x] Add unit, integration and schema tests.
  - [x] Regenerate `usrcfg.schema.json` and verify with a real CLI render.
  - [x] Run fmt, clippy, tests, rustdoc and JS syntax check.
- **Verification:** 118 unit tests, 25 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`) and
  web JS syntax checks pass. A 160x120 40-frame CLI render with an exit
  `curtain` (left, blur 16) produced a 4.00s video; extracted frame patch
  sharpness increased from 74 at 1.25s to 601 at 1.80s as the next image
  sharpened. Tests cover entry/exit timing, direction sides, edge softness,
  progressive blur, sub-animation modes, aliases, validation and schema
  generation.

### CR-042 — Shimmer motion blur instead of color

- **Status:** done on `feature/shimmer-blur`; merge pending authorization.
- **Request:** update the shimmer transition/motion to use blur instead of a colour highlight.
- **Design:**
  - The moving soft diagonal `shimmer` band now blurs the image inside the band
    instead of brightening/tinting its pixels; outside the band the image stays
    sharp and unchanged.
  - `shimmer_blur` (alias `blur`) sets the maximum Gaussian blur sigma in pixels
    (default `16`, range `0..=100`) and scales with `strength`.
  - Existing `width`, `degrees`, `speed` and `seed` control the band width,
    travel angle, cycle speed and phase.
- **Implementation:**
  - `src/config.rs`: `MotionConfig.shimmer_blur` (alias `blur`), resolved
    `ResolvedMotion.shimmer_blur` default `16`, validation, motion schema alias
    transform, docs and `init` hints.
  - `src/motion.rs`: `shimmer_image` now computes a Gaussian-blurred copy of
    the image once per frame and blends it under the soft sweeping band shape,
    preserving source alpha and leaving pixels outside the band untouched.
  - `src/web/index.html`: adds a Blur sigma control to the Shimmer editor.
  - `README.md` and regenerated `usrcfg.schema.json` updated.
  - Tests cover flat-image no-brightening, reduced local contrast, alpha
    preservation, channel bounds, band sweep/seeding/determinism, disabling via
    `shimmer_blur = 0` or `strength = 0`, config defaults/aliases/validation,
    schema alias conflict and preview integration.
- **Tasks:**
  - [x] Add `shimmer_blur` config field, resolution, validation, docs, schema alias and UI field.
  - [x] Replace the shimmer colour highlight with soft band blur in `src/motion.rs`.
  - [x] Update tests, README, `init` hints and `usrcfg.schema.json`.
  - [x] Run fmt, tests, clippy, rustdoc, JS syntax and CLI render verification.
- **Verification:** 118 unit tests, 26 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`) and
  web JS syntax checks pass. A 160x120 20-frame (1.00s) CLI render with
  `shimmer` (width 0.35, degrees -20, speed 1.0, blur 12) reduced frame local
  contrast from the 1,864,800 static baseline to 1,081,360 at t=0.15s while
  the band swept across the image.

### CR-043 — Progressive blur for circular sweep transition

- **Status:** done on `feature/circular-sweep-blur`; merge pending authorization.
- **Request:** add blur to the circular-sweep transition, blurring the next
  image during the transition, progressively reducing the blur as the image is
  revealed, and removing it completely at the end.
- **Design:**
  - During a `circular-sweep` exit, the next image revealed behind the sweep is
    blurred at the start and sharpens quadratically as the sweep exposes it;
    at completion the blur is zero.
  - During a `circular-sweep` entry, the incoming image itself follows the same
    progressive sharpening.
  - `sweep_blur` sets the maximum Gaussian blur sigma in pixels (default `16`,
    range `0..=100`); `sweep_blur = 0` disables the blur.
  - Works for entry, exit and sub-animations; overlapping sweeps use the
    winning (least visible) animation's blur settings.
- **Implementation:**
  - `src/config.rs`: `AnimationConfig.sweep_blur`, resolved
    `ResolvedAnimation.sweep_blur`, resolution/validation, docs and `init`
    hints.
  - `src/animation.rs`: `AnimationState.sweep_image_blur` and
    `sweep_backdrop_blur` with the quadratic blur ramp for entry and exit.
  - `src/render.rs`: applies the sweep blur to the animated image (entry) and
    the next-image backdrop (exit), alongside the curtain blur paths.
  - `src/web/index.html`: adds a Blur (px) control to the Circular sweep editor.
  - `README.md` and regenerated `usrcfg.schema.json` updated.
- **Tasks:**
  - [x] Add `sweep_blur` config, resolution, validation, docs and init hints.
  - [x] Add progressive sweep blur state and rendering for image/backdrop.
  - [x] Expose sweep blur in the web editor and update README/schema.
  - [x] Add unit, integration and schema tests.
  - [x] Run fmt, clippy, tests, rustdoc, JS syntax check and CLI render.
- **Verification:** 120 unit tests, 28 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`) and
  web JS syntax checks pass. A 160x120 20-fps CLI render with a deterministic
  `circular-sweep` exit (blur 16) produced a 4.00s / 80-frame video. Tests cover
  default/override/validation, progressive entry and exit blur, disabled blur,
  sharpening measurement and schema exposure.

### CR-044 — Swirling liquid transition

- **Status:** done on `feature/liquid-swirl`; merge pending authorization.
- **Request:** add a swirling liquid transition effect.
- **Design:**
  - New `liquid-swirl` animation kind for entries, exits and sub-animations.
  - Liquid arms spiral outward from the image centre, starting together at the
    centre and separating along seeded paths with rounded, gently pulsing
    tongues and the shared soft liquid rim at the moving fronts.
  - `swirl_count` sets the number of arms (1–64, default `6`); `swirl_twist`
    sets turns from centre to edge (`-6.0..=6.0`, default `1.5`; negative
    reverses direction); `swirl_seed` makes the pattern reproducible and
    defaults from the image and animation position.
  - Entry reveals from fully hidden to fully visible; exit reverses the same
    deterministic mask, and pulses use the common sub-animation modes.
- **Implementation:**
  - `src/config.rs`: swirl config/resolved fields, `LiquidSwirl` kind,
    validation, derived seed, alias/schema docs and `init` hints.
  - `src/animation.rs`: `liquid_swirl` state plus swirl count, twist and seed
    selection and clamping; applied for entry, exit and sub-animations.
  - `src/render.rs`: `LiquidSwirlField` arrival mask wired into liquid
    compositing and rim shading alongside streaks and drops.
  - `src/web/index.html`: adds `liquid-swirl` to entry/exit/sub-animation type
    selectors and a Liquid swirl options editor (arms, twist, seed).
  - `README.md` and regenerated `usrcfg.schema.json` updated.
  - Tests cover config defaults/overrides/validation, animation timing and
    options, sub-animation modes, monotonic seeded rendering, centre-first
    emergence and schema/integration exposure.
- **Tasks:**
  - [x] Add `liquid-swirl` config fields, kind, resolution, validation, docs and `init` hints.
  - [x] Add animation state/evaluation for entry, exit and sub-animations.
  - [x] Implement swirling liquid mask and rim rendering.
  - [x] Expose swirl options in the web UI and update README/schema.
  - [x] Add unit, integration and schema tests.
  - [x] Run fmt, tests, Clippy, rustdoc, JS syntax check and CLI render smoke test.
- **Verification:** 123 unit tests, 28 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`), web
  JS syntax check and `git diff --check` pass. A 160x120 20-fps CLI render with
  `liquid-swirl` entry and exit animations produced 40 frames / 2.00s.

### CR-045 — 3D card-wipe transition

- **Status:** done on `feature/card-wipe`; merge pending authorization.
- **Request:** implement a card wipe where pixels collect to form the actual
  image in a 3D formation.
- **Design:**
  - New `card-wipe` animation kind for entries, exits and sub-animations.
  - Splits the transformed image into a grid of cards, each textured from the
    matching region of the real image, and animates them in 3D: perspective
    projection with yaw/pitch/roll tilt, depth travel toward the image plane
    and lateral scatter. Cards are depth-sorted and fade in as they assemble.
  - A seeded delay plus the configured `direction` makes cards collect in a
    sweeping wave; the seed defaults from the image and animation position.
  - Settled cards map pixel-exactly to the untouched image; the end of an
    entry (and start of an exit) renders the exact intact image. An exit
    reverses the motion and lifts the cards away to reveal the next image.
  - Options: `card_columns` (1–32, default `10`), `card_rows` (1–32, default
    `6`), `card_depth` (0–5, default `1.0`), `card_rotation` (0–180 degrees,
    default `60`), `card_distance` (0–5, default `0.4`) and `card_seed`.
- **Implementation:**
  - `src/config.rs`: card-wipe config/resolved fields, `CardWipe` kind,
    validation, derived seed, docs, `init` hints and sub-animation type list.
  - `src/animation.rs`: card-wipe state/options and entry/exit/sub-animation
    evaluation with clamping and least-visible blending.
  - `src/render.rs`: `composite_card_wipe` with per-card 3D corner projection,
    bounded per-card `Projection` warping, depth sorting and exact settled
    tile compositing; wired into the frame compositor.
  - `src/web/index.html`: adds `card-wipe` to entry/exit/sub-animation type
    selectors and a Card wipe options editor (columns, rows, depth, scatter,
    3D tilt and seed).
  - `README.md` and regenerated `usrcfg.schema.json` updated.
  - Tests cover config defaults/overrides/validation, animation timing and
    sub-animation modes, deterministic rendering, option effects, directional
    wave formation, exact endpoints and next-image exit backdrop; schema tests
    cover the new kind and fields.
- **Tasks:**
  - [x] Add `card-wipe` config fields, kind, resolution, validation, docs and `init` hints.
  - [x] Add animation state/evaluation for entry, exit and sub-animations.
  - [x] Implement 3D card collection rendering with exact settled endpoints.
  - [x] Expose card-wipe options in the web UI and update README/schema.
  - [x] Add unit, integration and schema tests.
  - [x] Run fmt, clippy, tests, rustdoc, JS syntax check and CLI render check.
- **Verification:** 125 unit tests, 30 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`),
  web JS syntax check and `git diff --check` pass. A 640x360 20-fps CLI render
  with `card-wipe` entry and exit (and the exit revealing a second image behind
  a Ken Burns motion) produced the expected frames; sampled frames were
  inspected to confirm the 3D card collection and dispersal.

### CR-046 — Carousel transition

- **Status:** done on `feature/carousel-transition`.
- **Request:** add a carousel transition effect that zooms out and slides in
  the set direction, showing the next and previous images when zoomed out, and
  can be disabled in the usrcfg.
- **Design:**
  - New optional `[transition]` carousel settings: `carousel` (bool/seconds),
    `carousel_duration`, `direction` (alias `carousel_direction`), `scale`
    (alias `carousel_scale`) and shared `easing`.
  - The current image zooms out to `scale`, revealing cards of the previous and
    next images on its sides, then the strip slides in the configured direction
    as the next image grows to fill the frame. The carousel is a true overlap
    like the crossfade, clamped to half of the shorter adjacent slot.
  - App config gains `defaults.carousel`, `carousel_duration`,
    `carousel_direction`, `carousel_scale` and `carousel_easing`; the usrcfg
    `carousel = false`/`0` disables a default-enabled carousel.
  - The web UI exposes carousel enable, duration, direction and zoom scale in
    the Transition card; init hints, README and schema are updated.
- **Tasks:**
  - [x] Add transition config types, app defaults, aliases and resolution.
  - [x] Add carousel timeline overlap and frame rendering with neighbor cards.
  - [x] Expose carousel controls in the web UI.
  - [x] Update init hints, README, crate docs and schema.
  - [x] Add unit, integration and schema tests.
  - [x] Run fmt, clippy, tests, rustdoc and final render check.
- **Verification:** 127 unit tests, 31 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`),
  web JS syntax check and `git diff --check` pass. The integration test renders
  a three-image MP4 and checks the overlapped frame count, previous/current/next
  visibility while zoomed out, mirrored left/right slide directions and the
  settled final image.

### CR-047 — Burn transition

- **Status:** done on `feature/burn-transition`.
- **Request:** add a transition where the current image burns away from a set
  direction with a ragged rising/swaying front, a dark band of burnt paper and
  a glowing ember line; the next image appears behind it and the old veil is
  gone once the fire reaches the opposite edge.
- **Design:**
  - New `burn` animation kind for exits, entries and sub-animations.
  - `direction` is the fire's travel direction (`up` starts at the bottom and
    reaches the top).
  - A seeded multi-frequency harmonic front moves across the image with
    progress, creating ragged flame tongues and sway.
  - A charred-paper band inside the visible edge darkens the image; a
    flickering ember line blends hot yellow/orange over the front and bleeds a
    soft glow onto the revealed next image.
  - Exit reveals the next image backdrop through the consumed region and
    removes the veil completely at the end; entry reveals the image behind the
    front; sub-animations use `in`, `out` and `pulse` modes.
  - Options: `burn_raggedness` (0–0.35, default `0.09`), `burn_char` (0–0.5,
    default `0.1`), `burn_embers` (0.005–0.15, default `0.03`), `burn_glow`
    (0–2, default `1`) and `burn_seed`.
  - Web UI exposes the burn options; init hints, README and schema are updated.
- **Tasks:**
  - [x] Add `burn` config fields, kind, resolution, validation, docs and `init` hints.
  - [x] Add burn state/evaluation with entry/exit/sub-animation support.
  - [x] Implement ragged fire front, char band and glowing ember rendering.
  - [x] Expose burn options in the web UI.
  - [x] Add unit, integration and schema tests.
  - [x] Run fmt, clippy, tests, rustdoc, JS syntax check and final render check.
- **Verification:** 129 unit tests, 33 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`),
  web JS syntax check and `git diff --check` pass. A 160x100 10-fps CLI render
  with a `burn` exit revealing the next image produced the expected frames,
  and integration tests cover the ragged front, char band, glowing embers,
  all travel directions, endpoints and next-image backdrop reveal.

### CR-048 — Corner converge transition

- **Status:** done on `feature/corner-converge`.
- **Request:** add a transition effect where multiple copies of an image come
  from different corners and converge into a single image.
- **Design:**
  - New `corner-converge` animation kind usable for entries, exits and
    sub-animations.
  - Entry starts four copies off-screen at the four canvas corners and moves
    them inward along their diagonals while scaling up, straightening from an
    alternating rotation and overlapping into one exact image at completion.
  - Exit reverses the motion: the image separates into four copies that shrink
    and travel towards the corners, revealing the next image behind them.
  - Options: `converge_scale` (0.1–3, default `0.65`), `converge_distance`
    (0–2, default `1.0`), `converge_rotation` (0–180°, default `15`),
    `converge_stagger` (0–0.5, default `0.15`) and `converge_seed`.
  - Sub-animations support `in`, `out` and `pulse` through the shared
    convergence state; stray or overlapping instances keep the least settled
    state.
  - Web UI exposes the corner-converge options; init hints, README and schema
    are updated.
- **Tasks:**
  - [x] Add `corner-converge` config fields, kind, resolution, validation, docs and `init` hints.
  - [x] Add convergence state/evaluation with entry/exit/sub-animation support.
  - [x] Implement the four-copy converging/separating compositor and backdrop reveal.
  - [x] Expose corner-converge options in the web UI.
  - [x] Add unit, integration and schema tests.
  - [x] Run fmt, clippy, tests, rustdoc, JS syntax check and final render check.
- **Verification:** 131 unit tests, 35 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`),
  web JS syntax check and `git diff --check` pass. A 640x360 30-fps CLI render
  with a corner-converge entry and exit was inspected: copies enter from the
  four corners, converge into the exact image, and separate on exit to reveal
  the next image.

### CR-049 — Border on converging corner copies

- **Status:** done on `feature/corner-converge-border`.
- **Request:** add a border to the images during converging and hide it when
  the final image settles.
- **Design:**
  - Each moving `corner-converge` copy gets an inset border before rotation so
    the border follows the copy's scale and orientation.
  - The border fades smoothly into the copy as its local travel reaches zero,
    so copies waiting at the centre and the final settled image have no border.
  - Exit reverses the effect naturally: borders appear on copies as they
    separate from the image.
  - New options: `converge_border` width as a fraction of the copy's shorter
    side (0–0.25, default `0.025`; `0` disables) and `converge_border_color`
    (CSS colour, default `#ffffff`).
  - Web UI exposes both options; init hints, README and schema are updated.
- **Tasks:**
  - [x] Add border width/colour config fields, resolution, validation and init hints.
  - [x] Carry border settings through `AnimationState`.
  - [x] Paint, rotate and fade copy borders in the corner-converge compositor.
  - [x] Expose border options in the web UI.
  - [x] Update README, schema and tests.
  - [x] Run fmt, clippy, tests, rustdoc, JS syntax check and final render check.
- **Verification:** 131 unit tests, 36 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`),
  web JS syntax check and `git diff --check` pass. A 640x360 30-fps CLI render
  was inspected: moving copies have crisp white borders, the borders fade as
  the copies settle, and the final image is borderless.

### CR-050 — Grid showcase global effect

- **Status:** done on `feature/grid-showcase`.
- **Request:** add a global effect where images are displayed in a grid layout
  on a black background, each slowly zooms in to fill the whole screen, stays
  for a set period, then the next image slides in.
- **Design:**
  - New optional top-level `[showcase]` section that replaces the normal image
    timeline while enabled. Canvas is black, images are laid out in an
    automatic grid (columns/rows derived from the image count) with a
    configurable gap, and each grid tile uses the image's source aspect.
  - Timeline: grid overview for `grid_duration`; for each image a slow zoom
    from its grid cell to a cover-fitted fullscreen frame over `zoom_duration`,
    a fullscreen hold for `stay_duration`, then a slide of the current image
    out in `direction` while the grid (containing the next image) slides in
    over `slide_duration`; the last image ends on its fullscreen hold.
  - Options: `enabled`, `grid_duration` (default `1.5`), `zoom_duration`
    (default `3.0`), `stay_duration` (default `2.0`), `slide_duration`
    (default `0.8`), `direction` (default `left`), `easing` (default
    `ease-in-out-cubic`) and `grid_gap` (default `0.02` as a fraction of the
    shorter canvas side).
  - Per-image animations, motion and `[transition]` are bypassed while the
    showcase is active; per-image/global static effects and watermark are still
    respected. Grid tiles contain-fit each image into its cell, while the
    fullscreen zoom and hold cover-fit it to fill the canvas without stretching.
- **Tasks:**
  - [x] Add showcase config/resolved types, validation, timeline helpers, docs and `init` hints.
  - [x] Implement grid layout, thumbnail preparation and showcase frame renderer.
  - [x] Expose showcase controls in the web UI.
  - [x] Update README, crate docs, schema and tests.
  - [x] Run fmt, clippy, tests, rustdoc, JS syntax check and render check.
- **Verification:** 137 unit tests, 37 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`),
  web JS syntax check and `git diff --check` pass. A 640x360 12-fps render with
  four mixed-aspect images was inspected: the grid is black with contained
  tiles, each tile zooms to fullscreen without stretching, the hold stays
  fullscreen, and the slide moves the current image out while the next grid
  enters.

### CR-051 — Configurable burn fire colour

- **Status:** done on `feature/burn-fire-color`.
- **Request:** on the `burn` transition it should be possible to change the fire
  colour.
- **Design:**
  - Add optional `burn_fire_color` (CSS colour, default `#ff7a1a`) to entry,
    exit and sub-animation config.
  - Resolve and validate it alongside the other burn options, carry it through
    `ResolvedAnimation` and `AnimationState`, and tint the burn embers, hot core
    and glow halo with it while keeping heat/spark variation and glow brightness.
  - Expose a fire colour field in the web UI and update init hints, README,
    schema and tests.
- **Tasks:**
  - [x] Add `burn_fire_color` config field, resolution, validation and init hints.
  - [x] Carry the colour through `AnimationState` and tint the burn ember palette.
  - [x] Expose the option in the web UI and update README/schema.
  - [x] Add unit, integration and schema coverage.
  - [x] Run fmt, clippy, tests, rustdoc, JS syntax check and render check.
- **Verification:** 137 unit tests, 37 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`),
  web JS syntax check and `git diff --check` pass. A 320x180 20-fps burn render
  was inspected with the default `#ff7a1a`, green `#00ff00` and blue `#3388ff`
  flames: each rail, glow halo and hot core adopts the chosen colour while
  preserving the dark char band and brighter core gradient.

### CR-052 — Center image option for corner converge

- **Status:** done on `feature/corner-converge-center-image`.
- **Request:** on `corner-converge`, provide an option to place the image in
  the center scaled down while the copies fly in behind it and converge on the
  center image, which scales up to fill the screen.
- **Design:**
  - Add optional boolean `converge_center_image` (default `false`) to entries,
    exits and sub-animations, preserving the existing transition when off.
  - When enabled, draw a centered upright copy in front of the four moving
    copies. It starts at `converge_scale` and grows to 1.0 as convergence
    completes, while the bordered copies fly in behind it.
  - The center image stays aligned with the animated image center, ignores
    copy rotation/stagger, and is pixel-identical to the normal image at
    completion. On exits/out sub-animations it shrinks and fades out so the
    backdrop is fully revealed when the transition ends; pulse shrinks and
    regrows it without fading.
  - Expose a Center image checkbox in the web UI and update init hints, README,
    schema and tests.
- **Tasks:**
  - [x] Add `converge_center_image` config field, resolution and init hints.
  - [x] Carry the option and exit direction through `AnimationState`.
  - [x] Render the scaled center image in front of converging copies with exit fade.
  - [x] Expose the option in the web UI and update README/schema.
  - [x] Add unit, integration and schema coverage.
  - [x] Run fmt, clippy, tests, rustdoc, JS syntax check and render check.
- **Verification:** 137 unit tests, 39 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`),
  web JS syntax check and `git diff --check` pass. A 480x270 20-fps render with
  `converge_center_image = true` on entry and exit was inspected: the centered
  image starts at `converge_scale` in front of the bordered copies, the copies
  fly in behind it, the center image grows to fill the frame, and on exit it
  shrinks and fades out while the copies separate to reveal the next image.

### CR-053 — Border on the corner converge center image

- **Status:** done on `feature/corner-converge-center-border`.
- **Request:** add a border to the main image too.
- **Design:**
  - Apply the existing `converge_border` width and `converge_border_color`
    to the centered main image when `converge_center_image` is enabled.
  - The center border follows the same easing as the copy borders: strongest
    while the image is scaled down and fading out as it grows to fill the
    frame, so the settled image stays borderless and pixel-identical.
  - Keep the center border independent of copy stagger/rotation and document
    that the border options cover both copies and the center image.
- **Tasks:**
  - [x] Share border painting between the moving copies and the center image.
  - [x] Draw and fade the center image border during convergence and exit.
  - [x] Update README and config docs for the shared border options.
  - [x] Update integration coverage for the bordered center image.
  - [x] Run fmt, clippy, tests, rustdoc, JS syntax check and render check.
- **Verification:** 137 unit tests, 39 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`),
  web JS syntax check and `git diff --check` pass. A 480x270 20-fps render with
  `converge_center_image = true` and `converge_border = 0.025` was inspected:
  the centered image carries a white border while scaled down, the border
  fades as it grows to fill the frame, and it is borderless at the settled
  frame and when `converge_border = 0`.

### CR-054 — Smaller starting scale for the corner converge center image

- **Status:** done on `feature/corner-converge-center-scale`.
- **Request:** make the main image smaller when starting.
- **Design:**
  - Give the optional center image its own starting scale,
    `converge_center_scale` (0.1–3.0, default `0.4`), so it starts noticeably
    smaller than the corner copies' `converge_scale` (default `0.65`).
  - The center image grows from `converge_center_scale` to 1.0 as convergence
    completes, and shrinks back to it on exits without changing the settled or
    final frame. Expose the option in the web UI and document/validate it.
- **Tasks:**
  - [x] Add `converge_center_scale` config field, resolution, validation and init hints.
  - [x] Carry the center scale through `AnimationState` and rendering.
  - [x] Expose the option in the web UI and update README/schema.
  - [x] Add unit, integration and schema coverage.
  - [x] Run fmt, clippy, tests, rustdoc, JS syntax check and render check.
- **Verification:** 137 unit tests, 39 integration tests, 3 schema tests and 1
  doctest pass; formatting, Clippy (`-D warnings`), rustdoc (`-D warnings`),
  web JS syntax check and `git diff --check` pass. A 480x270 20-fps render with
  `converge_center_image = true`, `converge_scale = 0.55` and default
  `converge_center_scale = 0.4` was inspected: the centered main image starts
  visibly smaller than before and grows to fill the frame as the copies
  converge behind it.

### CR-055 — Per-image disable-crossfade option

- **Status:** done on `feature/image-disable-crossfade` (uncommitted).
- **Request:** add an option to disable crossfade between next transition in
  image config.
- **Design:**
  - Add optional boolean `disable_crossfade` to `[[images]]` (default `false`).
    When true on an image, the boundary from that image to the next image is a
    hard cut with zero crossfade frames while other boundaries keep their
    configured crossfade.
  - The flag applies to the outgoing image boundary (ignored on the last image)
    and only affects crossfade, not carousel transitions. Expose a checkbox in
    the web UI and update init hints, README, schema and tests.
- **Tasks:**
  - [x] Add `disable_crossfade` image config field and resolved flag.
  - [x] Zero the crossfade frame count for disabled outgoing boundaries.
  - [x] Expose the option in the web UI and update README/init hints/schema.
  - [x] Add config and render integration coverage.
  - [x] Run fmt, clippy, tests, rustdoc, JS syntax check and render check.
- **Verification:** 185 unit and integration tests and 1 doctest pass; fmt,
  Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax and
  `git diff --check` pass. An ffmpeg render verifies a hard cut at the selected
  boundary and a blended transition at the next boundary.

### CR-056 — Node-based transition graphs

- **Status:** done on `feature/node-graph-transitions` (ready to merge).
- **Request:** build a node-based system for creating transition effects in
  `animation_builder` that can reimplement all existing transition/animation
  effects.
- **Design:**
  - Add a serializable `node_graph` (alias `graph`) definition to animation
    configs and a new `AnimationKind::NodeGraph` entry/exit/sub-animation type.
  - Compile node lists into a validated, topologically ordered graph
    (`src/node_graph.rs`), rejecting missing/duplicate IDs, unknown ports,
    scalar/state mismatches and cycles with messages naming the node.
  - Provide scalar source nodes (`reveal`, `progress`, `constant`), scalar
    processing (`ease`, math operations), state-producing `transform` and
    effect nodes matching every built-in transition, and a `merge` node whose
    composition matches overlapping native animations.
  - Evaluate compiled graphs in `animation::apply` so entries, exits and
    `in`/`out`/`pulse` sub-animations share the existing state/render path.
  - Preserve native parity including derived default seeds through the outer
    animation label; expose `builtin_preset(kind)` for every built-in kind.
- **Tasks:**
  - [x] Add `NodeGraphConfig`/`GraphNodeConfig` types, validation, compilation and evaluator.
  - [x] Integrate `AnimationKind::NodeGraph` into config resolution and animation evaluation.
  - [x] Implement scalar math/easing, transform, merge and effect nodes for all 16 built-in kinds.
  - [x] Add built-in graph presets for every existing animation kind and default-seed parity.
  - [x] Update README, init hints, schema and schema tests.
  - [x] Add unit tests for validation, custom graphs and merge semantics, plus state and real-render parity across all effects and modes.
  - [x] Run fmt, clippy, tests, rustdoc, and an ffmpeg render check.
- **Verification:** 143 unit tests, 3 schema tests, 1 node-graph render parity
  test, 40 render-pipeline tests, 4 disable-crossfade tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`) and `git diff --check`
  pass. An ffmpeg render with node-graph entry/exit transitions produced a
  1920x1080 20-fps 48-frame video.

### CR-057 — Node graph web editor and preview

- **Status:** done on `feature/node-graph-ui`.
- **Request:** build a web UI to create and edit node-based transition graphs
  and preview the resulting animation.
- **Design:**
  - Add `node-graph` to entry, exit and sub-animation type selectors in the web
    editor, creating a default graph the first time it is selected.
  - Add an inline node graph editor with preset loading for every built-in
    type, scalar/state/effect node creation, rename/remove/type changes,
    port and merge-source selectors, output-node selection, draggable cards
    and live connection edges.
  - Reuse the existing entry/exit/sub-animation preview endpoint and GIF
    renderer; node graphs open their preview automatically, show render
    validation errors inline, and refresh on graph edits.
  - Expose effect tuning fields (including every effect-specific option) on
    effect nodes and scalar fields/ports on transform, ease and math nodes.
- **Tasks:**
  - [x] Add node graph types, presets and editor UI to the embedded page.
  - [x] Wire preview auto-open and refresh for graph edits.
  - [x] Add backend preview regression coverage for custom graphs, exit/sub
    modes and invalid graph errors.
  - [x] Update README web interface and limits documentation.
  - [x] Run fmt, clippy, tests, rustdoc, JS syntax check, HTTP smoke test and
    diff check.
- **Verification:** 144 unit tests, 3 disable-crossfade tests, 1 node-graph
  render parity test, 40 render-pipeline tests, 4 schema tests and 1 doctest
  pass; fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax
  and `git diff --check` pass. A served-UI HTTP smoke test saved a custom
  node-graph entry config, received GIF previews for entry/exit (200
  `image/gif`), and got a 400 inline-ready error for an invalid graph output.

### CR-058 — Full-width node graph editor

- **Status:** done on `feature/node-editor-full-width`.
- **Request:** make the node editor full width instead of single column.
- **Design:**
  - Mark active node-graph animation boxes in the web UI so they span all
    columns of the entry/exit animation grid.
  - Size the graph canvas and edge overlay to the available stage width so
    the editor uses the full row.
- **Tasks:**
  - [x] Toggle the active layout class when an animation is or becomes
    `node-graph`.
  - [x] Span active node-graph boxes across the animation grid and fill the
    graph canvas width.
  - [x] Run JavaScript syntax, diff and test checks.
- **Verification:** JavaScript syntax and `git diff --check` pass; full test
  suite passes.

### CR-059 — Full-width web pages

- **Status:** done on `feature/full-width-pages`.
- **Request:** make the pages full width.
- **Design:** remove the 920px centered cap from the shared `<main>` layout so
  both home and editor pages use the available viewport width.
- **Tasks:**
  - [x] Expand the shared main layout to full width.
  - [x] Run JavaScript syntax, diff and test checks.
- **Verification:** JavaScript syntax and `git diff --check` pass; full test
  suite passes.

### CR-060 — Timeline editor for transition and motion effects

- **Status:** done on `feature/effect-timeline`.
- **Request:** instead of per-image effect select boxes, provide a timeline
  where transition effects and motion effects can be placed, moved, resized
  and edited.
- **Design:**
  - Replace the per-image cards and animation type select boxes with a global
    timeline: an image clip track, an Entry/Exit lane, a Sub-effects lane and a
    Motion lane, plus a draggable/clickable palette for every transition and
    motion effect.
  - Dropping (or click-arming then clicking) an effect on a lane places it at
    that image/time: entry/exit replaces that image's entry or exit effect,
    sub-effects add a timed sub-animation, and motion places or replaces the
    image's motion window. Dropping or clicking an existing block with another
    effect replaces its type while keeping its timing.
  - Sub-animation and motion blocks can be dragged within their image slot and
    resized from their right edge; entry/exit blocks resize from the slot edge.
    Images can be selected and reordered, resized, removed or edited in the
    inspector, which keeps duration/fit/crossfade, image effects, animation
    options, node graph editing and inline previews.
  - Add optional `start`/`duration` timing to `MotionConfig` / `ResolvedMotion`
    so motion windows are real in rendering and preview, not UI-only. Motion
    defaults to the whole slot; windows clamp to remaining image time and
    starts at or after the image end are skipped. Add a `motion` preview kind
    so motion blocks have inline GIF previews.
  - Preserve preview visibility per selected block across timeline rerenders.
- **Tasks:**
  - [x] Add motion window config/resolution/render timing and schema docs.
  - [x] Add motion preview kind and backend regression coverage.
  - [x] Build timeline UI with palette, lanes, blocks, drag/resize, inspector
    and per-block previews; keep node graph editor and template behavior.
  - [x] Add config and render tests for timed motion windows.
  - [x] Update README web interface, motion and limits documentation.
  - [x] Run fmt, clippy, tests, rustdoc, JS syntax, diff check and HTTP smoke
    test; then merge to `main`.
- **Verification:** 145 unit tests, 3 disable-crossfade tests, 1 node-graph
  render parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest
  pass; fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax
  and `git diff --check` pass. A served-UI HTTP smoke test confirmed the timeline
  markup, saved a session with timed `wave` motion, returned 200 `image/gif`
  previews for entry, exit and motion, and rejected a negative motion start with
  a 400 validation error.

### CR-061 — Slider controls instead of numeric inputs

- **Status:** done on `feature/slider-controls`.
- **Request:** replace numeric input fields in the web UI with sliders.
- **Design:**
  - Add a reusable slider control (`range` input plus value readout and
    reset-to-default button) and route `numberControl`, `integerControl` and
    all static numeric fields (output, transition, showcase, watermark) through
    it. Optional/unset fields display their placeholder/default and reset back
    to an omitted config value; required values clamp or keep a valid default.
  - Widen slider bounds automatically when an existing config value falls
    outside the default range, and derive timeline timing bounds from the
    selected image's duration.
  - Replace the ripple count/range text field with paired integer sliders and
    keep all preview refresh, validation and timeline re-render behavior.
- **Tasks:**
  - [x] Add slider CSS, helper, reset behavior and focus preservation across
    timeline rerenders.
  - [x] Convert static settings and dynamic effect/motion/effects/node-graph,
    timeline and ripple count numeric fields to sliders.
  - [x] Update README and add regression coverage.
  - [x] Run fmt, Clippy, tests, rustdoc, JS syntax, slider harness, diff check
    and web smoke test; then merge to `main`.
- **Verification:** 146 unit tests, 3 disable-crossfade tests, 1 node-graph
  parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax,
  slider helper harness and `git diff --check` pass. A served-UI HTTP smoke
  test confirmed the page serves the slider markup with no number inputs and
  the sessions/templates APIs return 200.

### CR-062 — Two-column editor and animation inspector layout

- **Status:** done on `feature/two-column-layout`.
- **Request:** make the session management interface a full-width two-column
  layout with session properties and global animations on the left and image
  properties on a larger right column; lay out sub-animation configuration in
  two columns with the preview on the left and settings on the right.
- **Design:**
  - Wrap the editor cards in a full-width CSS grid: a narrower left column for
    session/output properties, transition, showcase, watermark, global motion,
    global effects, template image, actions and rendered video, and a wider
    right column for image/timeline properties.
  - Add a two-column split to animation inspectors: preview column first,
    configuration column second, with node-graph editors remaining full-width
    below the split.
  - Collapse the main layout and inspector split to one column on narrow
    screens.
- **Tasks:**
  - [x] Restructure editor markup into left global/session and right
    image/timeline columns with responsive sizing.
  - [x] Split entry/exit, sub-animation and motion inspectors into preview and
    configuration columns.
  - [x] Update README and add regression coverage.
  - [x] Run fmt, Clippy, tests, rustdoc, JS checks and HTTP smoke test; then
    merge to `main`.
- **Verification:** 147 unit tests, 3 disable-crossfade tests, 1 node-graph
  parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax,
  slider helper harness and `git diff --check` pass. HTML structure validation
  confirmed balanced nesting, unique IDs and no missing script-referenced IDs.
  A served-UI HTTP smoke test confirmed the two-column layout and slider markup
  are served, sessions/templates APIs return 200, an uploaded image saves and
  exports usrcfg, and an entry preview returns a 200 `image/gif`.

### CR-063 — Top-of-column actions and explicit two-column sub-animation config

- **Status:** done on `feature/editor-actions-top-sub-config`.
- **Request:** move the rendered video, Save, Render video and Download usrcfg
  to the top of the second column, and make the sub-animation configuration
  two columns (preview first, settings second).
- **Design:**
  - Move the primary action bar, status line and rendered-video card from the
    bottom of the left column to the top of the wider right column, above the
    Images card; keep Delete session in the left column.
  - Keep the sub-animation inspector in a two-column preview/config split, open
    its preview automatically on selection, and lay out the sub-animation
    fields in two columns within the config side (collapsing on mobile).
- **Tasks:**
  - [x] Move rendered video and Save / Render video / Download usrcfg to the
    top of the second column.
  - [x] Open the sub-animation preview automatically and arrange its
    configuration in two columns.
  - [x] Update README and add regression coverage.
  - [x] Run fmt, Clippy, tests, rustdoc, JS checks, HTML validation and HTTP
    smoke test; then merge to `main`.
- **Verification:** 148 unit tests, 3 disable-crossfade tests, 1 node-graph
  parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax,
  slider helper harness, HTML structure validation and `git diff --check`
  pass. A served-UI HTTP smoke test confirmed the action bar, status and
  rendered-video container precede the Images card in the second column, the
  sub-animation two-column markup and automatic preview are served, and session
  APIs plus an entry preview still return 200.

### CR-064 — Full-width single-column timeline at the top

- **Status:** done on `feature/top-full-width-timeline`.
- **Request:** put the timeline at the top, as a single full-width column.
- **Design:**
  - Add a dedicated full-width Timeline card above the two-column editor
    layout; render the palette and full-width timeline scroller there in one
    column.
  - Keep the image/animation inspector in the right column under the primary
    actions and Images controls; preserve scroll position and slider focus
    across the split mount points.
  - Update the empty state and add-transition scrolling to target the new
    timeline container.
- **Tasks:**
  - [x] Move timeline mounting to a full-width single-column card at the top.
  - [x] Render the inspector in the second column and preserve timeline
    scroll/focus behavior.
  - [x] Update README and add regression coverage.
  - [x] Run fmt, Clippy, tests, rustdoc, JS checks, HTML validation and HTTP
    smoke test; then merge to `main`.
- **Verification:** 149 unit tests, 3 disable-crossfade tests, 1 node-graph
  parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax,
  slider helper harness, HTML structure validation and `git diff --check`
  pass. A served-UI HTTP smoke test confirmed the full-width Timeline card
  precedes the two-column editor layout, the inspector mounts inside the
  second column, actions/video stay above the Images card, and session APIs
  plus an entry preview still return 200.

### CR-065 — Adaptive output width and height sliders

- **Status:** done on `feature/adaptive-output-size-sliders`.
- **Request:** make the Width and Height sliders adapt to the actual image
  size.
- **Design:**
  - Include the source image's pixel dimensions (`image_width` and
    `image_height`) in session and template detail responses, reading them
    from the first available image / template image.
  - Size the output width and height slider maxima from the corresponding
    source dimension, while still widening for an existing larger configured
    value.
  - Use the source dimension as the slider default and reset value when an
    image is present, retaining the app defaults and `app default` placeholder
    for empty sessions and templates.
- **Tasks:**
  - [x] Expose source image dimensions in session/template detail APIs.
  - [x] Adapt output width/height slider ranges, defaults and reset values.
  - [x] Update README and add regression coverage.
  - [x] Run fmt, Clippy, tests, rustdoc, JS checks, HTML validation and HTTP
    smoke test; then merge to `main`.
- **Verification:** 150 unit tests, 3 disable-crossfade tests, 1 node-graph
  parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax,
  slider helper and adaptive-dimension harnesses, HTML validation and
  `git diff --check` pass. A served-UI HTTP smoke test confirmed sessions and
  templates report source image dimensions, output sliders use them, and
  session APIs plus an entry preview still return 200.

### CR-066 — Static watermark preview with click-to-reposition

- **Status:** done on `feature/watermark-preview`.
- **Request:** add a preview of the watermark over the static image and allow
  repositioning it by clicking on the image.
- **Design:**
  - Render a static PNG preview of the selected image with the current output
    canvas, fit, effects and watermark applied, but without entry/exit
    animation or motion; expose session and template watermark-preview API
    endpoints that return the PNG plus its output-canvas dimensions.
  - Add a live preview to the Watermark card, refreshed after edits and when
    the selected image changes; show a clear placeholder until an image is
    available.
  - Map clicks on the preview from displayed-image pixels to output-canvas
    pixels, clamp them to the configurable `x`/`y` bounds, update the X/Y
    sliders, and refresh the preview.
- **Tasks:**
  - [x] Add static preview rendering and session/template preview endpoints.
  - [x] Add the Watermark card preview and click-to-reposition mapping.
  - [x] Update README and add regression coverage.
  - [x] Run fmt, Clippy, tests, rustdoc, JS checks, HTML validation and HTTP
    smoke test; then merge to `main`.
- **Verification:** 152 unit tests, 3 disable-crossfade tests, 1 node-graph
  parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax,
  slider and watermark-click harnesses, HTML structure validation and
  `git diff --check` pass. A served-UI HTTP smoke test confirmed the watermark
  preview markup and endpoints serve static PNG previews for sessions and
  templates with output-canvas dimension headers, moving X/Y changes the
  render, missing images/templates return errors, and existing animation
  previews still return GIFs.

### CR-067 — Multi-column global settings above timeline with width-fitted timeframe

- **Status:** done on `feature/global-settings-timeline-fit`.
- **Request:** move the global settings above the timeline, arrange them in
  multiple columns, and scale the timeline timeframe to fit the page width.
- **Design:**
  - Move the session/global card group (session properties, transition,
    showcase, watermark, global motion, global effects and template image) out
    of the old left column into a responsive multi-column grid above the
    full-width Timeline card.
  - Place the remaining actions, rendered video and Images card at full width
    below the timeline while preserving all existing editor behavior.
  - Compute timeline pixels-per-second from the measured timeline container
    width minus its fixed label column so the full duration fits the page
    width; re-render on window/container width changes and extend ruler tick
    steps for long sequences.
- **Tasks:**
  - [x] Move global settings into a responsive multi-column grid above the
    timeline and update the remaining editor layout.
  - [x] Scale timeline lanes and ruler/effect positions to the available page
    width and react to resizes.
  - [x] Update README and add regression coverage.
  - [x] Run fmt, Clippy, tests, rustdoc, JS checks, HTML validation and HTTP
    smoke test; then merge to `main`.
- **Verification:** 153 unit tests, 3 disable-crossfade tests, 1 node-graph
  parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax,
  slider, timeline-scale and watermark-click harnesses, HTML structure
  validation and `git diff --check` pass. A served-UI HTTP smoke test confirmed
  the responsive multi-column global-settings grid precedes the full-width
  timeline and Images section, the width-fitting/ResizeObserver code and CSS
  are served, and session, watermark-preview and animation-preview APIs still
  return 200.

### CR-068 — Two-column global settings with two-column fixed-height panels

- **Status:** done on `feature/two-column-global-settings-panels`.
- **Request:** make the global settings row two columns, split long panels into
  two columns, and give the panels a fixed height.
- **Design:**
  - Change the global settings grid from auto-fit to two equal columns, with a
    single-column fallback on narrow screens.
  - Give each global settings card a fixed 460px height with internal
    vertical scrolling for longer contents.
  - Lay out card field grids in two columns, and split the Watermark panel into
    preview and two-column fields side by side (stacking on narrow screens).
- **Tasks:**
  - [x] Make the global settings row two columns with fixed-height scrollable
    panels.
  - [x] Split long panel contents into two columns, including the Watermark
    preview/fields layout.
  - [x] Update README and regression coverage.
  - [x] Run fmt, Clippy, tests, rustdoc, JS checks, HTML validation and HTTP
    smoke test; then merge to `main`.
- **Verification:** 153 unit tests, 3 disable-crossfade tests, 1 node-graph
  parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax,
  slider and timeline-scale harnesses, HTML structure validation and
  `git diff --check` pass. A served-UI HTTP smoke test confirmed the
  two-column fixed-height scrollable global settings grid, two-column field
  grids, side-by-side Watermark panel and responsive fallbacks are served, and
  the watermark preview endpoint still returns a PNG.

### CR-069 — Tab-based global settings container

- **Status:** done on `feature/tabbed-global-settings`.
- **Request:** put the global settings panels in a tab-based container.
- **Design:**
  - Replace the two-column card grid with an accessible tab bar and one
    fixed-height scrollable tab panel at a time.
  - Tabs cover Session, Transition, Grid showcase, Watermark, Global motion,
    Global effects and (for templates) Template image.
  - Keep two-column field layouts inside panels, preserve the side-by-side
    Watermark preview layout, and support click, ArrowLeft/ArrowRight, Home
    and End tab navigation.
  - Hide the Template image tab in session editors and fall back to Session
    if it was active when switching modes.
- **Tasks:**
  - [x] Convert global settings cards into tab buttons and tab panels.
  - [x] Add tab activation, keyboard navigation and template-tab handling.
  - [x] Update README and regression coverage.
  - [x] Run fmt, Clippy, tests, rustdoc, JS checks, HTML validation and HTTP
    smoke test; then merge to `main`.
- **Verification:** 153 unit tests, 3 disable-crossfade tests, 1 node-graph
  parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax,
  slider, timeline-scale and settings-tab harnesses, HTML structure/tab
  markup validation and `git diff --check` pass. A served-UI HTTP smoke test
  confirmed the tablist markup, fixed-height scrollable tab panels, tab
  activation/keyboard code and watermark preview API are served.

### CR-070 — Timeline node properties popup

- **Status:** done on `feature/timeline-node-properties-popup`.
- **Request:** when clicking a node on the timeline, display its properties as
  a popup with a close button.
- **Design:**
  - Move the timeline inspector mount point out of the Images card into a
    fixed modal-style popup dialog with a header, close button, backdrop and
    internal scrolling.
  - Open the popup when clicking timeline image clips or effect blocks, and
    when placing effects through the palette; keep it open across property
    edits and close it on the Close button, backdrop click or Escape.
  - Reset popup state when leaving or reloading an editor and when removing a
    transition.
- **Tasks:**
  - [x] Add the popup markup, styles and close controls.
  - [x] Open the properties popup on timeline node clicks and preserve edits.
  - [x] Update README and regression coverage.
  - [x] Run fmt, Clippy, tests, rustdoc, JS checks, HTML validation and HTTP
    smoke test; then merge to `main`.
- **Verification:** 154 unit tests, 3 disable-crossfade tests, 1 node-graph
  parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax,
  slider, settings-tab and inspector-popup close harnesses, HTML structure
  validation and `git diff --check` pass. A served-UI HTTP smoke test
  confirmed the popup dialog markup, close/backdrop/Escape handlers and
  open-on-timeline-node-click code are served.

### CR-071 — Compact anchored timeline properties popup

- **Status:** done on `feature/compact-timeline-properties-popup`.
- **Request:** make the timeline properties popup a popup menu type instead of a
  modal, and more compact.
- **Design:**
  - Remove the full-screen backdrop and modal sizing; render a compact
    fixed-position popover anchored below the selected timeline node, flipping
    above/inside the viewport when it would overflow, and repositioning on
    window resize.
  - Narrow the popup to 640px max width, constrain height to 72vh/620px, and
    tighten header, typography, spacing and control sizes inside the popup.
  - Use a small `✕` Close button; dismiss on outside pointerdown or Escape
    instead of backdrop clicks, while ignoring pointerdown on timeline nodes so
    selecting another node switches the popup contents.
- **Tasks:**
  - [x] Replace modal/backdrop layout with a compact anchored popover.
  - [x] Reposition on render and resize, and update dismiss behavior.
  - [x] Update tests, README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc, JS checks, HTML validation and HTTP
    smoke test; then merge to `main`.
- **Verification:** 154 unit tests, 3 disable-crossfade tests, 1 node-graph
  parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax,
  slider, settings-tab and compact inspector-popup positioning/close harnesses,
  HTML structure validation and `git diff --check` pass. A served-UI HTTP smoke
  test confirmed the non-modal compact popup markup, anchored positioning and
  outside-click/Escape dismiss handlers are served.

### CR-072 — Fixed picture-in-picture config editor popup

- **Status:** done on `feature/pip-fixed-node-config-editor`.
- **Request:** make all the config editor a PiP-like compact popup in a fixed
  place.
- **Design:**
  - Dock the timeline node properties/config editor as a compact
    picture-in-picture panel fixed to the bottom-right corner for every node
    type instead of anchoring it to the selected timeline block.
  - Use a 440px maximum width, 64vh/560px maximum height, single-column
    inspector layout, and a capped preview frame height so the editor stays
    compact and scrolls internally.
  - Remove viewport-coordinate anchoring and resize reposition logic; keep
    outside-click, Escape and Close-button dismissal.
- **Tasks:**
  - [x] Dock the properties editor as a fixed bottom-right PiP popup.
  - [x] Compact the inspector layout/preview and remove anchoring logic.
  - [x] Update tests, README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc, JS checks, HTML validation and HTTP
    smoke test; then merge to `main`.
- **Verification:** 154 unit tests, 3 disable-crossfade tests, 1 node-graph
  parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax,
  slider, settings-tab and inspector-popup close harnesses, HTML/CSS
  structure validation and `git diff --check` pass. A served-UI HTTP smoke
  test confirmed the fixed bottom-right PiP popup styles, compact single-column
  inspector markup, and outside-click/Escape/Close dismiss handlers are served.

### CR-073 — Single-column popup config editor

- **Status:** done on `feature/single-column-popup-editor`.
- **Request:** make the popups single column, not two columns.
- **Design:**
  - Remove the duplicate two-column split rule that overrode the compact popup,
    and keep the preview and config columns stacked in one column.
  - Force every field grid inside the popup—animation config grids,
    sub-animation grids, node graph node-card grids, sub-animation rows—to a
    single column, and stack node graph toolbar controls and node port rows.
- **Tasks:**
  - [x] Make all popup inspector layouts single column.
  - [x] Update regression tests, README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc, JS checks, HTML/CSS validation and
    HTTP smoke test; then merge to `main`.
- **Verification:** 154 unit tests, 3 disable-crossfade tests, 1 node-graph
  parity test, 41 render-pipeline tests, 4 schema tests and 1 doctest pass;
  fmt, Clippy (`-D warnings`), rustdoc (`-D warnings`), JavaScript syntax,
  slider and popup close harnesses, HTML/CSS single-column popup validation
  and `git diff --check` pass. A served-UI HTTP smoke test confirmed the
  single-column popup grid/split overrides are served.

### CR-074 — Convert to a multi-package Cargo workspace

- **Status:** done on `feature/workspace-packages`.
- **Request:** convert the project to a workspace and split it into multiple
  packages.
- **Design:**
  - Root virtual/package workspace with shared package metadata and workspace
    dependencies.
  - `crates/core` (`animation_builder_core`): animation, app config, config,
    effects, logging, motion, node graph and watermark modules.
  - `crates/render` (`animation_builder_render`): render pipeline, ffmpeg
    wrapper and the `Engine` facade.
  - `crates/web` (`animation_builder_web`): web interface server and embedded
    HTML.
  - Root `animation_builder` package stays the CLI binary and public facade,
    re-exporting the same module and type paths for API compatibility.
- **Tasks:**
  - [x] Move modules into core, render and web packages.
  - [x] Wire workspace metadata, dependencies and cross-package imports.
  - [x] Keep root library API compatibility through re-exports.
  - [x] Update README and run fmt, Clippy, tests and rustdoc.
- **Verification:** 154 unit tests (103 core + 30 render + 21 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`) and
  rustdoc (`-D warnings`) pass.

### CR-075 — Timeline tab in the web editor

- **Status:** done on `feature/timeline-tab`.
- **Request:** put the timeline in a tab too.
- **Design:**
  - Move the timeline card into the tabbed editor panel container as a
    `Timeline` tab with `role="tab"`/`role="tabpanel"` markup, placed after
    Session and before Transition.
  - Remove the standalone timeline card below the tabs so screen actions and
    the Images card follow the tab container directly.
  - Reflow/rescale the timeline when its tab is opened so width calculations
    use the visible panel width.
- **Tasks:**
  - [x] Add the Timeline tab button and panel, and remove the standalone card.
  - [x] Trigger timeline resize scheduling when switching to the Timeline tab.
  - [x] Update regression tests, README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML checks.
- **Verification:** 154 unit tests (103 core + 30 render + 21 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-076 — Auto-height tab panels

- **Status:** done on `feature/tab-content-auto-height`.
- **Request:** tab content need not have a fixed height.
- **Design:**
  - Remove the fixed `460px` height and internal vertical scrolling from
    `.global-settings-panel` so each tab panel sizes to its content.
  - Update tests, README and PLAN.
- **Tasks:**
  - [x] Remove fixed height and internal scroll styles from tab panels.
  - [x] Update regression test and README.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 154 unit tests (103 core + 30 render + 21 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax and `git diff --check` pass.

### CR-077 — Global tab with vertical child tabs

- **Status:** done on `feature/global-tab-subtabs`.
- **Request:** move all tabs except Timeline into a single tab named `Global`,
  with all child tabs shown as vertical tabs inside it.
- **Design:**
  - Keep top-level editor tabs `Timeline` and `Global`, with Timeline active by
    default.
  - Nest Session, Transition, Grid showcase, Watermark, Global motion, Global
    effects and Template image as vertical child tabs inside the Global panel.
  - Add separate top-level and child tab selection state/helpers, preserve
    keyboard navigation (left/right for top-level, up/down for vertical child
    tabs), and keep timeline resize scheduling when Timeline is shown.
  - Update styles for the vertical child-tab sidebar and nested panels.
- **Tasks:**
  - [x] Restructure editor tab markup into Timeline and Global with vertical
    child tabs.
  - [x] Update tab state/helpers, keyboard handling and styles.
  - [x] Update regression tests and README.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 154 unit tests (103 core + 30 render + 21 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-078 — Natural-height timeline panel

- **Status:** done on `feature/timeline-panel-auto-height`.
- **Request:** the timeline panel should not be fixed either.
- **Design:**
  - Keep the Timeline tab panel free of fixed/max heights and internal vertical
    scrolling, matching the other editor tab panels.
  - Replace fixed timeline ruler/image-lane heights with minimum heights so
    rows can grow naturally.
- **Tasks:**
  - [x] Remove remaining fixed timeline row heights and guard the panel rule.
  - [x] Update regression test and README.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 154 unit tests (103 core + 30 render + 21 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-079 — Left-align vertical tab labels

- **Status:** done on `feature/vertical-tab-label-align`.
- **Request:** vertical tab labels should be left aligned.
- **Design:**
  - Override the shared button flex centering for child tabs with
    `justify-content: flex-start` alongside `text-align: left`.
- **Tasks:**
  - [x] Left-align vertical child tab labels.
  - [x] Add regression assertion and update README/PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 154 unit tests (103 core + 30 render + 21 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`) and `git diff --check` pass.

### CR-080 — Compact editor UI

- **Status:** done on `feature/compact-ui`.
- **Request:** make the UI more compact, merge the Sessions back button with
  the heading, reduce panel padding, use smaller buttons, and move Add images
  inside the Timeline panel.
- **Design:**
  - Move the Sessions back button into the sticky header beside the app
    heading, showing it only while editing; reduce base typography, control,
    button and card spacing sizes.
  - Move the Add images drop target, Add transition button and template
    hint into the Timeline panel header; remove the standalone Images card
    while keeping screen actions, status and rendered video in the column
    below the tabs.
- **Tasks:**
  - [x] Compact shared controls, buttons, cards and timeline/inspector bars.
  - [x] Merge the Sessions back button into the header.
  - [x] Move Add images into the Timeline panel and remove the old Images card.
  - [x] Add regression tests and update README/PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 155 unit tests (103 core + 30 render + 22 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-081 — Header action buttons and plain back button

- **Status:** done on `feature/header-actions`.
- **Request:** move Delete this session, Save, Render video and Download usrcfg
  to the top panel, and remove "Sessions" from the back button.
- **Design:**
  - Host the editor action buttons in a compact wrapping group in the sticky
    header, shown only in the editor; keep status and rendered video below the
    tabs.
  - Relabel the back button to `← Back`.
- **Tasks:**
  - [x] Move editor action buttons into the header and update visibility toggles.
  - [x] Rename the back button and remove stale placement CSS.
  - [x] Update regression tests and README/PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 155 unit tests (103 core + 30 render + 22 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-082 — Properties sidebar shown only on node selection

- **Status:** done on `feature/properties-sidebar`.
- **Request:** make the properties popup panel a sidebar that is only visible
  when any node is selected.
- **Design:**
  - Dock the properties panel as a right-hand grid sidebar beside the editor
    content, with a single-column inspector layout and a compact mobile drawer.
  - Stop defaulting the timeline selection to image 0; show the sidebar only
    while a timeline node is selected, and clear the selection via Close,
    Escape, or clicking empty timeline space.
- **Tasks:**
  - [x] Convert the popup markup and styles to a docked selection sidebar.
  - [x] Tie sidebar visibility to selection and remove default selection.
  - [x] Update timeline selection/deselection events and tests.
  - [x] Update README.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 155 unit tests (103 core + 30 render + 22 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-083 — Responsive top menubar

- **Status:** done on `feature/responsive-menubar`.
- **Request:** convert the top buttons to a responsive menubar.
- **Design:**
  - Present Save, Render video, Download usrcfg and Delete as a semantic
    `role="menubar"` of flat menu items with arrow/Home/End navigation.
  - Keep the bar inline on wide screens and let the header wrap it onto a
    full-width row with flexible items below 900px.
- **Tasks:**
  - [x] Convert header actions to an accessible responsive menubar.
  - [x] Add keyboard navigation and responsive layout rules.
  - [x] Update tests, README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 156 unit tests (103 core + 30 render + 23 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-084 — Bottom properties popup panel

- **Status:** done on `feature/bottom-properties-panel`.
- **Request:** make the properties panel popup from the bottom.
- **Design:**
  - Anchor the selection-only properties panel at the bottom center as a
    fixed popup sheet with an upward slide/fade animation, full width and
    larger height on narrow screens, and reduced-motion support.
  - Remove the docked sidebar grid layout so the timeline keeps its full width.
- **Tasks:**
  - [x] Convert the panel styles and markup to a bottom popup.
  - [x] Remove sidebar layout/classes and update selection visibility helpers.
  - [x] Update tests, README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 156 unit tests (103 core + 30 render + 23 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-085 — Group node property groups in tabs

- **Status:** done on `feature/property-group-tabs`.
- **Request:** if any node has multiple property group, group them in tab.
- **Design:**
  - Add a reusable accessible property-group tab strip (ARIA tabs, keyboard
    arrow/Home/End navigation, preserved active tab across panel re-renders)
    and use it only when a node exposes more than one visible group.
  - Group image settings and image effects; animation/sub-animation timing,
    type-specific options and node-graph editor; motion general settings and
    type-specific options.
- **Tasks:**
  - [x] Add property-group tab helper and styles.
  - [x] Group multiple property groups in image, animation, sub-animation and
    motion node inspectors.
  - [x] Update tests, README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 157 unit tests (103 core + 30 render + 24 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-086 — Local TailwindCSS and daisyUI web interface

- **Status:** done on `feature/tailwind-daisyui`.
- **Request:** replace the built-in web UI with TailwindCSS and daisyUI using
  only local files (no CDN, remote assets or node packages), and update all UI
  elements to use daisyUI components.
- **Design:**
  - Embed a precompiled local TailwindCSS v4.3.5 + daisyUI 5.0.0 stylesheet at
    `/assets/tailwind-daisyui.css` and keep only layout primitives (node graph,
    timeline, inspector popup animation, property groups) in
    `/assets/app.css`; serve both from the web server.
  - Use the daisyUI dark theme and convert static and JS-generated markup to
    Tailwind utilities and daisyUI components (`navbar`, `menubar` join/button
    group, `card`, `tabs`, `input`, `select`, `range`, `checkbox`, `badge`,
    `collapse`, `join`).
  - Repair the editor-actions keyboard listener that had been registered
    inside `setGlobalSettingsTab`.
- **Tasks:**
  - [x] Vendor local precompiled stylesheet and add minimal layout CSS.
  - [x] Convert static and JS-generated HTML to Tailwind utilities and
    daisyUI components.
  - [x] Serve `/assets/tailwind-daisyui.css` and `/assets/app.css` from the web
    server and update UI regression tests.
  - [x] Update tests, README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 158 unit tests (103 core + 30 render + 25 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass; server routes checked with curl.

### CR-087 — Animated text overlay independent of the image timeline

- **Status:** done on `feature/text-animation`.
- **Request:** add a text-based animation section where an effect is applied
  to text while it stays visible; let the user select an animation; render the
  text above the image and run its animations independently of the image
  timeline.
- **Design:**
  - Add top-level `[text_animation]` (`TextAnimationConfig` /
    `ResolvedTextAnimation`) with `text`, `type` (`TextAnimationKind`: `none`,
    `pulse`, `wave`, `bounce`, `shake`, `glow`, `rainbow`), `speed`,
    `strength`, shared text styling (`font`, `size`, `letter_spacing`,
    `color`, `opacity`, `position`, `margin`, `x`, `y`) and validation.
  - Add `text_animation::TextAnimation` to draw the text glyph-by-glyph over
    composed frames at global video time, after image compositing and the
    optional watermark; include it in normal render, grid showcase, static
    preview and preview frames so it is independent of image animations.
  - Add session/template `/text-animation-preview` GIF endpoints that render
    the text animation over a still image with image animations disabled, plus
    sanitization of uploaded font paths and empty text.
  - Add a Text animation subtab under Global settings with controls for all
    text options and a live animated preview.
- **Tasks:**
  - [x] Config model, resolution, validation and schema update.
  - [x] Animated text renderer and render/preview integration.
  - [x] Web preview endpoints, sanitization and Text animation UI.
  - [x] Tests, README and final verification.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 165 unit tests (108 core + 30 render + 27 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-088 — Percentage position sliders

- **Status:** done on `feature/position-percent-sliders`.
- **Request:** make the position sliders percentage instead of actual value.
- **Design:**
  - Add percentage formatting/conversion helpers (`canvasDimensions`,
    `percentPositionControl`, `mountPercentPositionField`) and a
    `valueSuffix` option to slider controls.
  - Show watermark and text-animation X/Y sliders as `0`–`100`% of the canvas
    width/height with a `%` badge, converting to/from stored canvas pixels.
  - Show motion clear/center X/Y sliders as percentages of the canvas too.
  - Convert watermark click-to-reposition values to percentages for the
    sliders while still storing canvas pixel coordinates.
- **Tasks:**
  - [x] Percentage slider helper and `%` value suffix.
  - [x] Update watermark, text animation and motion position sliders.
  - [x] Update tests, README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 165 unit tests (108 core + 30 render + 27 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-089 — Two-colour text transition animation

- **Status:** done on `feature/text-color-transition`.
- **Request:** add a text animation where the colour changes gradually from one
  colour to another.
- **Design:**
  - Add `TextAnimationKind::ColorTransition` (`type = "color-transition"`) and a
    `color_to` config field (default `#ff0000`); `color` is the starting
    colour and `color_to` the destination.
  - Interpolate the two RGBA colours smoothly with a cosine ping-pong over the
    existing `speed`, so the text fades from one colour to the other and back
    while remaining visible.
  - Expose the new animation kind and a "Second colour" input in the web Text
    animation panel, and update schema, README and tests.
- **Tasks:**
  - [x] Config field/kind, resolution, validation and schema.
  - [x] Renderer colour interpolation.
  - [x] Web UI controls and tests.
  - [x] Update README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 166 unit tests (109 core + 30 render + 27 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-090 — Colour transition as secondary text effect

- **Status:** done on `feature/text-secondary-effect`.
- **Request:** make the colour transition a secondary effect that is applied
  together with the primary effect.
- **Design:**
  - Remove `color-transition` from `TextAnimationKind` (primary effect) and add
    `TextAnimationSecondary` (`none`, `color-transition`) on a new
    `secondary_effect` field (accepting `secondary`/`secondary_animation`
    aliases).
  - The renderer applies secondary colour interpolation together with any
    primary shape/glow/rainbow animation; when both `rainbow` and the colour
    transition are selected, the transition colours take precedence.
  - Rename the UI primary dropdown to "Primary effect" and add a "Secondary
    effect" dropdown; update schema, README and tests.
- **Tasks:**
  - [x] Config/enum split, validation, schema and public exports.
  - [x] Combined renderer behavior and tests.
  - [x] Web UI controls, tests, README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 167 unit tests (110 core + 30 render + 27 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-091 — Seamless text-animation preview loops at configured speed

- **Status:** done on `feature/text-animation-preview-frames`.
- **Request:** some text animations had frame drops in the web preview; calculate
  the preview frames so the animation completes a full cycle while respecting
  the configured speed.
- **Design:**
  - Build animated text previews from exactly one animation cycle (`1 / speed`
    seconds) instead of a fixed clamped duration, sampling at up to
    `PREVIEW_MAX_FPS` within the `PREVIEW_MAX_INTERVALS` cap.
  - Start at phase 0 and sample each frame at the previous frame's display time
    without duplicating the endpoint, so GIF looping never jumps or pauses.
  - Distribute per-frame delays in GIF centisecond steps (minimum 20 ms) whose
    total matches the configured cycle duration, and encode each frame with its
    individual delay. Keep the preview image duration covering the full cycle
    so late frames are not clamped to the image's duration.
- **Tasks:**
  - [x] Cycle-aligned preview frame timing and per-frame GIF delays.
  - [x] Unit tests for timing and GIF delay round-trip.
  - [x] Update README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and HTML/JS checks; then merge to
    `main`.
- **Verification:** 169 unit tests (110 core + 30 render + 29 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax, balanced HTML markup validation
  and `git diff --check` pass.

### CR-092 — Stream large video downloads

- **Status:** done (`feature/stream-video-download`)
- **Request:** downloading a large rendered video failed; stream the download
  instead of loading the whole file.
- **Design:**
  - Add a dedicated `/api/sessions/{id}/video/download` route that streams the
    rendered video from disk as an attachment using `tokio::fs::File` and
    `ReaderStream` with 64 KiB chunks and byte-range support.
  - Keep `/api/sessions/{id}/video` streaming inline for playback with the same
    range support, and set `preload="metadata"` on the video element so page
    load does not fetch the entire video before playback.
  - Return `video_download_url` from session detail and render responses, and
    point the Download video button at it instead of the playback URL.
- **Tasks:**
  - [x] Streaming download route with attachment disposition and range support.
  - [x] Frontend download URL and `preload="metadata"` playback setting.
  - [x] Streaming and byte-range tests for large videos.
  - [x] Update README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and JavaScript syntax checks; then merge
    to `main`.
- **Verification:** 171 unit tests (110 core + 30 render + 31 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax and `git diff --check` pass.

### CR-093 — Stream render progress to the web UI

- **Status:** done (`feature/stream-render-progress`)
- **Request:** long video renders left the request waiting without feedback;
  stream progress instead of waiting for completion.
- **Design:**
  - Add `RenderProgress` and `render_with_progress` to the render crate plus
    `Engine::render_user_config_with_progress`, reporting initial `0%` progress
    and updates whenever the integer percentage changes or at least once per
    second, for both normal and grid-showcase timelines.
  - Change `POST /api/sessions/{id}/render` to return a streamed NDJSON
    response with `progress`, `complete` and `error` events instead of waiting
    for the finished JSON result. Validation errors still return normal API
    error responses before streaming starts.
  - Read the NDJSON stream in the browser and show live frame/percentage
    updates and errors while rendering, then apply the final video URLs and
    summary when the `complete` event arrives.
- **Tasks:**
  - [x] Render progress callback in normal and showcase render paths.
  - [x] NDJSON streaming render endpoint with completion and error events.
  - [x] Frontend stream reader with live status updates.
  - [x] Streaming render endpoint test.
  - [x] Update README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and JavaScript syntax checks; then merge
    to `main`.
- **Verification:** 172 unit tests (110 core + 30 render + 32 web), 3
  disable-crossfade tests, 1 node-graph parity test, 41 render-pipeline tests,
  4 schema tests and 1 doctest pass; workspace fmt, Clippy (`-D warnings`),
  rustdoc (`-D warnings`), JavaScript syntax and `git diff --check` pass.

### CR-094 — Show render progress in the header menubar

- **Status:** done (`feature/header-render-progress`)
- **Request:** while rendering a video, replace the top menubar with a render
  progress bar instead of displaying progress at the bottom status line.
- **Implementation:**
  - Add a hidden `#render-progress` bar to the header next to the action
    menubar, showing frame count, percentage and a native progress element.
  - Hide `#editor-actions` and show the progress bar while rendering, updating
    it from streamed `progress` events; restore the menubar and hide the bar
    when rendering completes or fails.
  - Clear the bottom status while rendering; completion summary and errors
    still appear there after rendering.
- **Tasks:**
  - [x] Header render progress bar markup and JS helper.
  - [x] Wire render start/events/finally to menubar and progress visibility.
  - [x] Header progress bar assertions in web UI test.
  - [x] Update README and PLAN.
  - [x] Run fmt, Clippy, tests, rustdoc and JavaScript syntax checks; then merge
    to `main`.
- **Verification:** workspace tests, fmt, Clippy (`-D warnings`), rustdoc
  (`-D warnings`), JavaScript syntax and `git diff --check` pass.

### CR-095 — Text animation gallery

- **Status:** done (`feature/text-animation-gallery`)
- **Request:** add a text animation gallery where users can create different
  text animations. The program stores only how the animation happens, not the
  text, and the animations can be used on any image-based video with custom
  texts.
- **Design:**
  - Add a reusable `TextAnimationPreset` in core containing only animation and
    styling fields (primary/secondary effects, speed, strength, size, letter
    spacing, colours, opacity, position, margin, X/Y); it has no `text` or
    `font` fields. `from_config` captures a session's style, `apply_to` updates
    a `TextAnimationConfig` while preserving its custom text and font, and
    `resolve` renders with the embedded font for gallery previews.
  - Store gallery entries by name in a `text_animations` SQLite table with
    `/api/text-animations` CRUD endpoints and a preview endpoint. Requests that
    include extra text/font fields are validated only for the stored style and
    never persist those fields.
  - Add a home-page gallery with live previews, create/edit/delete controls,
    and a non-saved preview-text input. Add a saved-animation picker in the
    session/template Text animation card that applies a preset while keeping
    custom text and font.
- **Tasks:**
  - [x] Core preset type, conversion helpers, resolution and unit tests.
  - [x] SQLite table, CRUD/preview API handlers and web API tests.
  - [x] Gallery and saved-animation picker UI with live preview.
  - [x] README and PLAN updates.
  - [x] Run workspace fmt, Clippy, tests, rustdoc, JS syntax and diff checks.
- **Verification:** 175 unit tests (111 core + 30 render + 34 web), 49
  integration tests (3 disable-crossfade + 1 node-graph + 41 render-pipeline +
  4 schema), 1 doctest; workspace fmt, Clippy (`-D warnings`), rustdoc
  (`-D warnings`), JavaScript syntax, `git diff --check`, and live server checks
  of gallery CRUD/preview endpoints pass.

### CR-096 — Tron light-cycle text animation

- **Status:** done (`feature/tron-light-cycle-text-animation`)
- **Request:** add a text animation where the text is drawn like a Tron light
  cycle.
- **Design:**
  - Add `TextAnimationKind::TronLightCycle` (`type = "tron-light-cycle"`).
  - Flatten each glyph's font outline curves into a cached ordered path and
    animate a glowing light-cycle head around the whole text outline. The trail
    fades behind the head, wraps seamlessly at the cycle boundary, and uses the
    configured colour with a white-hot head; `strength` scales the glow radius,
    stroke width and trail length while `speed` controls the cycle rate.
  - Expose the effect in the web primary-effect dropdown and gallery editor,
    include it in the generated usrcfg schema, and document it in README.
- **Tasks:**
  - [x] Config enum, docs and resolution coverage.
  - [x] Outline-path cache, neon trail renderer and renderer tests.
  - [x] Web UI option, schema, README and PLAN updates.
  - [x] Run workspace fmt, Clippy, tests, rustdoc, JS syntax and diff checks.
- **Verification:** 176 unit tests (112 core + 30 render + 34 web), 49
  integration tests (3 disable-crossfade + 1 node-graph + 41 render-pipeline +
  4 schema), 1 doctest; workspace fmt, Clippy (`-D warnings`), rustdoc
  (`-D warnings`), JavaScript syntax, `git diff --check`, schema sync test, and
  live gallery preview rendering of the glowing Tron outline pass.

### CR-097 — Timeline text animation clips

- **Status:** done (`feature/text-timeline-animations`)
- **Request:** allow multiple text animations to be placed and overlapped on
  the video timeline, and give each text clip the same entry/exit effects as
  image clips.
- **Design:** add a repeated `[[text_animations]]` config with clip timing,
  text style, and image-compatible entry/exit animation settings; keep the
  existing global `[text_animation]` behavior backward-compatible. Render each
  active text clip as an independently animated transparent layer so overlapping
  clips and all existing animation kinds compose over the image timeline.
- **Tasks:**
  - [x] Add clip config, validation/resolution, and core tests.
  - [x] Render overlapping timed text clips and cover entry/exit effects.
  - [x] Add editable text clips to the web timeline and inspector.
  - [x] Update user docs/schema and run relevant checks.
- **Verification:** workspace tests (231 tests and 1 doctest), workspace fmt,
  Clippy (`-D warnings`), JavaScript syntax, schema synchronization and
  `git diff --check` all pass.

### CR-098 — Preserve inspector tab when selecting animations

- **Status:** done (`feature/text-timeline-animations`; uncommitted, merge pending)
- **Request:** keep the selected inspector tab when selecting another timeline
  animation instead of resetting to the first property group.
- **Implementation:** preserve the selected property-group index across
  timeline selection changes, falling back to the first group only when the
  new inspector has fewer groups.
- **Tasks:**
  - [x] Add a web UI regression assertion for selection-independent tab state.
  - [x] Preserve the selected property group across timeline selections.
- **Verification:** all 36 web tests pass; embedded JavaScript syntax and
  `git diff --check` pass.

### CR-099 — Compact and movable property editor

- **Status:** done (`feature/compact-movable-property-editor`; uncommitted)
- **Request:** make the timeline property editor more compact and allow users
  to move it out of the way.
- **Implementation:** reduce the editor's width, height, padding and field
  spacing; show fields in a responsive multi-column layout; add drag and
  keyboard movement with viewport clamping.
- **Tasks:**
  - [x] Add a draggable title bar and keyboard-accessible move handle.
  - [x] Compact the panel dimensions and responsive property layout.
  - [x] Add UI regression assertions for movement and compact layout.
  - [x] Verify pointer and keyboard movement in the desktop browser.
  - [x] Run targeted tests, JavaScript syntax checks, formatting and diff checks.
- **Verification:** all 37 web tests pass; `cargo fmt --check`, inline
  JavaScript syntax and `git diff --check` pass. Desktop drag and keyboard
  movement work. The IDE phone preview retained a 1372px CSS layout viewport,
  so the mobile breakpoint was not visually verified.

### CR-100 — Dynamic property editor title

- **Status:** done (`feature/dynamic-property-editor-title`; uncommitted, not merged)
- **Request:** replace the property editor's static title with the selected
  timeline item's name.
- **Implementation:** reuse the selected inspector's existing heading in the
  movable panel title bar and clear it when the selection closes.
- **Tasks:**
  - [x] Reuse the selected inspector heading for the movable panel title.
  - [x] Add and run a web UI regression test for the dynamic title.
- **Verification:** all 38 web tests pass; `cargo fmt --check`, embedded
  JavaScript syntax parsing, `git diff --check`, and a live browser check pass.

### CR-101 — Remove duplicate property editor heading

- **Status:** done (`feature/remove-duplicate-inspector-heading`; uncommitted, not merged)
- **Request:** avoid repeating the selected item's heading inside the editor
  when it is already shown in the movable panel title bar.
- **Implementation:** keep the selected heading as inspector metadata for the
  panel title while retaining the editor subtitle and actions.
- **Tasks:**
  - [x] Remove the duplicate visible heading from inspector content.
  - [x] Add regression coverage for the panel title and absent inner heading.
  - [x] Run targeted tests, JavaScript syntax, formatting and diff checks.
- **Verification:** all 38 web tests pass; `cargo fmt --check`, embedded
  JavaScript syntax parsing and `git diff --check` pass.

### CR-102 — Typewriter text animation

- **Status:** done (`feature/typewriter-text-animation`; uncommitted, not merged)
- **Request:** add a typewriter text animation that reveals characters over
  time and can be used by global text overlays and timeline clips.
- **Implementation:** add `type = "typewriter"`; use `speed` as characters per
  second, defaulting to `5.0`, then hold the completed text. Keep existing
  periodic animation behavior and speed defaults unchanged.
- **Tasks:**
  - [x] Add core type, sequential reveal and config coverage.
  - [x] Expose the effect and character-rate setting in web editors.
  - [x] Add global render and preview-duration regression coverage.
  - [x] Update schema and documentation.
  - [x] Verify targeted and workspace tests, Clippy, formatting, JavaScript
    syntax and diff checks.
- **Verification:** `cargo test --workspace` passes (236 tests and one
  doctest); Clippy with `-D warnings`, formatting, JavaScript syntax, schema
  synchronization and `git diff --check` pass.

### CR-103 — Drawn-path text animation

- **Status:** done (`feature/text-path-animation`; not merged)
- **Request:** add a text animation where the user draws a path in the web UI;
  letters travel along that path and finally settle in their actual text
  positions.
- **Implementation:**
  - Add `type = "path"` (`TextAnimationKind::Path`) and optional normalized
    `path = [{ x, y }, ...]` points (`TextAnimationPathPoint`) to
    `[text_animation]`, `[[text_animations]]`, gallery presets and resolved
    configs. Coordinates use `0.0`–`1.0` across the canvas width and height;
    `path` requires at least two points, accepts up to 2048 and validates every
    point.
  - Stagger letters along the polyline by path length, then blend each glyph
    from the path end into its real layout centre so the completed animation
    exactly matches static text. `speed` controls traversals per second; the
    settled text holds afterwards. Global overlays use global time and timeline
    clips use clip-local time.
  - Treat `path` previews as one-shot animations (traversal plus a short hold)
    in the web preview endpoints.
  - Add path drawing overlays/editors to the Text animation preview, the
    gallery editor and timeline text clip inspector. Drag to draw, reset to a
    default curve, and store path points with gallery presets and applied
    animations.
  - Update README, generated schema and tests.
- **Tasks:**
  - [x] Add core config type, validation, resolution, preset capture/apply and
    rendering.
  - [x] Add web path drawing editors and path preview timing.
  - [x] Update generated `usrcfg.schema.json`, README and `init` hints.
  - [x] Add core, web and render pipeline regression tests.
  - [x] Run formatting, Clippy, full tests, rustdoc, JavaScript syntax check
    and diff checks.
- **Verification:** `cargo test --workspace` passes (242 tests and one
  doctest, including new core, web, schema and render pipeline coverage).
  Clippy with `-D warnings`, rustdoc with `-D warnings`, `cargo fmt --check`,
  embedded JavaScript syntax checking and `git diff --check` pass.

### CR-104 — Text shadow, outline, glow and gradient effects

- **Status:** done (`feature/text-styling-effects`; not merged)
- **Request:** add text shadow and more styling effects to make text look nicer
  everywhere it is rendered.
- **Implementation:**
  - Add a shared `TextStyleConfig` flattened into `[watermark]`,
    `[text_animation]`, `[[text_animations]]` and gallery presets with optional
    drop shadow (`shadow_color`, `shadow_offset_x`, `shadow_offset_y`,
    `shadow_blur`, `shadow_opacity`), outline (`outline_color`,
    `outline_width`), persistent glow (`glow_color`, `glow_radius`,
    `glow_opacity`) and two-colour gradient fill (`gradient_color`,
    `gradient_direction`: `horizontal`, `vertical`, `diagonal`). Setting any
    field in an effect group enables it; omitting every field preserves the
    legacy plain-text output and fast path.
  - Validate ranges and CSS colours in `resolve_text_style` for both watermarks
    and animated text, expose resolved layers through `ResolvedTextStyle`, and
    keep all style fields in preset capture/apply/roundtrip and web gallery
    preset fields.
  - Add a shared deterministic CPU compositor in `text_style.rs` that renders
    shadow, persistent/animated glow, dilation-based outline and antialiased
    gradient fill in a text-sized tile, with canvas clipping and opacity.
  - Add Text effects controls to the Watermark, Text animation, gallery editor
    and timeline text clip inspector, exposing all style fields.
  - Update README, generated `usrcfg.schema.json`, public re-exports and
    regression tests.
- **Tasks:**
  - [x] Add shared config/resolved style types, validation, flattening and
    preset support.
  - [x] Implement shared styled glyph renderer and integrate watermarks and
    animated text while preserving the unstyled path.
  - [x] Wire all style fields into web editors and gallery presets.
  - [x] Update schema, README and public exports.
  - [x] Add core, web, schema and render pipeline coverage.
  - [x] Run formatting, Clippy, full workspace tests, rustdoc, JavaScript
    syntax and diff checks.
- **Verification:** `cargo test --workspace` passes (247 tests and one doctest);
  Clippy with `-D warnings`, rustdoc with `-D warnings`, `cargo fmt --check`,
  embedded JavaScript syntax checking, schema synchronization and
  `git diff --check` pass.

### CR-105 — Confetti motion effect

- **Status:** done (`feature/confetti-motion-effect`)
- **Request:** add a colourful falling-confetti effect to continuous image
  motion, with configurable count, size and palette.
- **Implementation:** add deterministic seeded pieces that fall, sway and
  tumble over images; expose `confetti_count`, `confetti_size` and
  `confetti_colors` through configuration and the web motion editor.
- **Tasks:**
  - [x] Add motion rendering, defaults, validation and config coverage.
  - [x] Add web controls and render-pipeline regression coverage.
  - [x] Document the effect, regenerate the user schema and add schema/UI checks.
  - [x] Run formatting, Clippy, workspace tests, rustdoc, JavaScript syntax and
    diff checks.
- **Verification:** `cargo test --workspace` passes (251 tests and one
  doctest); Clippy with `-D warnings`, rustdoc with `-D warnings`, formatting,
  schema synchronization, embedded JavaScript syntax and `git diff --check`
  pass.

## Known follow-ups / ideas

- Optional audio track.
