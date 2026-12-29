//! Generated at build time from the same catalogue the dashboard consumes.
use crate::engine::{Action::*, Binding, Tool};
pub const CATALOG: &str = include_str!("shortcut-actions.json");
include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
