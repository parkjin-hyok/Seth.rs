//! Report renderers: JSON, Markdown, HTML.
//!
//! Reports include engagement metadata, targets, findings, correlated
//! attack paths and chokepoints, remediation notes, operational notes.

pub mod json;
pub mod markdown;
pub mod html;