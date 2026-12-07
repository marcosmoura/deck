//! Pure model types, layout engine, protocol messages and framing, key encoding, config
//! parsing and paths. No I/O beyond `std::path`, no threads, no async.

pub mod action;
pub mod agent_info;
pub mod agent_sessions;
pub mod agents;
pub mod base64;
pub mod config;
pub mod git_head;
pub mod icons;
pub mod jsonc;
pub mod keys;
pub mod layout;
pub mod links;
pub mod model;
pub mod mouse;
pub mod naming;
pub mod open_subagent;
pub mod osc7;
pub mod paths;
pub mod protocol;
pub mod screen;
pub mod search;
pub mod state;
pub mod theme;
pub mod wire;
