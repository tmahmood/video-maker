//! Node-based transition graphs.
//!
//! A node graph is an alternative way to define an entry, exit or sub-animation
//! (`type = "node-graph"`). Nodes compute scalar values or contribute animation
//! state; [`GraphNodeKind::Merge`] combines multiple state contributions, so a
//! graph can reproduce every built-in transition effect and compose new ones
//! from the same primitives.
//!
//! The config format is a list of nodes with explicit input connections:
//!
//! ```toml
//! [[images.entry.node_graph.nodes]]
//! id = "reveal"
//! type = "reveal"
//!
//! [[images.entry.node_graph.nodes]]
//! id = "slide"
//! type = "slide"
//! direction = "left"
//! inputs = { reveal = "reveal" }
//!
//! [[images.entry.node_graph.nodes]]
//! id = "fade"
//! type = "fade"
//! inputs = { reveal = "reveal" }
//!
//! [[images.entry.node_graph.nodes]]
//! id = "result"
//! type = "merge"
//! sources = ["slide", "fade"]
//! ```
//!
//! and `output = "result"` in `[images.entry.node_graph]`.
//!
//! Scalar source nodes are `reveal` (oriented visibility after easing: `0` at
//! the hidden end, `1` at the settled end for entries and exits alike),
//! `progress` (raw linear window progress `0..1`), and `constant`. Scalar
//! processing nodes are `ease`, `math` and `transform`. State-producing nodes
//! are `transform`, the effect nodes (`fade`, `slide`, `zoom`, `rotate`,
//! `circular-sweep`, `break-away`, `liquid-streaks`, `liquid-drops`,
//! `liquid-swirl`, `pixel`, `curtain`, `card-wipe`, `burn`, `corner-converge`)
//! and `merge`.

use std::collections::{BTreeMap, HashMap, VecDeque};

use anyhow::{bail, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::animation::{apply_reveal, merge_state, AnimationState};
use crate::app_config::AppConfig;
use crate::config::{
    easing_function, resolve_animation, AnimationConfig, AnimationKind, Direction, Easing,
    ResolvedAnimation,
};

/// A node graph definition attached to an animation (`[images.entry.node_graph]`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct NodeGraphConfig {
    /// ID of the state-producing node whose output is the animation state.
    pub output: String,
    /// Nodes in arbitrary order. Input connections refer to node IDs and are
    /// resolved topologically.
    #[serde(default)]
    pub nodes: Vec<GraphNodeConfig>,
}

/// Node types available to a node graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum GraphNodeKind {
    /// Oriented reveal: 0 at the hidden end, 1 at the settled end (eased).
    Reveal,
    /// Raw linear animation window progress from 0 to 1.
    Progress,
    /// A fixed scalar value.
    Constant,
    /// Apply an easing function to a scalar input.
    Ease,
    /// Evaluate a scalar math operation on the inputs.
    Math,
    /// Compose an animation state from scalar transform inputs.
    Transform,
    /// Fade opacity from the reveal input.
    Fade,
    /// Move the image from/to one side.
    Slide,
    /// Scale the image around its centre while fading.
    Zoom,
    /// Rotate the image while fading.
    Rotate,
    /// Circular wipe mask.
    CircularSweep,
    /// Grid shatter/assemble.
    BreakAway,
    /// Parallel liquid streams.
    LiquidStreaks,
    /// Growing liquid droplets.
    LiquidDrops,
    /// Spiralling liquid arms.
    LiquidSwirl,
    /// Pixel-block reveal.
    Pixel,
    /// Soft-edged curtain wipe.
    Curtain,
    /// 3D grid of collecting cards.
    CardWipe,
    /// Ragged fire-front burn.
    Burn,
    /// Four corner copies converging into one image.
    CornerConverge,
    /// Combine state contributions in `sources` order.
    Merge,
}

impl GraphNodeKind {
    fn is_state(self) -> bool {
        matches!(
            self,
            Self::Transform
                | Self::Fade
                | Self::Slide
                | Self::Zoom
                | Self::Rotate
                | Self::CircularSweep
                | Self::BreakAway
                | Self::LiquidStreaks
                | Self::LiquidDrops
                | Self::LiquidSwirl
                | Self::Pixel
                | Self::Curtain
                | Self::CardWipe
                | Self::Burn
                | Self::CornerConverge
                | Self::Merge
        )
    }

    fn effect_kind(self) -> Option<AnimationKind> {
        Some(match self {
            Self::Fade => AnimationKind::Fade,
            Self::Slide => AnimationKind::Slide,
            Self::Zoom => AnimationKind::ZoomIn,
            Self::Rotate => AnimationKind::Rotate,
            Self::CircularSweep => AnimationKind::CircularSweep,
            Self::BreakAway => AnimationKind::BreakAway,
            Self::LiquidStreaks => AnimationKind::LiquidStreaks,
            Self::LiquidDrops => AnimationKind::LiquidDrops,
            Self::LiquidSwirl => AnimationKind::LiquidSwirl,
            Self::Pixel => AnimationKind::Pixel,
            Self::Curtain => AnimationKind::Curtain,
            Self::CardWipe => AnimationKind::CardWipe,
            Self::Burn => AnimationKind::Burn,
            Self::CornerConverge => AnimationKind::CornerConverge,
            _ => return None,
        })
    }
}

/// Scalar operation for a `math` node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MathOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Min,
    Max,
    Power,
    Abs,
    Sin,
    Cos,
    Tan,
    Sqrt,
    Floor,
    Ceil,
    Round,
    Fract,
    Negate,
    /// Clamp `a` between `b` and `c`.
    Clamp,
    /// Linear interpolation from `a` to `b` by `c`.
    Mix,
    /// Smoothstep between edges `a` and `b` at `c`.
    Smoothstep,
}

impl MathOp {
    fn ports(self) -> &'static [&'static str] {
        match self {
            Self::Add
            | Self::Subtract
            | Self::Multiply
            | Self::Divide
            | Self::Min
            | Self::Max
            | Self::Power => &["a", "b"],
            Self::Abs
            | Self::Sin
            | Self::Cos
            | Self::Tan
            | Self::Sqrt
            | Self::Floor
            | Self::Ceil
            | Self::Round
            | Self::Fract
            | Self::Negate => &["a"],
            Self::Clamp | Self::Mix | Self::Smoothstep => &["a", "b", "c"],
        }
    }
}

/// One node in a [`NodeGraphConfig`].
///
/// Effect nodes accept the same tuning fields as [`AnimationConfig`]; a graph
/// node's `inputs` map connects ports such as `reveal` or math `a`/`b`/`c` to
/// other node IDs. `transform` nodes use the `opacity`, `scale`, `rotation`,
/// `offset_x` and `offset_y` ports, falling back to their same-named fields.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GraphNodeConfig {
    /// Unique node ID within the graph.
    pub id: String,
    /// Node type.
    #[serde(rename = "type")]
    pub kind: GraphNodeKind,
    /// Input connections: port name -> source node ID. Effect nodes accept an
    /// optional `reveal` port; `ease` accepts `input`; `math` accepts `a`, `b`
    /// and `c`; `transform` accepts `opacity`, `scale`, `rotation`, `offset_x`
    /// and `offset_y`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, String>,
    /// Ordered state inputs for a `merge` node.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
    /// Value for a `constant` node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// Operation for a `math` node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<MathOp>,
    /// Easing for an `ease` node (default: `ease-in-out-cubic`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub easing: Option<Easing>,
    /// Default opacity for a `transform` node (default: 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    /// Scale for a `zoom` or `transform` node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
    /// Rotation in degrees for a `transform` node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f32>,
    /// Horizontal offset for a `transform` node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_x: Option<f32>,
    /// Vertical offset for a `transform` node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_y: Option<f32>,
    /// Direction for `slide`, `curtain`, `card-wipe` and `burn`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// Rotation amount in degrees for `rotate` (default: 12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub degrees: Option<f32>,
    /// Slide distance for `slide` (default: 1.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance: Option<f32>,
    /// Randomize the starting angle of a circular sweep.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep_random_start: Option<bool>,
    /// Jagged growing radial edge for a circular sweep.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep_random_radius: Option<bool>,
    /// Grow a circular sweep edge sideways from one line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep_sideways: Option<bool>,
    /// Vary outward pacing of sweep wedges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep_vary_pace: Option<bool>,
    /// Number of sweep wedges/bands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep_wedges: Option<u32>,
    /// Sweep seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep_seed: Option<u64>,
    /// Sweep incoming-image blur sigma.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep_blur: Option<f32>,
    /// Break-away columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub break_columns: Option<u32>,
    /// Break-away rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub break_rows: Option<u32>,
    /// Break-away travel distance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub break_distance: Option<f32>,
    /// Break-away rotation in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub break_rotation: Option<f32>,
    /// Break-away seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub break_seed: Option<u64>,
    /// Liquid-streaks stream count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streak_count: Option<u32>,
    /// Liquid-streaks flow angle in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streak_angle: Option<f32>,
    /// Liquid-streaks seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streak_seed: Option<u64>,
    /// Liquid-drops count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drop_count: Option<u32>,
    /// Liquid-drops radius fraction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drop_size: Option<f32>,
    /// Liquid-drops seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drop_seed: Option<u64>,
    /// Liquid-swirl arm count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swirl_count: Option<u32>,
    /// Liquid-swirl turns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swirl_twist: Option<f32>,
    /// Liquid-swirl seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swirl_seed: Option<u64>,
    /// Pixel block width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixel_width: Option<u32>,
    /// Pixel block height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixel_height: Option<u32>,
    /// Curtain incoming-image blur sigma.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curtain_blur: Option<f32>,
    /// Curtain edge softness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curtain_softness: Option<f32>,
    /// Card-wipe columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_columns: Option<u32>,
    /// Card-wipe rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_rows: Option<u32>,
    /// Card-wipe start depth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_depth: Option<f32>,
    /// Card-wipe maximum tilt in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_rotation: Option<f32>,
    /// Card-wipe lateral scatter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_distance: Option<f32>,
    /// Card-wipe seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_seed: Option<u64>,
    /// Burn front raggedness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub burn_raggedness: Option<f32>,
    /// Burn char band width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub burn_char: Option<f32>,
    /// Burn ember width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub burn_embers: Option<f32>,
    /// Burn ember brightness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub burn_glow: Option<f32>,
    /// Burn flame/ember CSS colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub burn_fire_color: Option<String>,
    /// Burn seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub burn_seed: Option<u64>,
    /// Corner-converge start scale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converge_scale: Option<f32>,
    /// Show a centered image in front of the corner copies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converge_center_image: Option<bool>,
    /// Corner-converge center image start scale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converge_center_scale: Option<f32>,
    /// Corner-converge copy travel distance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converge_distance: Option<f32>,
    /// Corner-converge copy rotation in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converge_rotation: Option<f32>,
    /// Corner-converge copy timing stagger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converge_stagger: Option<f32>,
    /// Corner-converge copy/center border width fraction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converge_border: Option<f32>,
    /// Corner-converge border CSS colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converge_border_color: Option<String>,
    /// Corner-converge seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converge_seed: Option<u64>,
}

/// A validated and compiled node graph, ready to evaluate per frame.
#[derive(Debug, Clone)]
pub struct ResolvedNodeGraph {
    pub(crate) output: usize,
    pub(crate) nodes: Vec<CompiledNode>,
    /// Evaluation order as indices into `nodes`.
    pub(crate) order: Vec<usize>,
}

#[derive(Debug, Clone)]
pub(crate) struct CompiledNode {
    pub(crate) id: String,
    pub(crate) kind: CompiledNodeKind,
}

#[derive(Debug, Clone)]
pub(crate) enum CompiledNodeKind {
    Reveal,
    Progress,
    Constant(f64),
    Ease {
        input: usize,
        easing: Easing,
    },
    Math {
        op: MathOp,
        a: usize,
        b: Option<usize>,
        c: Option<usize>,
    },
    Transform {
        opacity: Option<usize>,
        scale: Option<usize>,
        rotation: Option<usize>,
        offset_x: Option<usize>,
        offset_y: Option<usize>,
        defaults: TransformDefaults,
    },
    Effect {
        animation: Box<ResolvedAnimation>,
        reveal: Option<usize>,
    },
    Merge {
        sources: Vec<usize>,
    },
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct TransformDefaults {
    opacity: f64,
    scale: f64,
    rotation: f64,
    offset_x: f64,
    offset_y: f64,
}

/// Values supplied by the animation evaluator to a node graph.
#[derive(Debug, Clone, Copy)]
pub struct GraphContext {
    /// Raw progress through the animation window, 0..1.
    pub progress: f64,
    /// Progress after applying the animation easing.
    pub eased: f64,
    /// Oriented reveal: `eased` for entries/in sub-animations and
    /// `1 - eased` for exits/out sub-animations.
    pub reveal: f64,
    /// Whether this is the entry/first half of the animation.
    pub entry: bool,
}

/// Validate and compile a node graph from a usrcfg.
pub fn compile(
    config: &NodeGraphConfig,
    app: &AppConfig,
    image_duration: f64,
    label: &str,
) -> Result<ResolvedNodeGraph> {
    if config.nodes.is_empty() {
        bail!("{label}: node_graph has no nodes");
    }
    if config.output.trim().is_empty() {
        bail!("{label}: node_graph.output must name a node");
    }

    let mut index_by_id: HashMap<&str, usize> = HashMap::with_capacity(config.nodes.len());
    for (index, node) in config.nodes.iter().enumerate() {
        if node.id.trim().is_empty() {
            bail!("{label}: node_graph node #{} has an empty id", index + 1);
        }
        if index_by_id.insert(node.id.as_str(), index).is_some() {
            bail!("{label}: node_graph has duplicate node id {:?}", node.id);
        }
    }

    let output_index = *index_by_id.get(config.output.as_str()).ok_or_else(|| {
        anyhow::anyhow!(
            "{label}: node_graph.output refers to unknown node {:?}",
            config.output
        )
    })?;
    if !config.nodes[output_index].kind.is_state() {
        bail!(
            "{label}: node_graph.output {:?} is a scalar node; it must be a state-producing node",
            config.output
        );
    }

    let mut compiled = Vec::with_capacity(config.nodes.len());
    for node in &config.nodes {
        let node_label = format!("{label} node {:?}", node.id);
        let lookup = |id: &str| -> Result<usize> {
            index_by_id
                .get(id)
                .copied()
                .ok_or_else(|| anyhow::anyhow!("{node_label}: input refers to unknown node {id:?}"))
        };
        let scalar_port = |port: &str,
                           inputs: &BTreeMap<String, String>|
         -> Result<Option<usize>> {
            inputs
                .get(port)
                .map(|id| {
                    let source = lookup(id)?;
                    if config.nodes[source].kind.is_state() {
                        bail!(
                            "{node_label}: input {port:?} from {:?} is a state node but expects a scalar",
                            config.nodes[source].id
                        );
                    }
                    Ok(source)
                })
                .transpose()
        };
        let required_scalar_port =
            |port: &str, inputs: &BTreeMap<String, String>| -> Result<usize> {
                scalar_port(port, inputs)?.ok_or_else(|| {
                    anyhow::anyhow!("{node_label}: missing required input port {port:?}")
                })
            };

        let kind = match node.kind {
            GraphNodeKind::Reveal => {
                ensure_ports(node, &[], label)?;
                CompiledNodeKind::Reveal
            }
            GraphNodeKind::Progress => {
                ensure_ports(node, &[], label)?;
                CompiledNodeKind::Progress
            }
            GraphNodeKind::Constant => {
                ensure_ports(node, &[], label)?;
                let value = node.value.ok_or_else(|| {
                    anyhow::anyhow!("{node_label}: constant node requires `value`")
                })?;
                if !value.is_finite() {
                    bail!("{node_label}: constant value must be finite");
                }
                CompiledNodeKind::Constant(value)
            }
            GraphNodeKind::Ease => {
                ensure_ports(node, &["input"], label)?;
                let input = required_scalar_port("input", &node.inputs)?;
                CompiledNodeKind::Ease {
                    input,
                    easing: node.easing.unwrap_or_default(),
                }
            }
            GraphNodeKind::Math => {
                let op = node
                    .op
                    .ok_or_else(|| anyhow::anyhow!("{node_label}: math node requires `op`"))?;
                let required = op.ports();
                ensure_ports(node, required, label)?;
                for port in required {
                    if !node.inputs.contains_key(*port) {
                        bail!("{node_label}: missing required input port {port:?}");
                    }
                }
                let a = required_scalar_port("a", &node.inputs)?;
                let b = scalar_port("b", &node.inputs)?;
                let c = scalar_port("c", &node.inputs)?;
                CompiledNodeKind::Math { op, a, b, c }
            }
            GraphNodeKind::Transform => {
                ensure_ports(
                    node,
                    &["opacity", "scale", "rotation", "offset_x", "offset_y"],
                    label,
                )?;
                let defaults = TransformDefaults {
                    opacity: finite_f32(node.opacity.unwrap_or(1.0), &node_label, "opacity")?
                        as f64,
                    scale: finite_f32(node.scale.unwrap_or(1.0), &node_label, "scale")? as f64,
                    rotation: finite_f32(node.rotation.unwrap_or(0.0), &node_label, "rotation")?
                        as f64,
                    offset_x: finite_f32(node.offset_x.unwrap_or(0.0), &node_label, "offset_x")?
                        as f64,
                    offset_y: finite_f32(node.offset_y.unwrap_or(0.0), &node_label, "offset_y")?
                        as f64,
                };
                CompiledNodeKind::Transform {
                    opacity: scalar_port("opacity", &node.inputs)?,
                    scale: scalar_port("scale", &node.inputs)?,
                    rotation: scalar_port("rotation", &node.inputs)?,
                    offset_x: scalar_port("offset_x", &node.inputs)?,
                    offset_y: scalar_port("offset_y", &node.inputs)?,
                    defaults,
                }
            }
            GraphNodeKind::Merge => {
                if !node.inputs.is_empty() {
                    bail!("{node_label}: merge node uses `sources`, not `inputs`");
                }
                if node.sources.is_empty() {
                    bail!("{node_label}: merge node requires at least one source");
                }
                let mut sources = Vec::with_capacity(node.sources.len());
                for source_id in &node.sources {
                    let source = lookup(source_id)?;
                    if !config.nodes[source].kind.is_state() {
                        bail!(
                            "{node_label}: merge source {source_id:?} is not a state-producing node"
                        );
                    }
                    sources.push(source);
                }
                CompiledNodeKind::Merge { sources }
            }
            kind => {
                let effect_kind = kind
                    .effect_kind()
                    .expect("state-producing non-merge nodes are effect nodes");
                ensure_ports(node, &["reveal"], label)?;
                let reveal = scalar_port("reveal", &node.inputs)?;
                let animation_config =
                    node_to_animation_config(node, effect_kind, image_duration, label);
                let animation = resolve_animation(
                    Some(&animation_config),
                    effect_kind,
                    app,
                    image_duration,
                    &node_label,
                )?;
                CompiledNodeKind::Effect {
                    animation: Box::new(animation),
                    reveal,
                }
            }
        };
        compiled.push(CompiledNode {
            id: node.id.clone(),
            kind,
        });
    }

    let order = topological_order(&compiled, label)?;
    Ok(ResolvedNodeGraph {
        output: output_index,
        nodes: compiled,
        order,
    })
}

fn finite_f32(value: f32, label: &str, field: &str) -> Result<f32> {
    if !value.is_finite() {
        bail!("{label}: {field} must be a finite number");
    }
    Ok(value)
}

fn ensure_ports(node: &GraphNodeConfig, allowed: &[&str], label: &str) -> Result<()> {
    for port in node.inputs.keys() {
        if !allowed.contains(&port.as_str()) {
            bail!(
                "{label} node {:?}: unknown input port {port:?} for type {:?}",
                node.id,
                node.kind
            );
        }
    }
    Ok(())
}

fn topological_order(compiled: &[CompiledNode], label: &str) -> Result<Vec<usize>> {
    let count = compiled.len();
    let mut indegree = vec![0usize; count];
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (index, node) in compiled.iter().enumerate() {
        let dependencies: Vec<usize> = match &node.kind {
            CompiledNodeKind::Reveal
            | CompiledNodeKind::Progress
            | CompiledNodeKind::Constant(_) => Vec::new(),
            CompiledNodeKind::Ease { input, .. } => vec![*input],
            CompiledNodeKind::Math { a, b, c, .. } => {
                [Some(*a), *b, *c].into_iter().flatten().collect()
            }
            CompiledNodeKind::Transform {
                opacity,
                scale,
                rotation,
                offset_x,
                offset_y,
                ..
            } => [*opacity, *scale, *rotation, *offset_x, *offset_y]
                .into_iter()
                .flatten()
                .collect(),
            CompiledNodeKind::Effect { reveal, .. } => reveal.iter().copied().collect(),
            CompiledNodeKind::Merge { sources } => sources.clone(),
        };
        indegree[index] = dependencies.len();
        for dep in dependencies {
            dependents[dep].push(index);
        }
    }

    let mut queue: VecDeque<usize> = (0..count).filter(|index| indegree[*index] == 0).collect();
    let mut order = Vec::with_capacity(count);
    while let Some(index) = queue.pop_front() {
        order.push(index);
        for &dependent in &dependents[index] {
            indegree[dependent] -= 1;
            if indegree[dependent] == 0 {
                queue.push_back(dependent);
            }
        }
    }
    if order.len() != count {
        let cycle_node = compiled
            .iter()
            .enumerate()
            .find(|(index, _)| indegree[*index] > 0)
            .map(|(_, node)| node.id.as_str())
            .unwrap_or("?");
        bail!("{label}: node_graph contains a cycle involving node {cycle_node:?}");
    }
    Ok(order)
}

fn node_to_animation_config(
    node: &GraphNodeConfig,
    kind: AnimationKind,
    _image_duration: f64,
    label: &str,
) -> AnimationConfig {
    let seed = crate::config::derived_seed(label);
    AnimationConfig {
        kind: Some(kind),
        // Inner effect nodes reuse the outer graph's timing; a zero duration
        // avoids duration-clamp warnings while resolving their parameters.
        duration: Some(0.0),
        easing: None,
        direction: node.direction,
        scale: node.scale,
        degrees: node.degrees,
        distance: node.distance,
        sweep_random_start: node.sweep_random_start,
        sweep_random_radius: node.sweep_random_radius,
        sweep_sideways: node.sweep_sideways,
        sweep_vary_pace: node.sweep_vary_pace,
        sweep_wedges: node.sweep_wedges,
        sweep_seed: node.sweep_seed.or(Some(seed)),
        sweep_blur: node.sweep_blur,
        break_columns: node.break_columns,
        break_rows: node.break_rows,
        break_distance: node.break_distance,
        break_rotation: node.break_rotation,
        break_seed: node.break_seed.or(Some(seed)),
        streak_count: node.streak_count,
        streak_angle: node.streak_angle,
        streak_seed: node.streak_seed.or(Some(seed)),
        drop_count: node.drop_count,
        drop_size: node.drop_size,
        drop_seed: node.drop_seed.or(Some(seed)),
        swirl_count: node.swirl_count,
        swirl_twist: node.swirl_twist,
        swirl_seed: node.swirl_seed.or(Some(seed)),
        pixel_width: node.pixel_width,
        pixel_height: node.pixel_height,
        curtain_blur: node.curtain_blur,
        curtain_softness: node.curtain_softness,
        card_columns: node.card_columns,
        card_rows: node.card_rows,
        card_depth: node.card_depth,
        card_rotation: node.card_rotation,
        card_distance: node.card_distance,
        card_seed: node.card_seed.or(Some(seed)),
        burn_raggedness: node.burn_raggedness,
        burn_char: node.burn_char,
        burn_embers: node.burn_embers,
        burn_glow: node.burn_glow,
        burn_fire_color: node.burn_fire_color.clone(),
        burn_seed: node.burn_seed.or(Some(seed)),
        converge_scale: node.converge_scale,
        converge_center_image: node.converge_center_image,
        converge_center_scale: node.converge_center_scale,
        converge_distance: node.converge_distance,
        converge_rotation: node.converge_rotation,
        converge_stagger: node.converge_stagger,
        converge_border: node.converge_border,
        converge_border_color: node.converge_border_color.clone(),
        converge_seed: node.converge_seed.or(Some(seed)),
        ..AnimationConfig::default()
    }
}

/// Evaluate a compiled graph for one frame. Validation guarantees the output
/// node produces an animation state.
pub fn evaluate(graph: &ResolvedNodeGraph, context: GraphContext) -> AnimationState {
    let mut scalars: Vec<Option<f64>> = vec![None; graph.nodes.len()];
    let mut states: Vec<Option<AnimationState>> = vec![None; graph.nodes.len()];
    for &index in &graph.order {
        let node = &graph.nodes[index];
        match &node.kind {
            CompiledNodeKind::Reveal => scalars[index] = Some(context.reveal),
            CompiledNodeKind::Progress => scalars[index] = Some(context.progress),
            CompiledNodeKind::Constant(value) => scalars[index] = Some(*value),
            CompiledNodeKind::Ease { input, easing } => {
                let value = scalar_at(&scalars, *input);
                scalars[index] = Some(easing_function(*easing)(value as f32) as f64);
            }
            CompiledNodeKind::Math { op, a, b, c } => {
                let a = scalar_at(&scalars, *a);
                let b = b.map(|index| scalar_at(&scalars, index));
                let c = c.map(|index| scalar_at(&scalars, index));
                scalars[index] = Some(evaluate_math(*op, a, b, c));
            }
            CompiledNodeKind::Transform {
                opacity,
                scale,
                rotation,
                offset_x,
                offset_y,
                defaults,
            } => {
                let scalar = |port: Option<usize>, default: f64| {
                    port.map(|index| scalar_at(&scalars, index))
                        .unwrap_or(default)
                };
                states[index] = Some(AnimationState {
                    opacity: scalar(*opacity, defaults.opacity),
                    scale: scalar(*scale, defaults.scale),
                    rotation_deg: scalar(*rotation, defaults.rotation),
                    offset_x: scalar(*offset_x, defaults.offset_x),
                    offset_y: scalar(*offset_y, defaults.offset_y),
                    ..AnimationState::default()
                });
            }
            CompiledNodeKind::Effect { animation, reveal } => {
                let reveal = reveal
                    .map(|index| scalar_at(&scalars, index))
                    .unwrap_or(context.reveal);
                let mut state = AnimationState::default();
                apply_reveal(&mut state, animation, reveal, context.entry);
                states[index] = Some(state);
            }
            CompiledNodeKind::Merge { sources } => {
                let mut state = AnimationState::default();
                for &source in sources {
                    if let Some(contribution) = states[source] {
                        merge_state(&mut state, &contribution);
                    }
                }
                states[index] = Some(state);
            }
        }
    }

    states[graph.output].unwrap_or_default()
}

fn scalar_at(scalars: &[Option<f64>], index: usize) -> f64 {
    scalars[index].unwrap_or(0.0)
}

fn evaluate_math(op: MathOp, a: f64, b: Option<f64>, c: Option<f64>) -> f64 {
    let b = b.unwrap_or(0.0);
    let c = c.unwrap_or(0.0);
    match op {
        MathOp::Add => a + b,
        MathOp::Subtract => a - b,
        MathOp::Multiply => a * b,
        MathOp::Divide => a / b,
        MathOp::Min => a.min(b),
        MathOp::Max => a.max(b),
        MathOp::Power => a.powf(b),
        MathOp::Abs => a.abs(),
        MathOp::Sin => a.sin(),
        MathOp::Cos => a.cos(),
        MathOp::Tan => a.tan(),
        MathOp::Sqrt => a.sqrt(),
        MathOp::Floor => a.floor(),
        MathOp::Ceil => a.ceil(),
        MathOp::Round => a.round(),
        MathOp::Fract => a.fract(),
        MathOp::Negate => -a,
        MathOp::Clamp => a.clamp(b, c),
        MathOp::Mix => a + (b - a) * c,
        MathOp::Smoothstep => {
            if (b - a).abs() <= f64::EPSILON {
                0.0
            } else {
                let t = ((c - a) / (b - a)).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            }
        }
    }
}

/// Build a node graph preset that reproduces a built-in animation kind with
/// the same default parameters.
///
/// Returns `None` for [`AnimationKind::NodeGraph`], which has no native
/// counterpart. [`AnimationKind::None`] returns an identity graph.
pub fn builtin_preset(kind: AnimationKind) -> Option<NodeGraphConfig> {
    let mut inputs = BTreeMap::new();
    match kind {
        AnimationKind::NodeGraph => return None,
        AnimationKind::None => {
            return Some(NodeGraphConfig {
                output: "effect".to_owned(),
                nodes: vec![GraphNodeConfig {
                    id: "effect".to_owned(),
                    kind: GraphNodeKind::Transform,
                    inputs: BTreeMap::new(),
                    sources: Vec::new(),
                    value: None,
                    op: None,
                    easing: None,
                    opacity: Some(1.0),
                    scale: Some(1.0),
                    rotation: Some(0.0),
                    offset_x: Some(0.0),
                    offset_y: Some(0.0),
                    direction: None,
                    degrees: None,
                    distance: None,
                    sweep_random_start: None,
                    sweep_random_radius: None,
                    sweep_sideways: None,
                    sweep_vary_pace: None,
                    sweep_wedges: None,
                    sweep_seed: None,
                    sweep_blur: None,
                    break_columns: None,
                    break_rows: None,
                    break_distance: None,
                    break_rotation: None,
                    break_seed: None,
                    streak_count: None,
                    streak_angle: None,
                    streak_seed: None,
                    drop_count: None,
                    drop_size: None,
                    drop_seed: None,
                    swirl_count: None,
                    swirl_twist: None,
                    swirl_seed: None,
                    pixel_width: None,
                    pixel_height: None,
                    curtain_blur: None,
                    curtain_softness: None,
                    card_columns: None,
                    card_rows: None,
                    card_depth: None,
                    card_rotation: None,
                    card_distance: None,
                    card_seed: None,
                    burn_raggedness: None,
                    burn_char: None,
                    burn_embers: None,
                    burn_glow: None,
                    burn_fire_color: None,
                    burn_seed: None,
                    converge_scale: None,
                    converge_center_image: None,
                    converge_center_scale: None,
                    converge_distance: None,
                    converge_rotation: None,
                    converge_stagger: None,
                    converge_border: None,
                    converge_border_color: None,
                    converge_seed: None,
                }],
            });
        }
        _ => {}
    }

    let node_kind = match kind {
        AnimationKind::Fade => GraphNodeKind::Fade,
        AnimationKind::Slide => GraphNodeKind::Slide,
        AnimationKind::ZoomIn | AnimationKind::ZoomOut => GraphNodeKind::Zoom,
        AnimationKind::Rotate => GraphNodeKind::Rotate,
        AnimationKind::CircularSweep => GraphNodeKind::CircularSweep,
        AnimationKind::BreakAway => GraphNodeKind::BreakAway,
        AnimationKind::LiquidStreaks => GraphNodeKind::LiquidStreaks,
        AnimationKind::LiquidDrops => GraphNodeKind::LiquidDrops,
        AnimationKind::LiquidSwirl => GraphNodeKind::LiquidSwirl,
        AnimationKind::Pixel => GraphNodeKind::Pixel,
        AnimationKind::Curtain => GraphNodeKind::Curtain,
        AnimationKind::CardWipe => GraphNodeKind::CardWipe,
        AnimationKind::Burn => GraphNodeKind::Burn,
        AnimationKind::CornerConverge => GraphNodeKind::CornerConverge,
        AnimationKind::None | AnimationKind::NodeGraph => unreachable!(),
    };
    inputs.insert("reveal".to_owned(), "reveal".to_owned());
    let effect = GraphNodeConfig {
        id: "effect".to_owned(),
        kind: node_kind,
        inputs,
        sources: Vec::new(),
        value: None,
        op: None,
        easing: None,
        opacity: None,
        scale: (kind == AnimationKind::ZoomOut).then_some(1.35),
        rotation: None,
        offset_x: None,
        offset_y: None,
        direction: None,
        degrees: None,
        distance: None,
        sweep_random_start: None,
        sweep_random_radius: None,
        sweep_sideways: None,
        sweep_vary_pace: None,
        sweep_wedges: None,
        sweep_seed: None,
        sweep_blur: None,
        break_columns: None,
        break_rows: None,
        break_distance: None,
        break_rotation: None,
        break_seed: None,
        streak_count: None,
        streak_angle: None,
        streak_seed: None,
        drop_count: None,
        drop_size: None,
        drop_seed: None,
        swirl_count: None,
        swirl_twist: None,
        swirl_seed: None,
        pixel_width: None,
        pixel_height: None,
        curtain_blur: None,
        curtain_softness: None,
        card_columns: None,
        card_rows: None,
        card_depth: None,
        card_rotation: None,
        card_distance: None,
        card_seed: None,
        burn_raggedness: None,
        burn_char: None,
        burn_embers: None,
        burn_glow: None,
        burn_fire_color: None,
        burn_seed: None,
        converge_scale: None,
        converge_center_image: None,
        converge_center_scale: None,
        converge_distance: None,
        converge_rotation: None,
        converge_stagger: None,
        converge_border: None,
        converge_border_color: None,
        converge_seed: None,
    };
    Some(NodeGraphConfig {
        output: "effect".to_owned(),
        nodes: vec![
            GraphNodeConfig {
                id: "reveal".to_owned(),
                kind: GraphNodeKind::Reveal,
                inputs: BTreeMap::new(),
                sources: Vec::new(),
                value: None,
                op: None,
                easing: None,
                opacity: None,
                scale: None,
                rotation: None,
                offset_x: None,
                offset_y: None,
                direction: None,
                degrees: None,
                distance: None,
                sweep_random_start: None,
                sweep_random_radius: None,
                sweep_sideways: None,
                sweep_vary_pace: None,
                sweep_wedges: None,
                sweep_seed: None,
                sweep_blur: None,
                break_columns: None,
                break_rows: None,
                break_distance: None,
                break_rotation: None,
                break_seed: None,
                streak_count: None,
                streak_angle: None,
                streak_seed: None,
                drop_count: None,
                drop_size: None,
                drop_seed: None,
                swirl_count: None,
                swirl_twist: None,
                swirl_seed: None,
                pixel_width: None,
                pixel_height: None,
                curtain_blur: None,
                curtain_softness: None,
                card_columns: None,
                card_rows: None,
                card_depth: None,
                card_rotation: None,
                card_distance: None,
                card_seed: None,
                burn_raggedness: None,
                burn_char: None,
                burn_embers: None,
                burn_glow: None,
                burn_fire_color: None,
                burn_seed: None,
                converge_scale: None,
                converge_center_image: None,
                converge_center_scale: None,
                converge_distance: None,
                converge_rotation: None,
                converge_stagger: None,
                converge_border: None,
                converge_border_color: None,
                converge_seed: None,
            },
            effect,
        ],
    })
}

impl GraphNodeConfig {
    /// Helper used by builtin presets and tests to construct a node with only
    /// its ID and kind set.
    pub fn simple(id: impl Into<String>, kind: GraphNodeKind) -> Self {
        Self {
            id: id.into(),
            kind,
            inputs: BTreeMap::new(),
            sources: Vec::new(),
            value: None,
            op: None,
            easing: None,
            opacity: None,
            scale: None,
            rotation: None,
            offset_x: None,
            offset_y: None,
            direction: None,
            degrees: None,
            distance: None,
            sweep_random_start: None,
            sweep_random_radius: None,
            sweep_sideways: None,
            sweep_vary_pace: None,
            sweep_wedges: None,
            sweep_seed: None,
            sweep_blur: None,
            break_columns: None,
            break_rows: None,
            break_distance: None,
            break_rotation: None,
            break_seed: None,
            streak_count: None,
            streak_angle: None,
            streak_seed: None,
            drop_count: None,
            drop_size: None,
            drop_seed: None,
            swirl_count: None,
            swirl_twist: None,
            swirl_seed: None,
            pixel_width: None,
            pixel_height: None,
            curtain_blur: None,
            curtain_softness: None,
            card_columns: None,
            card_rows: None,
            card_depth: None,
            card_rotation: None,
            card_distance: None,
            card_seed: None,
            burn_raggedness: None,
            burn_char: None,
            burn_embers: None,
            burn_glow: None,
            burn_fire_color: None,
            burn_seed: None,
            converge_scale: None,
            converge_center_image: None,
            converge_center_scale: None,
            converge_distance: None,
            converge_rotation: None,
            converge_stagger: None,
            converge_border: None,
            converge_border_color: None,
            converge_seed: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::evaluate as evaluate_animation;
    use crate::config::{ResolvedSubAnimation, SubAnimationMode, UserConfig};

    const ALL_KINDS: [AnimationKind; 16] = [
        AnimationKind::None,
        AnimationKind::Fade,
        AnimationKind::Slide,
        AnimationKind::ZoomIn,
        AnimationKind::ZoomOut,
        AnimationKind::Rotate,
        AnimationKind::CircularSweep,
        AnimationKind::BreakAway,
        AnimationKind::LiquidStreaks,
        AnimationKind::LiquidDrops,
        AnimationKind::LiquidSwirl,
        AnimationKind::Pixel,
        AnimationKind::Curtain,
        AnimationKind::CardWipe,
        AnimationKind::Burn,
        AnimationKind::CornerConverge,
    ];

    fn distinctive_config(kind: AnimationKind, duration: f64) -> AnimationConfig {
        AnimationConfig {
            kind: Some(kind),
            duration: Some(duration),
            easing: Some(Easing::EaseInOutCubic),
            direction: Some(Direction::Right),
            scale: Some(0.55),
            degrees: Some(33.0),
            distance: Some(0.8),
            sweep_random_start: Some(false),
            sweep_random_radius: Some(true),
            sweep_sideways: Some(false),
            sweep_vary_pace: Some(true),
            sweep_wedges: Some(5),
            sweep_seed: Some(101),
            sweep_blur: Some(7.0),
            break_columns: Some(2),
            break_rows: Some(3),
            break_distance: Some(0.7),
            break_rotation: Some(25.0),
            break_seed: Some(102),
            streak_count: Some(5),
            streak_angle: Some(22.0),
            streak_seed: Some(103),
            drop_count: Some(6),
            drop_size: Some(0.25),
            drop_seed: Some(104),
            swirl_count: Some(3),
            swirl_twist: Some(-2.0),
            swirl_seed: Some(105),
            pixel_width: Some(7),
            pixel_height: Some(9),
            curtain_blur: Some(5.0),
            curtain_softness: Some(0.2),
            card_columns: Some(3),
            card_rows: Some(4),
            card_depth: Some(1.2),
            card_rotation: Some(30.0),
            card_distance: Some(0.3),
            card_seed: Some(106),
            burn_raggedness: Some(0.12),
            burn_char: Some(0.15),
            burn_embers: Some(0.04),
            burn_glow: Some(1.3),
            burn_fire_color: Some("#3366ff".to_owned()),
            burn_seed: Some(107),
            converge_scale: Some(0.6),
            converge_center_image: Some(true),
            converge_center_scale: Some(0.3),
            converge_distance: Some(1.2),
            converge_rotation: Some(25.0),
            converge_stagger: Some(0.2),
            converge_border: Some(0.05),
            converge_border_color: Some("#00ff00".to_owned()),
            converge_seed: Some(108),
            node_graph: None,
        }
    }

    fn graph_for_kind(kind: AnimationKind, params: &AnimationConfig) -> NodeGraphConfig {
        let mut graph = builtin_preset(kind).expect("all kinds have a graph preset");
        if kind == AnimationKind::None {
            return graph;
        }
        let node = graph
            .nodes
            .iter_mut()
            .find(|node| node.id == "effect")
            .unwrap();
        node.direction = params.direction;
        node.scale = params.scale;
        node.degrees = params.degrees;
        node.distance = params.distance;
        node.sweep_random_start = params.sweep_random_start;
        node.sweep_random_radius = params.sweep_random_radius;
        node.sweep_sideways = params.sweep_sideways;
        node.sweep_vary_pace = params.sweep_vary_pace;
        node.sweep_wedges = params.sweep_wedges;
        node.sweep_seed = params.sweep_seed;
        node.sweep_blur = params.sweep_blur;
        node.break_columns = params.break_columns;
        node.break_rows = params.break_rows;
        node.break_distance = params.break_distance;
        node.break_rotation = params.break_rotation;
        node.break_seed = params.break_seed;
        node.streak_count = params.streak_count;
        node.streak_angle = params.streak_angle;
        node.streak_seed = params.streak_seed;
        node.drop_count = params.drop_count;
        node.drop_size = params.drop_size;
        node.drop_seed = params.drop_seed;
        node.swirl_count = params.swirl_count;
        node.swirl_twist = params.swirl_twist;
        node.swirl_seed = params.swirl_seed;
        node.pixel_width = params.pixel_width;
        node.pixel_height = params.pixel_height;
        node.curtain_blur = params.curtain_blur;
        node.curtain_softness = params.curtain_softness;
        node.card_columns = params.card_columns;
        node.card_rows = params.card_rows;
        node.card_depth = params.card_depth;
        node.card_rotation = params.card_rotation;
        node.card_distance = params.card_distance;
        node.card_seed = params.card_seed;
        node.burn_raggedness = params.burn_raggedness;
        node.burn_char = params.burn_char;
        node.burn_embers = params.burn_embers;
        node.burn_glow = params.burn_glow;
        node.burn_fire_color = params.burn_fire_color.clone();
        node.burn_seed = params.burn_seed;
        node.converge_scale = params.converge_scale;
        node.converge_center_image = params.converge_center_image;
        node.converge_center_scale = params.converge_center_scale;
        node.converge_distance = params.converge_distance;
        node.converge_rotation = params.converge_rotation;
        node.converge_stagger = params.converge_stagger;
        node.converge_border = params.converge_border;
        node.converge_border_color = params.converge_border_color.clone();
        node.converge_seed = params.converge_seed;
        graph
    }

    fn graph_animation_config(
        graph: NodeGraphConfig,
        duration: f64,
        easing: Easing,
    ) -> AnimationConfig {
        AnimationConfig {
            kind: Some(AnimationKind::NodeGraph),
            duration: Some(duration),
            easing: Some(easing),
            node_graph: Some(graph),
            ..AnimationConfig::default()
        }
    }

    #[test]
    fn graph_presets_reimplement_every_builtin_transition() {
        let app = AppConfig::default();
        for kind in ALL_KINDS {
            let native_config = distinctive_config(kind, 2.0);
            let native = resolve_animation(Some(&native_config), kind, &app, 4.0, "test")
                .unwrap_or_else(|error| panic!("native {kind:?}: {error:#}"));

            let graph_config = graph_for_kind(kind, &native_config);
            let graph_cfg = graph_animation_config(graph_config, 2.0, Easing::EaseInOutCubic);
            let graph = resolve_animation(
                Some(&graph_cfg),
                AnimationKind::NodeGraph,
                &app,
                4.0,
                "test",
            )
            .unwrap_or_else(|error| panic!("graph {kind:?}: {error:#}"));

            let none_config = AnimationConfig {
                kind: Some(AnimationKind::None),
                duration: Some(0.0),
                ..AnimationConfig::default()
            };
            let none =
                resolve_animation(Some(&none_config), AnimationKind::None, &app, 4.0, "none")
                    .unwrap();

            let times = [0.0, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 2.5, 3.0];
            for t in times {
                let native_state = evaluate_animation(&native, &none, &[], t, 3.0);
                let graph_state = evaluate_animation(&graph, &none, &[], t, 3.0);
                assert_eq!(native_state, graph_state, "{kind:?} entry at t={t} differs");

                let native_exit = evaluate_animation(&none, &native, &[], t, 3.0);
                let graph_exit = evaluate_animation(&none, &graph, &[], t, 3.0);
                assert_eq!(native_exit, graph_exit, "{kind:?} exit at t={t} differs");
            }

            for mode in [
                SubAnimationMode::In,
                SubAnimationMode::Out,
                SubAnimationMode::Pulse,
            ] {
                let native_sub = [ResolvedSubAnimation {
                    start: 0.5,
                    mode,
                    animation: resolve_animation(Some(&native_config), kind, &app, 4.0, "test")
                        .unwrap(),
                }];
                let graph_sub_config = graph_animation_config(
                    graph_for_kind(kind, &native_config),
                    2.0,
                    Easing::EaseInOutCubic,
                );
                let graph_sub = [ResolvedSubAnimation {
                    start: 0.5,
                    mode,
                    animation: resolve_animation(
                        Some(&graph_sub_config),
                        AnimationKind::NodeGraph,
                        &app,
                        4.0,
                        "test",
                    )
                    .unwrap(),
                }];
                for t in [0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0] {
                    assert_eq!(
                        evaluate_animation(&none, &none, &native_sub, t, 3.0),
                        evaluate_animation(&none, &none, &graph_sub, t, 3.0),
                        "{kind:?} sub-animation {mode:?} at t={t} differs"
                    );
                }
            }
        }
    }

    #[test]
    fn builtin_presets_resolve_with_defaults() {
        let app = AppConfig::default();
        assert!(builtin_preset(AnimationKind::NodeGraph).is_none());
        for kind in ALL_KINDS {
            let graph = builtin_preset(kind).unwrap();
            let config = graph_animation_config(graph, 1.0, Easing::EaseInOutCubic);
            resolve_animation(
                Some(&config),
                AnimationKind::NodeGraph,
                &app,
                2.0,
                &format!("{kind:?}"),
            )
            .unwrap_or_else(|error| panic!("{kind:?}: {error:#}"));
        }
    }

    #[test]
    fn node_graph_parses_from_usrcfg_toml() {
        let usrcfg: UserConfig = toml::from_str(
            r#"
[[images]]
path = "a.png"
duration = 2.0

[images.entry]
type = "node-graph"
duration = 1.0
graph = { output = "result", nodes = [
  { id = "reveal", type = "reveal" },
  { id = "slide", type = "slide", direction = "left", inputs = { reveal = "reveal" } },
  { id = "fade", type = "fade", inputs = { reveal = "reveal" } },
  { id = "result", type = "merge", sources = ["slide", "fade"] },
] }
"#,
        )
        .unwrap();
        let entry = usrcfg.images[0].entry.as_ref().unwrap();
        assert_eq!(entry.kind, Some(AnimationKind::NodeGraph));
        let graph = entry.node_graph.as_ref().unwrap();
        assert_eq!(graph.output, "result");
        assert_eq!(graph.nodes.len(), 4);
        let app = AppConfig::default();
        let compiled = compile(graph, &app, 2.0, "test").unwrap();
        assert_eq!(compiled.nodes.len(), 4);
    }

    fn scalar_source(id: &str, kind: GraphNodeKind, value: Option<f64>) -> GraphNodeConfig {
        let mut node = GraphNodeConfig::simple(id, kind);
        node.value = value;
        node
    }

    #[test]
    fn custom_math_transform_graph_composes_new_transition() {
        let app = AppConfig::default();
        let mut graph = NodeGraphConfig {
            output: "result".to_owned(),
            nodes: Vec::new(),
        };
        // Custom motion: opacity follows reveal, scale interpolates 0.5 -> 1.0
        // using an eased raw progress, and offset_x wiggles with sin(progress*2pi).
        graph
            .nodes
            .push(scalar_source("reveal", GraphNodeKind::Reveal, None));
        graph
            .nodes
            .push(scalar_source("progress", GraphNodeKind::Progress, None));
        graph
            .nodes
            .push(scalar_source("half", GraphNodeKind::Constant, Some(0.5)));
        graph
            .nodes
            .push(scalar_source("one", GraphNodeKind::Constant, Some(1.0)));
        graph
            .nodes
            .push(scalar_source("amp", GraphNodeKind::Constant, Some(0.15)));
        graph.nodes.push(scalar_source(
            "tau",
            GraphNodeKind::Constant,
            Some(std::f64::consts::TAU),
        ));

        let mut eased = GraphNodeConfig::simple("eased", GraphNodeKind::Ease);
        eased.easing = Some(Easing::EaseInQuad);
        eased
            .inputs
            .insert("input".to_owned(), "progress".to_owned());
        graph.nodes.push(eased);

        let mut scale = GraphNodeConfig::simple("scale", GraphNodeKind::Math);
        scale.op = Some(MathOp::Mix);
        scale.inputs.extend([
            ("a".to_owned(), "half".to_owned()),
            ("b".to_owned(), "one".to_owned()),
            ("c".to_owned(), "eased".to_owned()),
        ]);
        graph.nodes.push(scale);

        let mut phase = GraphNodeConfig::simple("phase", GraphNodeKind::Math);
        phase.op = Some(MathOp::Multiply);
        phase.inputs.extend([
            ("a".to_owned(), "progress".to_owned()),
            ("b".to_owned(), "tau".to_owned()),
        ]);
        graph.nodes.push(phase);

        let mut wave = GraphNodeConfig::simple("wave", GraphNodeKind::Math);
        wave.op = Some(MathOp::Sin);
        wave.inputs.insert("a".to_owned(), "phase".to_owned());
        graph.nodes.push(wave);

        let mut offset = GraphNodeConfig::simple("offset", GraphNodeKind::Math);
        offset.op = Some(MathOp::Multiply);
        offset.inputs.extend([
            ("a".to_owned(), "wave".to_owned()),
            ("b".to_owned(), "amp".to_owned()),
        ]);
        graph.nodes.push(offset);

        let mut result = GraphNodeConfig::simple("result", GraphNodeKind::Transform);
        result.rotation = Some(10.0);
        result.inputs.extend([
            ("opacity".to_owned(), "reveal".to_owned()),
            ("scale".to_owned(), "scale".to_owned()),
            ("offset_x".to_owned(), "offset".to_owned()),
        ]);
        graph.nodes.push(result);

        let compiled = compile(&graph, &app, 2.0, "custom").unwrap();
        let mid = evaluate(
            &compiled,
            GraphContext {
                progress: 0.5,
                eased: 0.25,
                reveal: 0.5,
                entry: true,
            },
        );
        assert!((mid.opacity - 0.5).abs() < 1e-12);
        assert!((mid.scale - 0.625).abs() < 1e-12);
        assert!((mid.rotation_deg - 10.0).abs() < 1e-12);
        assert!(mid.offset_x.abs() < 1e-12);
        assert_eq!(mid.offset_y, 0.0);

        let quarter = evaluate(
            &compiled,
            GraphContext {
                progress: 0.25,
                eased: (0.25f64).powi(2),
                reveal: 0.0625,
                entry: true,
            },
        );
        assert!((quarter.scale - (0.5 + 0.5 * 0.0625)).abs() < 1e-12);
        assert!((quarter.offset_x - 0.15).abs() < 1e-12);
    }

    #[test]
    fn merge_combines_transforms_and_keeps_least_visible_mask() {
        let app = AppConfig::default();
        let mut graph = NodeGraphConfig {
            output: "result".to_owned(),
            nodes: Vec::new(),
        };
        graph
            .nodes
            .push(scalar_source("reveal", GraphNodeKind::Reveal, None));
        graph
            .nodes
            .push(scalar_source("sixty", GraphNodeKind::Constant, Some(0.6)));
        graph
            .nodes
            .push(scalar_source("twenty", GraphNodeKind::Constant, Some(0.2)));

        let mut slide = GraphNodeConfig::simple("slide", GraphNodeKind::Slide);
        slide.direction = Some(Direction::Left);
        slide
            .inputs
            .insert("reveal".to_owned(), "reveal".to_owned());
        graph.nodes.push(slide);

        let mut fade = GraphNodeConfig::simple("fade", GraphNodeKind::Fade);
        fade.inputs.insert("reveal".to_owned(), "reveal".to_owned());
        graph.nodes.push(fade);

        let mut pixel_a = GraphNodeConfig::simple("pixel_a", GraphNodeKind::Pixel);
        pixel_a.pixel_width = Some(3);
        pixel_a.pixel_height = Some(4);
        pixel_a
            .inputs
            .insert("reveal".to_owned(), "sixty".to_owned());
        graph.nodes.push(pixel_a);

        let mut pixel_b = GraphNodeConfig::simple("pixel_b", GraphNodeKind::Pixel);
        pixel_b.pixel_width = Some(7);
        pixel_b.pixel_height = Some(9);
        pixel_b
            .inputs
            .insert("reveal".to_owned(), "twenty".to_owned());
        graph.nodes.push(pixel_b);

        let mut merge = GraphNodeConfig::simple("result", GraphNodeKind::Merge);
        merge.sources = vec![
            "slide".to_owned(),
            "fade".to_owned(),
            "pixel_a".to_owned(),
            "pixel_b".to_owned(),
        ];
        graph.nodes.push(merge);

        let compiled = compile(&graph, &app, 2.0, "merge").unwrap();
        let state = evaluate(
            &compiled,
            GraphContext {
                progress: 0.5,
                eased: 0.5,
                reveal: 0.5,
                entry: true,
            },
        );
        assert!((state.opacity - 0.5).abs() < 1e-12);
        assert!((state.offset_x + 0.5).abs() < 1e-12);
        assert!((state.pixel - 0.2).abs() < 1e-12);
        assert_eq!(state.pixel_width, 7);
        assert_eq!(state.pixel_height, 9);
    }

    #[test]
    fn invalid_graphs_are_rejected_with_clear_errors() {
        let app = AppConfig::default();
        let base = || NodeGraphConfig {
            output: "out".to_owned(),
            nodes: vec![GraphNodeConfig::simple("out", GraphNodeKind::Fade)],
        };

        let compiled = compile(&base(), &app, 2.0, "valid").unwrap();
        assert_eq!(compiled.nodes.len(), 1);

        let mut duplicate = base();
        duplicate
            .nodes
            .push(GraphNodeConfig::simple("out", GraphNodeKind::Reveal));
        let error = compile(&duplicate, &app, 2.0, "dup")
            .unwrap_err()
            .to_string();
        assert!(error.contains("duplicate node id"), "{error}");

        let mut unknown_input = base();
        unknown_input.nodes[0]
            .inputs
            .insert("reveal".to_owned(), "missing".to_owned());
        let error = compile(&unknown_input, &app, 2.0, "unknown")
            .unwrap_err()
            .to_string();
        assert!(error.contains("unknown node"), "{error}");

        let mut wrong_type = base();
        wrong_type.nodes[0]
            .inputs
            .insert("reveal".to_owned(), "out".to_owned());
        let error = compile(&wrong_type, &app, 2.0, "type")
            .unwrap_err()
            .to_string();
        assert!(error.contains("state node"), "{error}");

        let mut scalar_output = base();
        scalar_output.output = "p".to_owned();
        scalar_output
            .nodes
            .push(scalar_source("p", GraphNodeKind::Reveal, None));
        let error = compile(&scalar_output, &app, 2.0, "scalar-out")
            .unwrap_err()
            .to_string();
        assert!(error.contains("scalar node"), "{error}");

        let mut missing_output = base();
        missing_output.output = "nope".to_owned();
        let error = compile(&missing_output, &app, 2.0, "missing-out")
            .unwrap_err()
            .to_string();
        assert!(error.contains("unknown node"), "{error}");

        let cycle = NodeGraphConfig {
            output: "out".to_owned(),
            nodes: vec![
                {
                    let mut node = GraphNodeConfig::simple("a", GraphNodeKind::Math);
                    node.op = Some(MathOp::Add);
                    node.inputs.extend([
                        ("a".to_owned(), "b".to_owned()),
                        ("b".to_owned(), "a".to_owned()),
                    ]);
                    node
                },
                {
                    let mut node = GraphNodeConfig::simple("out", GraphNodeKind::Transform);
                    node.inputs.insert("opacity".to_owned(), "a".to_owned());
                    node
                },
            ],
        };
        let error = compile(&cycle, &app, 2.0, "cycle").unwrap_err().to_string();
        assert!(error.contains("cycle"), "{error}");

        let mut bad_port = base();
        bad_port.nodes[0]
            .inputs
            .insert("nope".to_owned(), "out".to_owned());
        let error = compile(&bad_port, &app, 2.0, "port")
            .unwrap_err()
            .to_string();
        assert!(error.contains("unknown input port"), "{error}");

        let mut missing_math_operand = NodeGraphConfig {
            output: "out".to_owned(),
            nodes: vec![
                {
                    let mut node = GraphNodeConfig::simple("a", GraphNodeKind::Math);
                    node.op = Some(MathOp::Add);
                    node.inputs.insert("a".to_owned(), "p".to_owned());
                    node
                },
                scalar_source("p", GraphNodeKind::Reveal, None),
                {
                    let mut node = GraphNodeConfig::simple("out", GraphNodeKind::Transform);
                    node.inputs.insert("opacity".to_owned(), "a".to_owned());
                    node
                },
            ],
        };
        let error = compile(&missing_math_operand, &app, 2.0, "math")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("missing required input port \"b\""),
            "{error}"
        );

        missing_math_operand.nodes[0]
            .inputs
            .insert("b".to_owned(), "p".to_owned());
        assert!(compile(&missing_math_operand, &app, 2.0, "math").is_ok());

        let mut invalid_effect = NodeGraphConfig {
            output: "out".to_owned(),
            nodes: vec![{
                let mut node = GraphNodeConfig::simple("out", GraphNodeKind::Burn);
                node.burn_glow = Some(5.0);
                node
            }],
        };
        let error = compile(&invalid_effect, &app, 2.0, "burn")
            .unwrap_err()
            .to_string();
        assert!(error.contains("burn_glow"), "{error}");
        invalid_effect.nodes[0].burn_glow = Some(1.0);
        assert!(compile(&invalid_effect, &app, 2.0, "burn").is_ok());
    }
}
