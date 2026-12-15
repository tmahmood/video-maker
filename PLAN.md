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

## Known follow-ups / ideas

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

- Optional audio track.
- Animated effects (effects that change over time).
