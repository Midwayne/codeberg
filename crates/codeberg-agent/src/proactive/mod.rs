//! Opt-in proactive think-ahead helpers while waiting on background work.

pub mod config;
pub mod sleep;
pub mod step_model;
pub mod usage;

pub use config::{proactive_budget, proactive_config, ProactiveConfig, DEFAULT_PROACTIVE_TOKENS};
pub use sleep::{evaluate_proactive_sleep, ProactiveSleepDecision, MAX_NUDGES};
pub use step_model::StepUsageTrackingProvider;
pub use usage::{ProactiveTracker, ProactiveWait, CHARS_PER_TOKEN};
