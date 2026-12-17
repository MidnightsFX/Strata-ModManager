//! What every game uses the same way.

pub mod bepinex;
pub mod config;
pub mod deploy;
pub mod game;
pub mod import;
pub mod mods;
pub mod ops;
pub mod order;
pub mod process;
pub mod profiles;
pub mod server;
pub mod trouble;

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Severity {
    Info,
    Warning,
    Error,
}
