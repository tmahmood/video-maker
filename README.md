# animation_builder

`animation_builder` turns a set of images described by a TOML file into an
animated video. You describe the order, how long each image is visible, its
entry/exit animation, continuous motion and optional effects; the program
renders the frames and streams them to `ffmpeg`.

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

The repository is a Cargo workspace split into packages:

- `crates/core` (`animation_builder_core`) — configuration loading and
  resolution, animation and motion evaluation, effects, node graphs,
  watermarks and logging.
- `crates/render` (`animation_builder_render`) — frame composition, preview
  rendering, ffmpeg encoding and the `Engine` facade.
- `crates/web` (`animation_builder_web`) — the embedded web interface and
  SQLite-backed session server.
- the root `animation_builder` package — the CLI binary and the public library
  facade that re-exports the workspace crates.

Use `cargo test --workspace` to run all tests and `cargo build -p <package>` to
build one package.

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
images, editing the usrcfg fields and rendering the video. The interface is
built with a locally bundled TailwindCSS and daisyUI stylesheet served from
`/assets/tailwind-daisyui.css`, plus minimal layout CSS at `/assets/app.css`;
no CDN or external assets are loaded:

```bash
animation_builder serve
# open http://127.0.0.1:8080
```

To use it from a phone on the same network:

```bash
animation_builder serve --bind 0.0.0.0 --port 8080
```

Sessions are stored under `web_sessions/` by default (`--data-dir` changes it).
The SQLite database keeps the session list, names, usrcfg configurations,
session templates and the text animation gallery, and each session gets its own
directory for uploaded images, `usrcfg.toml` and the rendered video. The UI lets
you:

- create, reopen and delete sessions;
- create reusable session templates with multiple transitions, configure each
  transition's animations, motion, effects and sub-animations, and attach one
  template image that is used on every transition;
- build a reusable text animation gallery: create, edit, preview and delete
  named animation styles. A gallery entry stores only the animation and styling
  fields — never the text or a font — and its preview uses non-saved sample
  text. Apply any saved animation to the Text animation card of any session or
  template; this copies its settings while keeping that project's custom text
  and font;
- start a new session from a template; the session copies its transitions and
  template image, and the first image you add to that session replaces the
  template image on all transitions at once;
- upload images and reorder or remove them; the first uploaded image sets the
  video size (later images keep it, and you can still edit it), and the width
  and height sliders adapt their range and reset value to the actual pixel
  dimensions of the source image;
- edit output size, FPS, background and container, crossfade, carousel
  transition, grid showcase, global motion and global effects;
- adjust numeric settings with sliders that show a live value readout; optional
  fields follow their config default when untouched and have a reset button;
- add an optional text watermark with position, size, letter spacing, colour,
  opacity, margin, text effects (drop shadow, outline, glow and gradient fill),
  and an embedded or uploaded font; its Watermark card shows a live
  static-image preview, and clicking the preview repositions the watermark at
  the clicked canvas point; the X/Y position sliders are shown as percentages
  of the canvas width and height;
- add an animated text overlay that stays visible above every image while a
  selected primary effect (pulse, wave, bounce, shake, glow, rainbow, Tron
  light cycle, a typewriter reveal or a drawn path) runs on its own timeline,
  independently of the image animations, optionally combined with a secondary
  colour transition effect;
  its Text animation card shows a
  live animated preview and exposes a saved-animation picker, text, primary and
  secondary effects, speed, strength, size, spacing, colours, opacity, position,
  margin, coordinates, font and text-effect controls, with X/Y position sliders
  shown as percentages of the canvas;
- arrange each image sequence on a timeline: drag or click an effect in the
  palette and drop it onto the Entry/Exit, Sub-effects or Motion lane; drag
  sub-animation and motion blocks to move their windows and drag block edges to
  change durations; click any image clip or effect block to open its
  properties in a bottom popup panel that appears only while a node is
  selected, with a Close button (also closable by clicking empty timeline space
  or pressing Escape); when a node has more than one property group (for
  example an image's settings and effects, an effect's timing and type-specific
  options, node-graph animations, or per-image motion settings), the groups are
  shown as keyboard-navigable tabs in the panel, while a single group renders
  directly without tabs;
- use the full-width editor with top-level Timeline and Global tabs; switch
  tabs by clicking or with the arrow keys; the Timeline tab holds the full
  timeline, which spans the page width and scales its timeframe to fit the
  available width (reflowing when the window resizes or the tab is opened)
  rather than scrolling horizontally; the Global tab groups session, transition,
  grid showcase, watermark, text animation, global motion, global effects and
  template image settings behind left-aligned vertical child tabs (also keyboard navigable
  with the arrow keys); each panel sizes naturally to its content and splits its long field
  lists into two columns, while the watermark preview and its fields sit side
  by side; the compact interface uses reduced panel padding and smaller controls,
  keeps the Back button beside the heading, places Add images inside the
  Timeline panel, puts Save, Render video, Download usrcfg and Delete in a
  responsive, keyboard-navigable menubar in the top header (wrapping to a full
  row on narrow screens), and leaves the status and rendered video below the
  tabs with no fixed Timeline panel/timeline row heights; animation
  inspectors show the preview in the first column and its configuration beside
  it, with sub-animation configuration fields laid out in two columns and its
  preview opened automatically;
- edit per-image duration, fit, entry/exit animations, continuous motion,
  effects and sub-animations, including the circular-sweep options (random
  start/radius, sideways growth, vary pace, wedges and seed), the break-away
  options (columns, rows, distance, rotation and seed), the liquid-streaks,
  liquid-drops and liquid-swirl options (stream/droplet/arm counts, flow
  angle, drop size, swirl twist and seeds), the pixel options (block width and
  height), the curtain options (blur and edge softness), the card-wipe options
  (columns, rows, depth, scatter, 3D tilt and seed), the burn options
  (raggedness, char band, ember width, glow, fire colour and seed), the
  corner-converge options (copy scale, center image, travel, rotation, stagger,
  border width/colour and seed), the shimmer options (band width, blur sigma
  and angle), and confetti count, size and colour palette;
- add multiple independent text clips to the timeline, move and resize them,
  overlap them, and configure each clip's text style and text effects plus
  image-compatible entry and exit effects;
- build and edit `node-graph` animations for entries, exits and sub-animations:
  add, remove and rename scalar, state, effect and merge nodes; connect ports
  and state sources; choose the output node; load presets for every built-in
  effect; drag node cards on a connection canvas; and preview the result with
  inline validation errors;
- toggle an inline looping GIF preview for any entry, exit, sub-animation or
  motion block using the current settings, including unsaved edits; visible
  previews refresh automatically when settings change; node-graph animations
  open their preview automatically;
- render the video, preview it in the browser and download it, or download the
  generated `usrcfg.toml`. Render progress is streamed back to the page and
  shown as a progress bar in the header in place of the action menubar, so long
  renders do not leave the request idle. Videos are streamed from disk with byte-range support, and the download
  link streams the rendered file as an attachment so large renders do not need
  to be buffered in memory.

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

# Optional overlap/transition between image slots. `true` uses the app default
# duration. Use `carousel` instead of `crossfade` for the zoom-out carousel.
[transition]
crossfade = true
# carousel = true
# direction = "left"

# Optional global grid showcase effect. Replaces the normal image timeline:
# all images are shown in an automatic grid on black, then each image slowly
# zooms to fullscreen, stays, and slides away as the grid returns for the next.
# [showcase]
# grid_duration = 1.5      # seconds the initial grid is shown
# zoom_duration = 3.0      # seconds each image zooms to fullscreen
# stay_duration = 2.0      # seconds each fullscreen image stays
# slide_duration = 0.8     # seconds the slide to the next image takes
# direction = "left"       # left | right | up | down
# easing = "ease-in-out-cubic"
# grid_gap = 0.02          # gap fraction of the shorter canvas side

# Optional continuous motion applied while every image is displayed. It is
# not an entry/exit animation. A per-image [images.motion] overrides it.
[motion]
type = "ken-burns"
speed = 0.25
strength = 1.0

# Optional text watermark drawn over every frame.
[watermark]
text = "© 2026 Your Name"
size = 32                  # pixels
letter_spacing = 1.5       # extra pixels between letters
position = "bottom-right"  # one of the nine anchors
x = 100                    # optional; absolute X coordinate overrides anchor/margin
y = 40                     # optional; absolute Y coordinate overrides anchor/margin
color = "#ffffff"
opacity = 0.8
margin = 24
# font = "fonts/MyFont.ttf" # optional; embedded DejaVu Sans by default
shadow_color = "#000000"   # optional drop shadow; any shadow key enables it
shadow_offset_x = 2
shadow_offset_y = 2
shadow_blur = 4
shadow_opacity = 0.7
# outline_color = "#000000" # optional outline; outline_width = 0 disables it
# outline_width = 2
# glow_color = "#00ffff"    # optional glow; omit colour to follow the fill
# glow_radius = 12
# glow_opacity = 0.6
# gradient_color = "#8ab4ff" # optional two-colour fill; direction is
# gradient_direction = "vertical" # horizontal | vertical | diagonal

# Optional animated text drawn above every frame, independent of the image
# animations and timeline.
[text_animation]
text = "Animated title"
type = "wave"              # primary: none | pulse | wave | bounce | shake | glow | rainbow | tron-light-cycle | typewriter | path
secondary_effect = "color-transition"  # optional secondary: none | color-transition
speed = 0.5                # cycles per second; characters per second for typewriter (default 5)
strength = 1.0             # effect strength multiplier
size = 48                  # pixels
letter_spacing = 0
color = "#ffffff"
color_to = "#ff0000"       # second colour for color-transition
opacity = 1.0
position = "center"        # one of the nine anchors
margin = 24
# x = 100                  # optional absolute coordinates
# y = 40
# font = "fonts/MyFont.ttf" # optional; embedded DejaVu Sans by default
# Text effects work here too: shadow_color, shadow_offset_x, shadow_offset_y,
# shadow_blur, shadow_opacity, outline_color, outline_width, glow_color,
# glow_radius, glow_opacity, gradient_color, gradient_direction

# Independent text clips can overlap and have their own image-style transitions.
[[text_animations]]
text = "Opening title"
start = 0.5                 # seconds from the start of the video
duration = 3.0
type = "wave"
position = "center"
size = 48

[text_animations.entry]
type = "fade"
duration = 0.5

[text_animations.exit]
type = "slide"
direction = "left"
duration = 0.6

[[images]]
path = "photos/01.jpg"
duration = 3.0              # seconds
fit = "contain"             # contain | cover | stretch
# disable_crossfade = true  # hard cut from this image to the next

[images.entry]
type = "slide"              # none | fade | slide | zoom-in | zoom-out | rotate | circular-sweep | break-away | liquid-streaks | liquid-drops | liquid-swirl | pixel | curtain | card-wipe | burn | corner-converge
direction = "left"          # left | right | up | down (slide, curtain, card-wipe and burn)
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

# Override the global motion for this image only.
[images.motion]
type = "wave"
amplitude = 0.02
wavelength = 0.25
radius = 0.3               # leave the clear circle untouched
position = "center"        # where the clear circle sits (nine anchors)
# x = 240                  # optional; clear-area center X in pixels
# y = 135                  # optional; clear-area center Y in pixels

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
| `disable_crossfade` | Cut to the next image instead of crossfading; ignored on the last image and for carousel transitions | `false` |
| `entry`, `exit`, `motion`, `effects`, `sub_animations` | Optional tables described below | app defaults (motion inherits `[motion]`) |

### Animation sections

`[images.entry]` and `[images.exit]` share the same keys.

| Key | Meaning | Default |
| --- | --- | --- |
| `type` | `none`, `fade`, `slide`, `zoom-in`, `zoom-out`, `rotate`, `circular-sweep`, `break-away`, `liquid-streaks`, `liquid-drops`, `liquid-swirl`, `pixel`, `curtain`, `card-wipe`, `burn`, `corner-converge`, `node-graph` | app config |
| `duration` | Animation length in seconds | app config |
| `easing` | Easing name (see below) | app config |
| `direction` | `left`, `right`, `up`, `down` for `slide`, `curtain`, the start side of the `card-wipe` wave and the travel direction of the `burn` front (`up` starts at the bottom and reaches the top) | `left` |
| `scale` | Alternate scale for `zoom-in`/`zoom-out` | `0.75` / `1.35` |
| `degrees` | Rotation amount for `rotate` | `12` |
| `distance` | Slide distance as a fraction of fully off-screen | `1.0` |
| `sweep_random_start` | Random starting angle for `circular-sweep` | `true` |
| `sweep_random_radius` | Jagged growing radial edge for `circular-sweep` | `true` |
| `sweep_sideways` | Grow a seeded jagged leading edge sideways from one line | `false` |
| `sweep_vary_pace` | Grow angular wedges outward at different seeded rates | `true` |
| `sweep_wedges` | Number of sweep segments or sideways radial bands (positive integer) | `8` |
| `sweep_seed` | Seed for reproducible sweep variations | derived from image and animation position |
| `sweep_blur` | Maximum Gaussian blur sigma in pixels for the incoming image during `circular-sweep` (0–100) | `16` |
| `break_columns` | Columns the image splits into for `break-away` (1–16) | `4` |
| `break_rows` | Rows the image splits into for `break-away` (1–16) | `4` |
| `break_distance` | Piece travel distance as a fraction of fully off-screen | `0.6` |
| `break_rotation` | Maximum piece rotation in degrees | `20` |
| `break_seed` | Seed for reproducible break-away scatter | derived from image and animation position |
| `streak_count` | Number of parallel streams for `liquid-streaks` (1–64) | `12` |
| `streak_angle` | Flow direction for `liquid-streaks` in degrees (`-360 ..= 360`, `0` flows left to right) | `0` |
| `streak_seed` | Seed for reproducible liquid-streak patterns | derived from image and animation position |
| `drop_count` | Number of droplets for `liquid-drops` (1–128) | `24` |
| `drop_size` | Droplet radius for `liquid-drops` as a fraction of the shorter image side (`0.01 ..= 2.0`) | `0.18` |
| `drop_seed` | Seed for reproducible liquid-drop patterns | derived from image and animation position |
| `swirl_count` | Number of spiralling liquid arms for `liquid-swirl` (1–64) | `6` |
| `swirl_twist` | Spiral turns from centre to edge for `liquid-swirl` (`-6 ..= 6`; negative reverses direction) | `1.5` |
| `swirl_seed` | Seed for reproducible liquid-swirl patterns | derived from image and animation position |
| `pixel_width` | Pixel block width for `pixel` in image pixels (positive integer; `width` accepted as an alias) | `16` |
| `pixel_height` | Pixel block height for `pixel` in image pixels (positive integer; `height` accepted as an alias) | `16` |
| `curtain_blur` | Maximum Gaussian blur sigma in pixels for the incoming image during `curtain` (0–100; `blur` accepted as an alias) | `16` |
| `curtain_softness` | Curtain edge softness as a fraction of the image width/height (0–0.5) | `0.08` |
| `card_columns` | Number of columns of cards for `card-wipe` (1–32) | `10` |
| `card_rows` | Number of rows of cards for `card-wipe` (1–32) | `6` |
| `card_depth` | Start depth of `card-wipe` cards as a multiple of the image's shorter side (0–5; `0` disables depth) | `1.0` |
| `card_rotation` | Maximum 3D tilt of each card for `card-wipe` in degrees (0–180) | `60` |
| `card_distance` | Lateral scatter of `card-wipe` cards as a fraction of fully off-screen travel (0–5) | `0.4` |
| `card_seed` | Seed for reproducible `card-wipe` scatter and wipe order | derived from image and animation position |
| `burn_raggedness` | Irregularity of the `burn` fire front as a fraction of the image dimension (0–0.35) | `0.09` |
| `burn_char` | Width of the dark charred-paper band inside the `burn` front as a fraction of the image dimension (0–0.5) | `0.1` |
| `burn_embers` | Width of the glowing ember line during `burn` as a fraction of the image dimension (0.005–0.15) | `0.03` |
| `burn_glow` | Brightness of the glowing ember line during `burn` (0–2) | `1` |
| `burn_fire_color` | CSS colour of the `burn` flame and embers | `#ff7a1a` |
| `burn_seed` | Seed for reproducible `burn` front shapes and ember flicker | derived from image and animation position |
| `converge_scale` | Start scale of each corner copy for `corner-converge` (0.1–3.0) | `0.65` |
| `converge_center_image` | Show a centered image scaled to `converge_center_scale` in front of the converging copies; it grows to fill the frame as they converge | `false` |
| `converge_center_scale` | Start scale of the `converge_center_image` center image for `corner-converge` (0.1–3.0) | `0.4` |
| `converge_distance` | Copy travel as a fraction of the fully off-screen corner distance for `corner-converge` (0–2) | `1.0` |
| `converge_rotation` | Maximum rotation of each copy for `corner-converge` in degrees (0–180) | `15` |
| `converge_stagger` | Per-copy timing stagger for `corner-converge` as a fraction of the transition (0–0.5; `0` moves all copies together) | `0.15` |
| `converge_border` | Border width around each moving `corner-converge` copy and the center image as a fraction of its shorter side (0–0.25; `0` disables) | `0.025` |
| `converge_border_color` | CSS colour of the `corner-converge` copy and center image borders | `#ffffff` |
| `converge_seed` | Seed for reproducible `corner-converge` copy timing | derived from image and animation position |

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
  entire rectangular image is visible when complete. On exit the next image is
  revealed behind the sweeping edge and starts blurred by `sweep_blur`,
  sharpening progressively until it is fully clear when the sweep finishes. On
  entry the animated image itself is revealed and sharpened the same way.
- `break-away` — shatters the image into a grid of pieces. On entry the pieces
  fly in from outside and assemble; on exit they break apart, spin and fade
  out. Pieces travel away from the image centre with a seeded scatter.
- `liquid-streaks` — reveals the image with organic parallel streams of
  liquid flowing in the `streak_angle` direction. Each stream advances at its
  own seeded pace with a rounded, gently pulsing tongue and a soft glossy
  leading edge. On exit the streams recede until the image is gone.
- `liquid-drops` — droplets appear at seeded jittered positions across the
  image and grow into round merging blobs driven by `drop_count` and
  `drop_size`. A soft liquid rim highlights the growing fronts; an exit runs
  the same organic mask in reverse.
- `liquid-swirl` — seeded liquid arms spiral outward from the image centre with
  rounded, gently pulsing tongues and a soft glossy leading edge. `swirl_count`
  sets the number of arms and `swirl_twist` sets the number of turns from the
  centre to the edge (its sign reverses the swirl direction). An exit runs the
  same organic mask in reverse.
- `pixel` — reveals the image as a grid of rectangular pixel blocks, sized by
  `pixel_width` and `pixel_height` (aliases `width` and `height`). Blocks pop
  in one at a time in a deterministic scattered order; an exit reverses the
  reveal.
- `curtain` — sweeps a soft-edged curtain across the image from the given
  `direction` to the opposite side. On exit the outgoing image is masked away
  from that side, revealing the next image behind it; the incoming image starts
  blurred by `curtain_blur` and sharpens progressively as the curtain exposes
  more of it. On entry the animated image itself is revealed and sharpened the
  same way.
- `card-wipe` — splits the image into a grid of cards and collects them in
  3D to form the picture. Each card starts deeper in the scene, tilted around
  its axes and scattered away from its home, then flies forward, straightens
  and locks into its exact pixels. Cards arrive in a seeded wave that starts
  from `direction`; an exit reverses the motion and lifts the cards away to
  reveal the next image. At the end of an entry (and the start of an exit) the
  cards are pixel-identical to the untouched image.
- `burn` — burns the image away with a ragged, swaying fire front that travels
  in `direction`. The front is a seeded, multi-frequency flame shape rather
  than a straight line. Just ahead of it, a dark band of charred paper fades
  back into the intact image, while a flickering line of glowing embers rides
  the boundary. `burn_fire_color` tints the flame, ember line and glow halo;
  hotter cores brighten toward white. On exit the next image appears behind
  the consumed edge; once the fire crosses the whole image the veil is gone.
  On entry the same front
  reveals the image itself, and it also works as a sub-animation.
- `corner-converge` — brings four full copies of the image in from the four
  corners. Each copy starts scaled to `converge_scale`, rotated and positioned
  along its corner diagonal, then grows, straightens and slides inward until all
  four overlap as a single, pixel-exact image. Each moving copy carries a border
  (`converge_border` wide in `converge_border_color`) that fades into the image
  as the copy settles, so the merged picture has no border. `converge_distance`
  controls how far outside the corners they begin, while `converge_stagger` and
  `converge_seed` let the copies arrive slightly out of step. With
  `converge_center_image = true`, an upright center copy starts scaled to
  `converge_center_scale` (smaller than the copies by default) in front of the
  corner copies; the copies fly in behind it and the center image grows to fill
  the screen as they converge, carrying the same border that fades away as the
  image reaches full size. On exit the same
  motion reverses: the single image separates into four bordered copies that
  shrink and leave towards the corners, while the center image shrinks and
  fades out to reveal the next image behind them.
- `none` — no animation. Its duration is forced to zero.
- `node-graph` — evaluates a node graph from the animation's `node_graph`
  (alias `graph`) section to produce the animation state. Graphs can reproduce
  every built-in effect and compose new transitions from scalar and state
  nodes; see [Node graphs](#node-graphs).

### Node graphs

`type = "node-graph"` gives full control over an entry, exit or sub-animation
through a small directed node graph. Each node has a unique `id` and a `type`;
`output` names the state-producing node whose result is applied to the image.
The config format is:

```toml
[images.entry]
type = "node-graph"
duration = 1.2
node_graph = { output = "result", nodes = [
  { id = "t", type = "reveal" },
  { id = "slide", type = "slide", direction = "left", inputs = { reveal = "t" } },
  { id = "fade", type = "fade", inputs = { reveal = "t" } },
  { id = "result", type = "merge", sources = ["slide", "fade"] },
] }
```

`graph = { ... }` is accepted as an alias for `node_graph`, and the equivalent
`[images.entry.node_graph]` table syntax also works. Nodes may be listed in any
order: input references are resolved topologically, and unknown IDs, duplicate
IDs, missing ports, type mismatches and cycles are rejected with an error
naming the offending node. Nodes not reachable from `output` are allowed and
still validated.

Scalar nodes produce a number and state nodes produce an animation state:

| Node type | Output | Description |
| --- | --- | --- |
| `reveal` | scalar | Oriented visibility after easing: `0` at the hidden end and `1` at the settled end, for entries, exits and sub-animations alike |
| `progress` | scalar | Raw linear window progress from `0` to `1` |
| `constant` | scalar | Fixed value from `value` (must be finite) |
| `ease` | scalar | Applies `easing` to the scalar `input` port (default `ease-in-out-cubic`) |
| `math` | scalar | Computes `op` over scalar ports: binary `a`/`b` (`add`, `subtract`, `multiply`, `divide`, `min`, `max`, `power`), unary `a` (`abs`, `sin`, `cos`, `tan`, `sqrt`, `floor`, `ceil`, `round`, `fract`, `negate`) or ternary `a`/`b`/`c` (`clamp`, `mix`, `smoothstep`) |
| `transform` | state | Applies scalar ports `opacity`, `scale`, `rotation`, `offset_x` and `offset_y`, falling back to the same-named fields (defaults: `1, 1, 0, 0, 0`) |
| `fade`, `slide`, `zoom`, `rotate`, `circular-sweep`, `break-away`, `liquid-streaks`, `liquid-drops`, `liquid-swirl`, `pixel`, `curtain`, `card-wipe`, `burn`, `corner-converge` | state | Built-in effect nodes. Each accepts an optional scalar `reveal` port (defaulting to the graph's `reveal`) and all tuning fields of the matching animation type; `zoom` uses `scale` and matches `zoom-in` (set `scale` above `1` for a `zoom-out`-style move) |
| `merge` | state | Combines the state nodes listed in `sources` in order. Transforms compose and masks keep the least-visible contribution, matching overlapping native animations |

Effect nodes do not have their own duration or easing; the outer animation
supplies the timing and easing, while `reveal` selects the progress fed to
each effect. When an effect omits a seed, it defaults to the same seed a native
animation with the outer animation's label would derive, so a graph preset
matches the built-in effect exactly. Every `AnimationKind` except
`NodeGraph` has a matching graph preset available from Rust through
`animation_builder::builtin_preset(kind)`; `NodeGraph` returns `None`.

A custom transform that combines scale, fade, rotation and a sinusoidal drift:

```toml
[images.entry]
type = "node-graph"
duration = 1.0
node_graph = { output = "result", nodes = [
  { id = "rev", type = "reveal" },
  { id = "prog", type = "progress" },
  { id = "half", type = "constant", value = 0.5 },
  { id = "one", type = "constant", value = 1.0 },
  { id = "amp", type = "constant", value = 0.15 },
  { id = "tau", type = "constant", value = 6.283185307179586 },
  { id = "phase", type = "math", op = "multiply", inputs = { a = "prog", b = "tau" } },
  { id = "wave", type = "math", op = "sin", inputs = { a = "phase" } },
  { id = "drift", type = "math", op = "multiply", inputs = { a = "wave", b = "amp" } },
  { id = "result", type = "transform", rotation = 10, inputs = { opacity = "rev", scale = "half", offset_x = "drift" } },
] }
```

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

Circular sweeps can also progressively sharpen the incoming image as the
reveal advances:

```toml
[images.exit]
type = "circular-sweep"
duration = 1.0
sweep_blur = 20
```

The blur is largest at the start of the reveal and decreases to zero as the
sweep completes. `sweep_blur = 0` disables it.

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

Liquid transitions can be tuned per animation as well:

```toml
[images.entry]
type = "liquid-streaks"
duration = 1.0
streak_count = 16
streak_angle = -25 # diagonal streams
streak_seed = 42   # optional; change for another flow pattern

[images.exit]
type = "liquid-drops"
duration = 1.0
drop_count = 32
drop_size = 0.22
drop_seed = 7      # optional; change for another droplet layout
```

`liquid-streaks` controls the number of parallel streams and their flow
direction. `liquid-drops` controls the number of droplets and their radius as
a fraction of the shorter image side. Both masks are deterministic, monotonic
from fully hidden to fully visible on entry (and the reverse on exit), and
default their seeds from the image and animation position. They work for
entries, exits and sub-animations.

A swirling liquid reveal can be configured as well:

```toml
[images.entry]
type = "liquid-swirl"
duration = 1.0
swirl_count = 8
swirl_twist = 2.0  # negative turns the opposite way
swirl_seed = 11    # optional; change for another swirl pattern
```

`liquid-swirl` spirals liquid arms out from the image centre, with each arm
advancing at its own seeded pace and a soft liquid rim highlighting the moving
fronts. It is deterministic and monotonic on entry and exit and works for
entries, exits and sub-animations.

A pixel reveal can be tuned by block size:

```toml
[images.entry]
type = "pixel"
duration = 1.0
pixel_width = 24   # alias: width
pixel_height = 12  # alias: height
```

Blocks are measured in pixels of the fitted image; smaller values produce
finer pixels. `pixel` works for entries, exits and sub-animations too.

A curtain transition can tune its blur and edge:

```toml
[images.exit]
type = "curtain"
direction = "left"   # reveal the next image from left to right
duration = 1.0
curtain_blur = 20    # alias: blur
curtain_softness = 0.1
```

The blur amount is largest at the start of the reveal and decreases to zero as
the curtain moves across. `curtain` works for entries, exits and
sub-animations too.

A 3D card wipe can be tuned with a different grid and flight distance:

```toml
[images.entry]
type = "card-wipe"
duration = 1.0
card_columns = 12     # grid of cards
card_rows = 7
card_depth = 1.2      # starts deeper, measured in shorter-side lengths
card_distance = 0.45  # lateral scatter as a fraction of off-screen travel
card_rotation = 65    # maximum 3D tilt in degrees
direction = "left"    # collection wave starts at this side
card_seed = 42        # optional; change for another scatter pattern
```

Cards are rendered with a real perspective projection: they rotate around the
X, Y and Z axes and move along the depth axis while converging on their final
flat arrangement. `card_columns = 1` with `card_rows = 1` gives one large
photo card, while larger grids make the image assemble from many smaller
pixels. `card_seed` and `direction` work for entries, exits and
sub-animations too; the seed defaults from the image and animation position.

A burning transition can tune its ragged front, charred edge and embers:

```toml
[images.exit]
type = "burn"
direction = "up"     # fire rises from the bottom to the top
duration = 1.2
burn_raggedness = 0.1  # ragged wave amplitude (0–0.35)
burn_char = 0.12       # dark charred-paper band width (0–0.5)
burn_embers = 0.035    # glowing ember line width (0.005–0.15)
burn_glow = 1.2        # ember brightness (0–2)
burn_fire_color = "#ff7a1a" # CSS colour of the flame and embers
burn_seed = 42         # optional; change for another front pattern
```

`burn` is an exit transition revealing the next image behind the fire; it can
also be used for entries and sub-animations. `burn_seed` defaults from the
image and animation position. Set `direction = "up"` to burn from bottom to
top, or use `left`, `right` and `down` for the other travel directions.

A corner-converge transition brings four copies of the image in from the
corners to form one picture:

```toml
[images.entry]
type = "corner-converge"
duration = 1.0
converge_scale = 0.65   # each corner copy starts at this scale (0.1–3)
converge_center_image = true # show a center image in front of the copies
converge_center_scale = 0.4 # center image starts smaller at this scale (0.1–3)
converge_distance = 1.0 # travel as a fraction of off-screen (0–2; 1 = from outside)
converge_rotation = 15  # maximum copy rotation in degrees (0–180)
converge_stagger = 0.15 # per-copy timing variation (0–0.5; 0 = in lockstep)
converge_border = 0.025 # copy and center border width fraction (0–0.25; 0 = off)
converge_border_color = "#ffffff" # CSS colour of the copy and center border
converge_seed = 42      # optional; change which copies move out of step
```

On `entry` the four copies converge and merge into the exact image. On `exit`
the image separates back into copies that leave towards the four corners,
revealing the next image. It also works for sub-animations; `in` converges from
the corners, `out` disperses to them and `pulse` converges and disperses within
the window. With `converge_center_image = true`, the entry starts with the image
centered at `converge_center_scale` while copies fly in behind it, and the center
image scales up to fill the frame. `converge_seed` defaults from the image and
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

### Continuous motion: `[motion]` and `[images.motion]`

Entry and exit animations play only at the start or end of an image slot.
Continuous motion runs by default for the whole time the image is displayed,
so a still image feels alive. The optional `start` (default `0.0`) and
`duration` (default the rest of the image) keys restrict it to a window inside
each image slot; the window is clamped to the remaining image time and motion
starting at or after the end of the image is skipped. The top-level `[motion]`
section applies to every image; a per-image `[images.motion]` section overrides
it completely (it does not merge unspecified keys), and `type = "none"`
disables inherited global motion.

```toml
[motion]
type = "ken-burns"      # none | ken-burns | float | wave | ripple | lens | shimmer | confetti
speed = 0.25            # cycles per second for periodic motions
strength = 1.0          # overall multiplier (0.0 ..= 3.0)

[[images]]
path = "photos/02.jpg"

[images.motion]
type = "lens"
radius = 0.22
magnification = 0.35
start = 0.5             # optional window start in seconds (default 0.0)
duration = 1.5          # optional window length (default rest of image)
```

The motion kinds are:

- `ken-burns` — slowly zooms in and pans across the frame for the whole motion
  window (default: the image slot);
- `float` — gently drifts in a looping path, sways in rotation and breathes in
  scale;
- `wave` — a travelling sinusoidal ripple distorts the image as it passes.
  `radius` leaves a circular area untouched and only applies the wave outside
  it, with a soft falloff at the edge; `position` anchors that clear area to
  any of the nine positions (default `center`). Optional `x`/`y` coordinates
  in pixels from the image's top-left override the anchor on each axis;
- `ripple` — concentric water rings expand outward from a centre point,
  refracting the image radially with a soft gleam on the ring crests. The rings
  fade out towards `radius` (a reach in fractions of the shorter side, default
  `1.0`); `position`, `x` and `y` place the centre just like the `wave` clear
  area. Set `ripple_multi = true` for multiple ripple sources spread across the
  whole image and activated in a seeded random order; `ripple_count` sets the
  number as a fixed count (`5`) or an inclusive range (`[2, 6]`) chosen from
  `seed`, defaulting to a random count in `2..=6` in multi mode. `clear_radius`
  leaves a circular area centered on `position`/`x`/`y` completely untouched
  (no source is placed inside it, with a soft falloff outside);
- `lens` — a circular magnifying glass with a soft glass rim sweeps around the
  image;
- `shimmer` — a soft diagonal band periodically sweeps across the image,
  blurring the portion inside the band while the pixels outside it stay sharp.
  `shimmer_blur` (alias `blur`) sets the maximum Gaussian blur sigma and
  scales with `strength`; `width` sets the band width and `degrees` its travel
  angle.
- `confetti` — colourful paper pieces fall, sway and tumble over the image.
  `confetti_count` sets the number of pieces, `confetti_size` their size as a
  fraction of the image's shorter side, and `confetti_colors` accepts a CSS
  colour palette; the default is an eight-colour palette.

| Key | Meaning | Default |
| --- | --- | --- |
| `type` | Motion style, or `none` to disable | `none` |
| `start` | Motion window start in seconds relative to the image slot (`>= 0.0`) | `0.0` |
| `duration` | Motion window length in seconds (`> 0.0`); clamped to the remaining image time | rest of the image |
| `strength` | Overall effect strength multiplier (`0.0 ..= 3.0`) | `1.0` |
| `speed` | Cycles per second for periodic motions (`0.0 ..= 10.0`; ignored by `ken-burns`) | `0.25` |
| `seed` | Seed for reproducible phase and pattern variation | derived from image position |
| `zoom` | `ken-burns` extra zoom at the end of the slot (`0.0 ..= 1.0`) | `0.12` |
| `distance` | `ken-burns` pan travel / `float` drift as a fraction of the frame (`0.0 ..= 0.5`) | `0.04` / `0.03` |
| `direction` | `ken-burns` pan direction (`left`, `right`, `up`, `down`) | `right` |
| `degrees` | `float` rotation sway, or `wave` / `shimmer` travel angle in degrees (`-360 ..= 360`) | `2` / `0` / `-30` |
| `scale` | `float` breathing scale amplitude (`0.0 ..= 0.5`) | `0.03` |
| `amplitude` | `wave` / `ripple` displacement as a fraction of the shorter image side (`0.0 ..= 0.25`) | `0.02` |
| `wavelength` | `wave` / `ripple` wavelength as a fraction of the shorter image side (`0.01 ..= 4.0`) | `0.25` |
| `radius` | `lens` radius / `wave` clear-area radius / `ripple` reach as fractions of the shorter image side (`0.01 ..= 0.5` for `lens`, `0.0 ..= 1.0` for `wave`, `0.01 ..= 2.0` for `ripple`; `wave` only animates outside its clear circle, `ripple` fades out towards its reach) | `0.22` / `0` / `1.0` |
| `position` | `wave` clear-area / `ripple` centre or multi-ripple clear-area anchor (`top-left`, `top-center`, `top-right`, `center-left`, `center`, `center-right`, `bottom-left`, `bottom-center`, `bottom-right`) | `center` |
| `x`, `y` | `wave` clear-area / `ripple` centre or multi-ripple clear-area coordinates in pixels from the image's top-left edge (`0 ..= 10000`); each overrides its anchor axis | anchor from `position` |
| `ripple_multi` | `ripple`: enable multiple sources spread across the image, activated in random order (a count or range above one also enables it) | `false` |
| `ripple_count` | `ripple`: fixed source count or inclusive `[min, max]` range chosen from `seed` (`1 ..= 12`) | `1` (single) / random `2..=6` when multi is enabled |
| `clear_radius` | `ripple`: radius of the untouched clear area as a fraction of the shorter image side (`0.0` disables) | `0.0` |
| `magnification` | `lens` magnification strength (`0.0 ..= 2.0`) | `0.35` |
| `width` | `shimmer` blur-band width as a fraction of the image diagonal (`0.01 ..= 2.0`) | `0.2` |
| `shimmer_blur` | `shimmer` maximum Gaussian blur sigma in pixels (`0.0 ..= 100.0`, scaled by `strength`; `blur` accepted as an alias) | `16` |
| `confetti_count` | `confetti` number of falling pieces (`1 ..= 500`) | `100` |
| `confetti_size` | `confetti` piece size as a fraction of the shorter image side (`0.005 ..= 0.2`) | `0.025` |
| `confetti_colors` | `confetti` list of 1–32 CSS colours used by the pieces | eight-colour palette |

Static effects (`[images.effects]`, `[effects]`) still run once when the image
is prepared; continuous motion is applied after them, every frame. Geometric
motions (`ken-burns`, `float`) are composed with the entry transform, and a
moving image stays alive through the hold between entry and exit. A timed
motion window uses its own local clock, so periodic motion starts at phase zero
and `ken-burns` spans the configured window. When the exit animation starts,
the current moving image is frozen and used as the exit image; the exit
transform or reveal is applied on top of that frozen state, so there is no jump
back to the static image and no motion continuing underneath the exit. The exit
animation keeps its configured start time and full duration.
A `contain`-fitted image moves and distorts inside its letterboxed area; motion
does not fill the letterbox.

### `[showcase]` — global grid showcase

The optional top-level `[showcase]` section replaces the normal image timeline
with a global grid showcase effect. It works on a black background regardless
of `[output].background`:

```toml
[showcase]
enabled = true             # optional; a present section is enabled by default
grid_duration = 1.5        # seconds the initial grid is shown
zoom_duration = 3.0        # seconds each image zooms from its grid cell
stay_duration = 2.0        # seconds each fullscreen image stays
slide_duration = 0.8       # seconds the slide to the next image takes
direction = "left"         # left | right | up | down
easing = "ease-in-out-cubic"
grid_gap = 0.02            # gap fraction of the shorter canvas side (0..0.4)
```

| Key | Meaning | Default |
| --- | --- | --- |
| `enabled` | Active when `true`; a present `[showcase]` section is enabled unless set to `false` | `true` |
| `grid_duration` | Seconds the complete grid is shown before the first image zooms in (`0` skips the grid-only intro) | `1.5` |
| `zoom_duration` | Seconds each image takes to zoom from its grid cell to fullscreen | `3.0` |
| `stay_duration` | Seconds each fullscreen image stays in place | `2.0` |
| `slide_duration` | Seconds the current image takes to slide out while the grid returns for the next image (`0` switches instantly) | `0.8` |
| `direction` | Direction the fullscreen image slides out towards (`left`, `right`, `up` or `down`); the grid enters from the opposite side | `left` |
| `easing` | Easing applied to the zoom and slide phases | `ease-in-out-cubic` |
| `grid_gap` | Gap between grid cells and around the grid as a fraction of the shorter canvas side (`0.0..=0.4`) | `0.02` |

Timeline when enabled:

1. All images are laid out in an automatic grid on black for `grid_duration`.
   Columns and rows are derived from the image count (`ceil(sqrt(count))`
   columns), so cell size depends on how many images there are. The last,
   partially filled row is centred, and every tile uses the image's source
   aspect ratio contain-fitted inside its cell.
2. For each image in order, its grid tile slowly zooms to fill the whole screen
   over `zoom_duration` while the grid stays visible behind and around it. The
   fullscreen frame is cover-fitted so it fills the canvas, and the tile grows
   with the configured `easing`.
3. The fullscreen image stays in place for `stay_duration`.
4. If another image follows, the fullscreen image slides out towards `direction`
   while the grid slides in from the opposite side over `slide_duration`. The
   next image's grid tile is then ready to zoom in. The final image ends on its
   fullscreen hold.

Static effects (`[effects]` and `[images.effects]`) are applied to both the grid
thumbnails and the fullscreen image, and `[watermark]` is still drawn on every
frame. While the showcase is active it bypasses per-image `duration`,
`entry`/`exit`/`sub_animations`, continuous `[motion]` and `[transition]`
settings. The total video is
`grid_duration + n * (zoom_duration + stay_duration) + (n - 1) * slide_duration`
with each phase rounded to frames automatically.

### `[transition]` — crossfade and carousel between slots

Transitions overlap the end of one image slot with the start of the next.
Two transition styles are available:

```toml
[transition]
crossfade = true          # true | false | seconds; false/0 = off
carousel = false          # true | false | seconds; false/0 = off
direction = "left"        # carousel slide direction
scale = 0.65              # carousel zoom-out scale
easing = "ease-in-out-cubic"
```

| Key | Meaning | Default |
| --- | --- | --- |
| `crossfade` | `true` enables it, `false` disables it, a number sets the duration in seconds | app config |
| `carousel` | `true` enables it, `false` disables it, a number sets the duration in seconds | app config |
| `carousel_duration` | Explicit duration used with `carousel = true` | app config |
| `direction` | Carousel slide direction: `left`, `right`, `up` or `down` (`carousel_direction` is an alias) | app config |
| `scale` | Zoom-out scale of the current image during the carousel transition (`0.1..=0.95`; `carousel_scale` is an alias) | app config |
| `easing` | Easing applied to the crossfade blend and carousel motion | app config |

- `crossfade = true` uses the `defaults.crossfade_duration` from the
  application config (0.5s by default). `carousel = true` uses
  `defaults.carousel_duration` (0.8s by default).
- Omitted `crossfade` and `carousel` inherit `defaults.crossfade` and
  `defaults.carousel` (both off by default).
- `crossfade = 0.6` or `carousel = 0.6` sets an explicit duration.
- Set `disable_crossfade = true` on an image to cut at its outgoing boundary;
  other boundaries are unaffected. It has no effect on the last image or on
  carousel transitions.
- A transition is a true overlap: total video length is the sum of the image
  durations minus each transition. Two 3s images with a 0.5s crossfade produce
  5.5s of video.
- A transition is clamped to half of the shorter adjacent slot. This keeps
  transitions from overlapping each other, so at most two images are blended in
  any frame.
- The crossfade blends two fully composited canvases, so `contain` letterboxing
  fades correctly.
- The carousel transition zooms the current image out to `scale`, revealing the
  previous and next images on either side, then slides the strip in `direction`
  while the next image grows back to fill the frame. `left` moves the current
  image left and brings the next image in from the right; the other directions
  work the same way vertically or in reverse. The first image has no previous
  neighbor and the last has no next neighbor beyond the slide. Set
  `carousel = false` (or `0`) in the usrcfg to disable a carousel enabled by
  the application config.
- If both `crossfade` and `carousel` are enabled, the carousel takes precedence
  and a warning is logged.
- Image entry/exit animations still run during their own slot, so their opacity
  combines with the transition. Set `entry`/`exit` to `none` if you want the
  transition to be the only effect.
- While an image plays its exit animation without a carousel, the next image is
  used as a sharp, cover-fit backdrop behind it instead of the configured
  background colour. Entry animations and the hold between entry and exit keep
  the configured background, and the last image has no next image.
- A transition needs at least two images; it is ignored (with a warning) for a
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
# Optional absolute coordinates (pixels from the canvas's top-left corner):
# x = 120
# y = 40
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
| `x` | Absolute X coordinate of the text's left edge in pixels from the canvas's left edge (0–10000); overrides the horizontal anchor and margin | anchored |
| `y` | Absolute Y coordinate of the text's top edge in pixels from the canvas's top edge (0–10000); overrides the vertical anchor and margin | anchored |

All shared [text styling effects](#text-styling-effects) are also accepted in
`[watermark]`.

Setting `x` and `y` positions the watermark's top-left corner directly. Either
coordinate can be used on its own: the other axis keeps following `position`
and `margin`. For example, `x = 40` with `position = "bottom-center"` pins the
text to the left while keeping it near the bottom. In the web interface,
clicking anywhere on the static watermark preview sets both `x` and `y` to the
corresponding canvas position.

The embedded font is DejaVu Sans (see `assets/fonts/LICENSE-DejaVu.txt`). The
watermark is drawn after all image compositing, so it stays sharp and identical
for the whole video. It is also included in preview frames.

### Text styling effects

The same optional effect keys can be added to `[watermark]`, `[text_animation]`,
`[[text_animations]]`, timeline text clip inspectors, and text animation gallery
presets. They are flattened at the top level of those sections (no nested
table). With no effect keys set, text renders exactly as plain text.

```toml
[watermark]
text = "Styled title"
color = "#ffffff"
shadow_color = "#000000"
shadow_offset_x = 3
shadow_offset_y = 3
shadow_blur = 5
shadow_opacity = 0.75
outline_color = "#102030"
outline_width = 2
glow_color = "#00d5ff"
glow_radius = 14
glow_opacity = 0.55
gradient_color = "#ff66cc"
gradient_direction = "vertical"  # horizontal | vertical | diagonal
```

| Key | Meaning | Default |
| --- | --- | --- |
| `shadow_color` | Any CSS colour for the drop shadow. Setting any `shadow_*` field enables the shadow | `#000000` |
| `shadow_offset_x` | Horizontal shadow offset in pixels (`-1000`–`1000`; negative moves left) | `2` |
| `shadow_offset_y` | Vertical shadow offset in pixels (`-1000`–`1000`; negative moves up) | `2` |
| `shadow_blur` | Shadow blur radius in pixels (`0`–`200`; `0` is a sharp shadow) | `4` |
| `shadow_opacity` | Shadow opacity (`0.0`–`1.0`) | `0.7` |
| `outline_color` | Any CSS colour for the outline. Setting any `outline_*` field enables it | `#000000` |
| `outline_width` | Outline width in pixels (`0`–`200`; `0` disables the outline) | `2` |
| `glow_color` | Any CSS colour for the persistent glow halo. Omit to follow the fill colour. Setting any `glow_*` field enables the glow | fill colour |
| `glow_radius` | Glow halo radius in pixels (`0`–`200`; `0` disables the glow) | `12` |
| `glow_opacity` | Glow opacity (`0.0`–`1.0`) | `0.6` |
| `gradient_color` | Second colour for a vertical/horizontal/diagonal gradient fill blending from the text `color`. Omit for a solid fill | off |
| `gradient_direction` | Gradient direction: `horizontal`, `vertical` or `diagonal` | `vertical` |

Effects are composited in the order shadow → glow → outline → fill. Because
every text section shares the same renderer, shadows, outlines, glows and
gradients behave the same on static watermarks, animated text overlays and
timeline clips.

### `[text_animation]` — animated text over every frame

An optional animated text overlay is drawn above every rendered frame,
including crossfades and the grid showcase. The text remains visible for the
whole video while the selected effect runs continuously; its timing uses
global video time, so it is independent of the image timeline and per-image
animations. It is drawn after the image compositing and after `[watermark]`,
so it always appears on top.

```toml
[text_animation]
text = "Animated title"
type = "wave"            # primary: none | pulse | wave | bounce | shake | glow | rainbow | tron-light-cycle | typewriter | path
secondary_effect = "color-transition"  # optional secondary: none | color-transition
speed = 0.5              # cycles/s; characters/s for typewriter (default 5); one traversal for path
strength = 1.0           # effect strength multiplier
font = "fonts/MyFont.ttf" # optional; .ttf or .otf
size = 48
letter_spacing = 0
color = "#ffffff"
color_to = "#ff0000"     # second colour for color-transition
opacity = 1.0
position = "center"
margin = 24
# x = 100                # optional absolute coordinates
# y = 40
# path = [{ x = 0.1, y = 0.2 }, { x = 0.5, y = 0.8 }, { x = 0.9, y = 0.2 }]  # required for type = "path"
```

| Key | Meaning | Default |
| --- | --- | --- |
| `text` | Text to draw; an empty value disables the overlay | required |
| `type` | Primary animation applied while the text stays visible: `none` (static), `pulse` (scale), `wave` (travelling vertical wave), `bounce` (sequential hops), `shake` (jitter), `glow` (pulsing halo), `rainbow` (cycling hue), `tron-light-cycle` (neon outline traced by a glowing light-cycle trail whose head loops around the letter contours), `typewriter` (reveals one character at a time, then holds the complete text), `path` (letters travel along the drawn path and settle into their actual text positions) | `none` |
| `secondary_effect` | Optional secondary effect applied together with `type`: `none` or `color-transition` (smoothly fades from `color` to `color_to` and back) | `none` |
| `speed` | Animation speed in cycles per second (0.05–10.0), or characters per second for `typewriter`. For `path`, one cycle is one complete traversal and settle | `0.5` (`5.0` for `typewriter`) |
| `strength` | Effect strength multiplier (0.0–3.0) | `1.0` |
| `font` | `.ttf` or `.otf` file, resolved like image paths | embedded DejaVu Sans |
| `size` | Font size in pixels (1–1000) | `48` |
| `letter_spacing` | Extra space between letters in pixels; negative values tighten the text | `0` |
| `color` | Any CSS colour; starting colour for the `color-transition` secondary effect and used as-is except for `rainbow`. The `tron-light-cycle` effect draws the neon trail and glow in this colour with a brighter white-hot head; cyan tones such as `#00e5ff` give the classic light-cycle look | `#ffffff` |
| `color_to` | Second colour for the `color-transition` secondary effect | `#ff0000` |
| `opacity` | `0.0`–`1.0` | `1.0` |
| `position` | `top-left`, `top-center`, `top-right`, `center-left`, `center`, `center-right`, `bottom-left`, `bottom-center`, `bottom-right` | `center` |
| `margin` | Distance from the canvas edges in pixels (0–10000) | `24` |
| `x` | Absolute X coordinate of the text's left edge in pixels from the canvas's left edge (0–10000); overrides the horizontal anchor and margin | anchored |
| `y` | Absolute Y coordinate of the text's top edge in pixels from the canvas's top edge (0–10000); overrides the vertical anchor and margin | anchored |

All shared [text styling effects](#text-styling-effects) are also accepted in
`[text_animation]`. The `glow` animation effect can be combined with a
persistent `glow_radius` style; `rainbow` and `color-transition` still animate
the fill colour used by the other layers and gradients.

The Text animation card in the web interface shows a live animated preview
over the selected image, rendered with the image animations and motion
disabled so only the text effect is visible. Periodic previews loop one full
animation cycle at the configured `speed`, distributing frame delays so the
loop completes the cycle at the right duration without a seam. A `typewriter`
preview reveals the full text at the configured character rate and holds it
briefly before looping. A `path` preview shows the letters travelling along the
drawn path into their settled text, then holds briefly before looping. For
`path` animations, drag on the Text animation preview (or the gallery preview)
to draw a new polyline; the green point marks the start and the orange point
the end. The timeline clip inspector also provides a drawing pad. The overlay is
also included in animation preview frames and the static preview frame.

### `[[text_animations]]` — timed text clips

Each `[[text_animations]]` table creates a separate text clip positioned on the
global video timeline. `start` and `duration` are measured in seconds. Clips are
independent and may overlap; each active clip is rendered above the image and
other text layers. Existing `[text_animation]` remains the continuous,
whole-video overlay and can be used alongside these clips.

The text style, animation and effect keys are the same as `[text_animation]`
(including the shared text styling effects). Optional
`[text_animations.entry]` and `[text_animations.exit]` tables use the same
animation types and options as `[images.entry]` and `[images.exit]`, including
`node-graph`; choose `type = "none"` to disable either transition. The web
timeline's **+ Add text clip** control places a clip where you click in the Text
lane; drag it to move it and use its right edge to resize it. Each clip has its
own inspector for text, style, timing, entry, and exit.

### Text animation gallery (web interface)

The web interface's home page includes a reusable text animation gallery. It
stores named animation styles in the SQLite database and deliberately omits the
text content and font selection: entries keep only the primary and secondary
effects, speed, strength, size, letter spacing, colours, opacity, position,
margin, X/Y coordinates, any drawn `path` points, and all shared text styling
effects (shadow, outline, glow and gradient). Gallery previews render with the
embedded DejaVu Sans font and either sample text or preview text typed in the
editor, and that preview text is never saved.

Applying a saved animation to a session or template copies its animation and
styling fields into the selected project while preserving that project's own
custom `text` and `font`. Because settings are copied rather than linked,
editing or deleting a gallery entry does not change existing sessions or
templates. The downloaded or rendered `usrcfg` therefore contains the complete
concrete `[text_animation]` section with the project's custom text, so the same
stored animation can be reused on any image-based video with any text.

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
carousel = false                # carousel transition enabled by default?
carousel_duration = 0.8         # used by `carousel = true`
carousel_direction = "left"     # left | right | up | down
carousel_scale = 0.65           # current-image zoom-out scale
carousel_easing = "ease-in-out-cubic"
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
   [`simple-easing`](https://crates.io/crates/simple-easing) function, and
   evaluate the continuous motion when inside its optional `start`/`duration`
   window using the window-local time (resampling or shading the image for
   `wave`, `ripple` (single or multi-source) and `lens`, blurring the sweeping
   band for `shimmer`, or adding a transform for `ken-burns` and `float`).
   When an exit animation starts, the current motion state is frozen and used
   as the exit image, with the exit animation applied on top, without changing
   the exit's own timing or duration. During a crossfade, both adjacent slots
   are rendered and their canvases are blended. During a carousel transition,
   the previous, current and next images are rendered as zooming/sliding cards.
   When `[showcase]` is enabled, the frame timeline instead follows the grid
   overview, zoom, stay and slide phases described above on a black canvas.
4. Apply motion, scale/rotation/translation/opacity, animated masks and
   formations (circular-sweep, liquid-streaks, liquid-drops, liquid-swirl,
   pixel, curtain, 3D card-wipe, burn and corner-converge) and
   alpha-composite the image over the next image (fitted with
   `cover` and optionally blurred for a circular-sweep or curtain transition)
   while its exit animation runs, or over the configured background during
   entry and hold (and for the last image), then write the raw RGBA frame to
   ffmpeg.
5. ffmpeg encodes the stream to the chosen container.

Rendering is deterministic: the frame count per image is
`round(duration * fps)` (at least one), so rounding does not drift across
images. When a crossfade or carousel is enabled, adjacent slots overlap by the
transition frames, so the total is `sum(frames) - sum(transition_frames)`. The
last frame of an image is at `(frames - 1) / fps`, as usual for video.

## Tests

```bash
cargo test
```

The integration test renders a small MP4 when `ffmpeg` is available and skips
cleanly otherwise.

## Limits and future work

- No audio track.
- One entry animation, one exit animation and one continuous motion per image;
  motion can be limited to a timed window with `start`/`duration`.
- Static effects (blur, colour, vignette, bevel) do not animate over time;
  continuous motion is configured separately with `[motion]` / `[images.motion]`.
- The web UI edits the common usrcfg fields. It exposes entry, exit and
  sub-animation types including the circular-sweep, break-away, liquid-streaks,
  liquid-drops, liquid-swirl, pixel, curtain, card-wipe, burn and
  corner-converge options and all motion kinds, plus a node graph editor for
  `node-graph` animations. Raw TOML editing is not available, and non-graph
  animations do not expose `zoom-in`/`zoom-out` scale, `rotate` degrees and
  `slide` distance directly; use a node graph or download the generated
  `usrcfg.toml` for those.
