# animation_builder

`animation_builder` turns a set of images described by a TOML file into an
animated video. You describe the order, how long each image is visible, its
entry/exit animation and optional effects; the program renders the frames and
streams them to `ffmpeg`.

The project is API-first: the CLI is a thin wrapper around a library API, so a
GUI or another program can drive the same engine later.

## Requirements

- Rust 1.89 or newer
- `ffmpeg` available in `PATH` (or configured explicitly)

## Build

```bash
cargo build --release
./target/release/animation_builder --help
```

## Quick start

Create a `usrcfg` from a directory of images:

```bash
animation_builder init ./photos
```

This writes `./photos/usrcfg.toml`, sorted naturally by file name
(`2.jpg`, `10.jpg`, ...), and uses the application defaults for animations.
Then render it:

```bash
animation_builder render ./photos/usrcfg.toml
```

The output file is written next to the usrcfg (by default
`./photos/animation.mp4`). A log file is written to `./logs/`.

To put the generated config or the video somewhere else:

```bash
animation_builder init ./photos -o ./project/usrcfg.toml --duration 2.5
animation_builder render ./project/usrcfg.toml
```

## CLI

```
animation_builder [--config FILE] render <USRCFG>
animation_builder [--config FILE] init <IMAGE_DIR> [-o FILE] [--duration SECONDS]
animation_builder [--config FILE] serve [--bind ADDRESS] [--port PORT] [--data-dir DIR]
```

There are deliberately very few options. Everything else lives in the two
configuration files.

- `--config FILE` selects the application config. When omitted,
  `./animation_builder.toml` is used if it exists; otherwise built-in defaults
  are used.
- `init` reads a directory (non-recursive), and writes a usrcfg. Supported
  image extensions: `png`, `jpg`, `jpeg`, `webp`, `bmp`, `tif`, `tiff`, `gif`.
  The output width and height are taken from the first image in natural sort
  order, so the video matches the source images by default.
- `render` validates the usrcfg, renders frames and encodes the video.
- `serve` starts the built-in web interface. See [Web interface](#web-interface).

## Web interface

The app can serve a small mobile-friendly web UI for creating sessions, adding
images, editing the usrcfg fields and rendering the video:

```bash
animation_builder serve
# open http://127.0.0.1:8080
```

To use it from a phone on the same network:

```bash
animation_builder serve --bind 0.0.0.0 --port 8080
```

Sessions are stored under `web_sessions/` by default (`--data-dir` changes it).
The SQLite database keeps the session list, names and usrcfg configurations, and
each session gets its own directory for uploaded images, `usrcfg.toml` and the
rendered video. The UI lets you:

- create, reopen and delete sessions;
- upload images and reorder or remove them; the first uploaded image sets the
  video size (later images keep it, and you can still edit it);
- edit output size, FPS, background and container, crossfade and global effects;
- add an optional text watermark with position, size, letter spacing, colour,
  opacity, margin, and an embedded or uploaded font;
- edit per-image duration, fit, entry/exit animations, effects and
  sub-animations, including the circular-sweep options (random start/radius,
  sideways growth, vary pace, wedges and seed) and the break-away options
  (columns, rows, distance, rotation and seed);
- render the video, preview it in the browser and download it, or download the
  generated `usrcfg.toml`.

The browser talks to a JSON API under `/api/`. The server has no
authentication, so keep the default localhost binding unless you trust every
device on the network.

## usrcfg

A usrcfg is a TOML file. Relative paths are resolved against the directory that
contains the usrcfg.

`usrcfg.schema.json` is a JSON Schema (draft 2020-12) for editor support and
structural validation of TOML user configs. Associate it with your usrcfg using
your editor's TOML schema settings. Runtime validation also checks constraints
that the schema cannot express, including paths and application defaults.
The schema includes the Serde aliases `global_effects` and `animations`; use
either an alias or its canonical name, not both.

After changing usrcfg types, regenerate the schema and run the test suite:

```sh
cargo run --quiet --example generate_usrcfg_schema > usrcfg.schema.json
cargo test --test usrcfg_schema
```

The schema synchronization test fails if the checked-in file is out of date.
When adding or changing a Serde alias, update the schema transforms in
`src/config.rs` and their coverage in `tests/usrcfg_schema.rs` as well.

```toml
[output]
path = "out.mp4"            # optional; defaults to the app config
width = 1920                # optional; defaults to the app config
height = 1080               # optional; defaults to the app config
fps = 30                    # optional; defaults to the app config
background = "#101010"      # optional; any CSS colour

# Optional effects applied to every image, after its own [images.effects].
[effects]
saturation = 1.1
vignette = 0.1

# Optional overlap between image slots. `true` uses the app default duration.
[transition]
crossfade = true

# Optional text watermark drawn over every frame.
[watermark]
text = "© 2026 Your Name"
size = 32                  # pixels
letter_spacing = 1.5       # extra pixels between letters
position = "bottom-right"  # one of the nine anchors
color = "#ffffff"
opacity = 0.8
margin = 24
# font = "fonts/MyFont.ttf" # optional; embedded DejaVu Sans by default

[[images]]
path = "photos/01.jpg"
duration = 3.0              # seconds
fit = "contain"             # contain | cover | stretch

[images.entry]
type = "slide"              # none | fade | slide | zoom-in | zoom-out | rotate | circular-sweep | break-away
direction = "left"          # left | right | up | down (slide only)
duration = 0.8
easing = "ease-out-cubic"

[images.exit]
type = "fade"
duration = 0.8
easing = "ease-in-out-cubic"

# Extra animation 1.5s after this image appears.
[[images.sub_animations]]
type = "zoom-in"
start = 1.5
duration = 0.4
mode = "pulse"

[images.effects]
brightness = 0.05           # -1.0 .. 1.0
vignette = 0.2              # 0.0 .. 1.0

[[images]]
path = "photos/02.jpg"
# duration, fit and animations omitted -> application defaults
```

### `[output]`

| Key | Meaning | Default |
| --- | --- | --- |
| `path` | Output file (`mp4`, `mov`, `mkv`, `webm` or `gif`) | app config |
| `width`, `height` | Canvas size in pixels | app config |
| `fps` | Frames per second | app config |
| `background` | Canvas colour behind the images | app config |

### `[[images]]`

| Key | Meaning | Default |
| --- | --- | --- |
| `path` | Image path | required |
| `duration` | Visible time in seconds | app config |
| `fit` | `contain`, `cover` or `stretch` | app config |
| `entry`, `exit`, `effects`, `sub_animations` | Optional tables described below | app defaults |

### Animation sections

`[images.entry]` and `[images.exit]` share the same keys.

| Key | Meaning | Default |
| --- | --- | --- |
| `type` | `none`, `fade`, `slide`, `zoom-in`, `zoom-out`, `rotate`, `circular-sweep`, `break-away` | app config |
| `duration` | Animation length in seconds | app config |
| `easing` | Easing name (see below) | app config |
| `direction` | `left`, `right`, `up`, `down` for `slide` | `left` |
| `scale` | Alternate scale for `zoom-in`/`zoom-out` | `0.75` / `1.35` |
| `degrees` | Rotation amount for `rotate` | `12` |
| `distance` | Slide distance as a fraction of fully off-screen | `1.0` |
| `sweep_random_start` | Random starting angle for `circular-sweep` | `true` |
| `sweep_random_radius` | Jagged growing radial edge for `circular-sweep` | `true` |
| `sweep_sideways` | Grow a seeded jagged leading edge sideways from one line | `false` |
| `sweep_vary_pace` | Grow angular wedges outward at different seeded rates | `true` |
| `sweep_wedges` | Number of sweep segments or sideways radial bands (positive integer) | `8` |
| `sweep_seed` | Seed for reproducible sweep variations | derived from image and animation position |
| `break_columns` | Columns the image splits into for `break-away` (1–16) | `4` |
| `break_rows` | Rows the image splits into for `break-away` (1–16) | `4` |
| `break_distance` | Piece travel distance as a fraction of fully off-screen | `0.6` |
| `break_rotation` | Maximum piece rotation in degrees | `20` |
| `break_seed` | Seed for reproducible break-away scatter | derived from image and animation position |

Animation behaviour:

- `fade` — opacity from 0 to 1 (entry) or 1 to 0 (exit).
- `slide` — enters from the given side, or leaves towards it. `direction` for
  an entry is the side the image comes **from**; for an exit it is the side it
  leaves **towards**.
- `zoom-in` — enters at `scale` and grows to 1.0 while fading in; exits by
  shrinking from 1.0 to `scale` while fading out.
- `zoom-out` — enters at `scale` (default larger than 1.0) and shrinks to 1.0
  while fading in; exits by growing to `scale` while fading out.
- `rotate` — enters from `-degrees` and rotates to 0 while fading in; exits by
  rotating to `+degrees` while fading out.
- `circular-sweep` — reveals the image clockwise from a seeded random radius on
  entry; reverses the reveal on exit. The sweep reaches the corners, so the
  entire rectangular image is visible when complete.
- `break-away` — shatters the image into a grid of pieces. On entry the pieces
  fly in from outside and assemble; on exit they break apart, spin and fade
  out. Pieces travel away from the image centre with a seeded scatter.
- `none` — no animation. Its duration is forced to zero.

For a sweep with a reproducible random pattern:

```toml
[images.entry]
type = "circular-sweep"
duration = 1.0
sweep_seed = 42 # optional; change for another pattern
```

Circular sweeps use random starting angles, radial lengths, and varying wedge
pace by default. Set the corresponding options to `false` to disable them;
`sweep_random_start = false` uses the fixed 12 o'clock angle. The pattern stays fixed
across frames and preview renders. Without an explicit
seed, the image and animation position determine it. These options also work
for exits and sub-animations. If sweeps overlap, the least visible sweep's
settings determine the mask.

Jagged sweeps use `sweep_wedges` radial segments. During a circular-sweep exit (including
an `out` sub-animation), gaps grow between those angular wedges; the image is
fully visible at the start and completely hidden at the end.

Set `sweep_sideways = true` on an entry, exit, or sub-animation for a single
starting line with a jagged leading edge: radial bands grow sideways at
different seeded rates. `sweep_random_radius` controls random outward
lengths; the two options can be used independently or together. `sweep_wedges`
controls the number of radial bands for sideways growth and the number of
angular segments for radial variation and exit gaps.
`sweep_vary_pace` gives angular wedges different outward growth
rates while retaining the single starting line. This also applies to exits and
sub-animations. `sweep_random_radius` takes precedence when both are enabled,
so set it to `false` to use the separate pacing variation;
combining it or `sweep_vary_pace` with `sweep_sideways` limits the radial extent.

A break-away shatter can be tuned per animation:

```toml
[images.exit]
type = "break-away"
duration = 1.0
break_columns = 5   # grid of pieces
break_rows = 4
break_distance = 0.8
break_rotation = 35
break_seed = 7      # optional; change for another scatter pattern
```

`break_columns` and `break_rows` split the image into at most 16 pieces each.
Larger `break_distance` and `break_rotation` values make the pieces travel
further and spin more. Like sweeps, the scatter is stable across frames and
preview renders, and the seed defaults to a value derived from the image and
animation position.

Entry and exit animations are combined if they overlap. A warning is logged
when the sum of their durations exceeds the image duration; each animation is
clamped to the image duration separately.

### Sub-animations

An image can contain any number of extra animations, each timed relative to the
start of that image:

```toml
[[images.sub_animations]]
type = "zoom-in"
start = 1.5        # seconds after this image appears
duration = 0.4
mode = "pulse"     # pulse | in | out
easing = "ease-in-out-cubic"
```

Sub-animations accept the same keys as entry/exit (`type` is required) plus:

| Key | Meaning | Default |
| --- | --- | --- |
| `start` | Seconds after the image's start | required |
| `mode` | `pulse`, `in` or `out` (see below) | `pulse` |

Modes:

- `pulse` — identity → effect → identity inside the window. Good for emphasis,
  a quick zoom, or a shake-like slide.
- `in` — starts at the effect's start state and settles into the normal state
  during the window, like an entry animation.
- `out` — animates from the normal state to the effect's end state, then holds
  that state for the rest of the image.

`start + duration` is clamped to the remaining image time. Sub-animations that
start at or after the end of the image are skipped with a warning. Several
sub-animations can be active at once; they combine with entry/exit using the
same state composition.

### `[transition]` — crossfade between slots

A crossfade overlaps the end of one image slot with the start of the next, so
the two images are blended for a short time:

```toml
[transition]
crossfade = true          # true | false | seconds; false/0 = off
easing = "ease-in-out-cubic"
```

| Key | Meaning | Default |
| --- | --- | --- |
| `crossfade` | `true` enables it, `false` disables it, a number sets the duration in seconds | app config |
| `easing` | Easing applied to the blend curve | app config |

- `crossfade = true` uses the `defaults.crossfade_duration` from the
  application config (0.5s by default).
- Omitted `crossfade` inherits `defaults.crossfade` (off by default).
- `crossfade = 0.6` sets an explicit duration.
- The crossfade is a true overlap: total video length is the sum of the image
  durations minus each crossfade. Two 3s images with a 0.5s crossfade produce
  5.5s of video.
- A crossfade is clamped to half of the shorter adjacent slot. This keeps
  transitions from overlapping each other, so at most two images are blended in
  any frame.
- Image entry/exit animations still run during their own slot, so their opacity
  combines with the crossfade. Set `entry`/`exit` to `none` if you want the
  crossfade to be the only transition.
- The blend is applied to fully composited canvases, so `contain` letterboxing
  fades correctly.
- While an image plays its exit animation, the next image is used as a sharp,
  cover-fit backdrop behind it instead of the configured background colour.
  Entry animations and the hold between entry and exit keep the configured
  background, and the last image has no next image.
- A crossfade needs at least two images; it is ignored (with a warning) for a
  single-image usrcfg.

Easing names are kebab-case versions of the
[`simple-easing`](https://crates.io/crates/simple-easing) functions:

`linear`, `ease-in-sine`, `ease-out-sine`, `ease-in-out-sine`,
`ease-in-quad`, `ease-out-quad`, `ease-in-out-quad`,
`ease-in-cubic`, `ease-out-cubic`, `ease-in-out-cubic`,
`ease-in-quart`, `ease-out-quart`, `ease-in-out-quart`,
`ease-in-quint`, `ease-out-quint`, `ease-in-out-quint`,
`ease-in-expo`, `ease-out-expo`, `ease-in-out-expo`,
`ease-in-circ`, `ease-out-circ`, `ease-in-out-circ`,
`ease-in-back`, `ease-out-back`, `ease-in-out-back`,
`ease-in-elastic`, `ease-out-elastic`, `ease-in-out-elastic`,
`ease-in-bounce`, `ease-out-bounce`, `ease-in-out-bounce`.

### `[watermark]` — text over every frame

An optional watermark is drawn on top of every rendered frame, including
crossfades. Only the presence of `text` is needed:

```toml
[watermark]
text = "© 2026 Your Name"
font = "fonts/MyFont.ttf"  # optional; .ttf or .otf
size = 32
letter_spacing = 1.5
color = "#ffffff"
opacity = 0.8
position = "bottom-right"
margin = 24
```

| Key | Meaning | Default |
| --- | --- | --- |
| `text` | Text to draw; an empty value disables the watermark | required |
| `font` | `.ttf` or `.otf` file, resolved like image paths | embedded DejaVu Sans |
| `size` | Font size in pixels (1–1000) | `32` |
| `letter_spacing` | Extra space between letters in pixels; negative values tighten the text | `0` |
| `color` | Any CSS colour | `#ffffff` |
| `opacity` | `0.0`–`1.0` | `1.0` |
| `position` | `top-left`, `top-center`, `top-right`, `center-left`, `center`, `center-right`, `bottom-left`, `bottom-center`, `bottom-right` | `bottom-right` |
| `margin` | Distance from the canvas edges in pixels | `24` |

The embedded font is DejaVu Sans (see `assets/fonts/LICENSE-DejaVu.txt`). The
watermark is drawn after all image compositing, so it stays sharp and identical
for the whole video. It is also included in preview frames.

### `[effects]` (global)

The top-level `[effects]` section is applied to every image. It is applied
after the image's own `[images.effects]` and before any animation transform:

1. image is fitted to the canvas
2. `[images.effects]` for that image
3. global `[effects]`
4. entry/exit animation

The keys are exactly the same as `[images.effects]` below. Within each effects
section the order is: blur → colour adjustments → vignette → edge bevel. The
global section is useful for a consistent look (for example a shared vignette
or colour tint) on top of per-image corrections.

```toml
[effects]
contrast = 1.05
vignette = 0.15
bevel_width = 4
bevel_strength = 1.0
```

### `[images.effects]`

Static effects applied only to that image, before the global effects and before
animation. Within this section the order is: blur → colour adjustments →
vignette.

| Key | Meaning | Range |
| --- | --- | --- |
| `blur` | Gaussian blur sigma in pixels | `>= 0` |
| `grayscale` | Convert to grayscale | `bool` |
| `sepia` | Sepia tone | `bool` |
| `brightness` | Additive brightness | `-1.0 ..= 1.0` |
| `contrast` | Contrast multiplier | `0.0 ..= 3.0` |
| `saturation` | Saturation multiplier | `0.0 ..= 3.0` |
| `vignette` | Darken the corners | `0.0 ..= 1.0` |
| `bevel_width` | Edge bevel width in pixels (0 disables) | `0` |
| `bevel_strength` | Edge bevel strength (0 is flat) | `1.0` |

The bevel uses fixed upper-left lighting and follows the image's alpha silhouette.
Width and strength are clamped to `0..=1000`; inset lighting is not supported.

Unknown keys are ignored but produce a warning in the log, which catches typos.

## Application config

The application config holds defaults and machine-specific settings. It is
optional. Copy `animation_builder.example.toml` to `animation_builder.toml` in
the working directory, or pass `--config`.

```toml
[video]
width = 1920
height = 1080
fps = 30
background = "#000000"
default_output = "animation.mp4"

[defaults]
duration = 3.0
animation_duration = 0.8
entry = "fade"
exit = "fade"
easing = "ease-in-out-cubic"
crossfade = false               # enabled by default for every usrcfg?
crossfade_duration = 0.5        # used by `crossfade = true`
crossfade_easing = "linear"
fit = "contain"

[ffmpeg]
binary = "ffmpeg"
preset = "medium"           # libx264 preset
crf = 18                    # libx264 quality
webm_crf = 32               # libvpx-vp9 quality
# threads = 8
extra_args = []

[logging]
directory = "logs"
level = "info"
```

Defaults are used when the corresponding usrcfg value is omitted. The
`default_output` path is resolved against the usrcfg directory, like any other
relative output path.

## Logging

Every run writes to a daily rolling file in the configured directory:

```
logs/animation_builder.log.2026-12-12
```

The log contains the resolved plan, every image's animation settings, the exact
ffmpeg command, render progress, warnings and errors. Set `[logging].level` to
`debug` for more detail, or use any `tracing` filter such as
`animation_builder=debug`.

## Library API

```rust
use animation_builder::{AppConfig, Engine, InitOptions};

let engine = Engine::new(AppConfig::default());

// Generate a config from a directory.
let init_report = engine.init_from_directory(
    "./photos",
    &InitOptions { output: None, duration: Some(2.0) },
)?;

// Validate without rendering (useful for a future GUI timeline).
let usrcfg = animation_builder::UserConfig::load(&init_report.config_path)?;
let plan = engine.resolve(&usrcfg, &init_report.config_path)?;
println!("total duration: {}s", plan.total_duration_seconds());

// Render.
let report = engine.render_file(&init_report.config_path)?;
println!("wrote {} ({} frames)", report.output_path.display(), report.frames);

// Render one preview frame to memory.
let frame = engine.preview_frame(&usrcfg, &init_report.config_path, 0, 0.5)?;
frame.save("preview.png")?;
```

The main public pieces:

- `Engine` — owns the app config and drives init/resolve/render.
- `UserConfig` — raw usrcfg; `resolve` fills defaults and validates.
- `AppConfig` — defaults and ffmpeg/logging settings.
- `ResolvedConfig` — validated render plan.
- `render::prepare_image`, `render::render_frame` — lower-level helpers for a
  custom renderer or preview UI.

## Output formats

The container is chosen from the output extension:

- `mp4`, `mov`, `mkv` — H.264 (`libx264`) with `yuv420p`.
- `webm` — VP9 (`libvpx-vp9`).
- `gif` — animated GIF with a generated palette.

Odd canvas dimensions are rounded down to even dimensions for codecs that
require it, with a warning. Frames are streamed to ffmpeg as raw RGBA over stdin;
no temporary frame files are created.

## How it works

1. Parse and validate the usrcfg, filling omitted values from the app config.
2. Load each image, fit it to the canvas, apply its own effects, then the global
   `[effects]`.
3. For every output frame, evaluate the entry/exit and sub-animations with a
   [`simple-easing`](https://crates.io/crates/simple-easing) function. During a
   crossfade, both adjacent slots are rendered and their canvases are blended.
4. Apply scale/rotation/translation/opacity and alpha-composite the image over
   the next image (fitted with `cover`) while its exit animation runs, or over
   the configured background during entry and hold (and for the last image),
   then write the raw RGBA frame to ffmpeg.
5. ffmpeg encodes the stream to the chosen container.

Rendering is deterministic: the frame count per image is
`round(duration * fps)` (at least one), so rounding does not drift across
images. When crossfade is enabled, adjacent slots overlap by the crossfade
frames, so the total is `sum(frames) - sum(crossfade_frames)`. The last frame of
an image is at `(frames - 1) / fps`, as usual for video.

## Tests

```bash
cargo test
```

The integration test renders a small MP4 when `ffmpeg` is available and skips
cleanly otherwise.

## Limits and future work

- No audio track.
- One entry animation and one exit animation per image.
- Static effects only (they do not animate over time).
- The web UI edits the common usrcfg fields. It exposes entry, exit and
  sub-animation types including the circular-sweep and break-away options, but
  not raw TOML editing or the `zoom-in`/`zoom-out` scale, `rotate` degrees and
  `slide` distance options; download the generated `usrcfg.toml` for those.
