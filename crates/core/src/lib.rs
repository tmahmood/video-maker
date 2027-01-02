//! Core data model and non-rendering subsystems for `animation_builder`.
//!
//! This crate contains configuration loading and resolution, animation and
//! motion evaluation, image effects, node graphs, watermarks and logging.

pub mod animation;
pub mod app_config;
pub mod config;
pub mod effects;
pub mod logging;
pub mod motion;
pub mod node_graph;
pub mod text_animation;
pub mod text_style;
pub mod watermark;
