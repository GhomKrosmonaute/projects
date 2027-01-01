//! Agent-agnostic engine: nothing in this crate knows an agent by name.
//! Every agent is an `AgentDef` loaded from TOML.

pub mod agent;
pub mod completion;
pub mod conversation;
pub mod files;
pub mod git;
pub mod github;
pub mod graph;
pub mod handoff;
pub mod history;
pub mod process;
pub mod project;
pub mod quota;
pub mod relay;
pub mod session;
pub mod settings;
pub mod store;
pub mod sync;
pub mod theme;
pub mod transcript;
