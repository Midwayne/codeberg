//! Prompt hooks, slash-command parser, and built-in command catalog.

mod builtin;
mod runtime;
mod types;

pub use builtin::{default_prompt_hooks, EnhanceHook, PlainHook, SoloHook};
pub use runtime::{
    apply_prompt_hooks_to_messages, apply_prompt_hooks_to_text, prompt_command_catalog,
};
pub use types::{
    parse_slash_command, HookMessage, HookPart, ParsedSlashCommand, PromptCommand, PromptHook,
    PromptHookInput,
};
