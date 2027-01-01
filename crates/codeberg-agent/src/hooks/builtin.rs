//! Built-in prompt hooks matching `agent/src/core/hooks/{enhance,plain,solo}.ts`.

use super::types::{parse_slash_command, PromptCommand, PromptHook, PromptHookInput};
use crate::subagents::{MESSAGE_SUBAGENT_TOOL, RUN_SUBAGENTS_TOOL};

/// `/enhance <request>` turns a rough request into a coding-agent brief.
pub struct EnhanceHook;

/// `/dumb <question>` answers in plain language for non-technical readers.
pub struct PlainHook;

/// `/solo <request>` keeps the investigation on the main agent without subagents.
pub struct SoloHook;

/// Default built-in hooks matching `DEFAULT_PROMPT_HOOKS` and `/api/commands`.
pub fn default_prompt_hooks() -> Vec<Box<dyn PromptHook>> {
    vec![
        Box::new(EnhanceHook),
        Box::new(PlainHook),
        Box::new(SoloHook),
    ]
}

impl PromptHook for EnhanceHook {
    fn name(&self) -> &'static str {
        "enhance"
    }

    fn command(&self) -> PromptCommand {
        PromptCommand {
            trigger: "/enhance".to_owned(),
            title: "Enhance prompt".to_owned(),
            summary: "Turn a request into an agent brief".to_owned(),
            description: "Maps the impacted code and returns a brief for a coding agent, without making the change.".to_owned(),
            arg_hint: Some("<request>".to_owned()),
        }
    }

    fn rewrite(&self, input: &PromptHookInput<'_>) -> Option<String> {
        let parsed = parse_slash_command(input.text)?;

        if parsed.trigger != "/enhance" {
            return None;
        }

        if parsed.args.is_empty() {
            return Some(
                "The user typed /enhance without a prompt.\nAsk them for the implementation request they want turned into an agent-ready brief."
                    .to_owned(),
            );
        }

        Some(
            [
                "You are running Codeberg's /enhance prompt hook.",
                "",
                "Goal: turn the user's rough request into a copy-pasteable brief for a coding agent/harness. Do not implement code. Use the available code-search tools first to map the impacted areas, then return only the brief.",
                "",
                "User request:",
                &parsed.args,
                "",
                "Return this exact Markdown structure:",
                "",
                "# Agent Brief",
                "## Objective",
                "State the requested outcome in one or two sentences.",
                "## Impacted Areas",
                "List concrete files, symbols, routes, APIs, tests, or docs likely affected. Include line ranges when available and a short reason for each.",
                "## Current Behavior And Context",
                "Summarize the relevant existing implementation discovered by search.",
                "## Implementation Guidance",
                "Give concise steps the coding agent should follow. Mention constraints and existing patterns to preserve.",
                "## Verification",
                "List targeted tests, typechecks, builds, or manual checks to run.",
                "## Open Questions",
                "List only blockers or ambiguity that search could not resolve. Use 'None' if there are none.",
            ]
            .join("\n"),
        )
    }
}

impl PromptHook for PlainHook {
    fn name(&self) -> &'static str {
        "dumb"
    }

    fn command(&self) -> PromptCommand {
        PromptCommand {
            trigger: "/dumb".to_owned(),
            title: "Plain-language answer".to_owned(),
            summary: "Answer without code or jargon".to_owned(),
            description: "Investigates as usual, then answers in plain language for someone who does not read code.".to_owned(),
            arg_hint: Some("<question>".to_owned()),
        }
    }

    fn rewrite(&self, input: &PromptHookInput<'_>) -> Option<String> {
        let parsed = parse_slash_command(input.text)?;

        if parsed.trigger != "/dumb" {
            return None;
        }

        if parsed.args.is_empty() {
            return Some(
                "The user typed /dumb without a question.\nAsk them, in plain language, what they would like explained."
                    .to_owned(),
            );
        }

        Some(format!(
            "You are running Codeberg's /dumb prompt hook.\n\nGoal: answer the question below for a project manager who does not read code. Investigate with the available tools first, then return only the plain-language answer. Do not change code or data.\n\nQuestion:\n{}\n\nHow to write the answer:\n- No code, file paths, function or table names, stack traces, SQL, or commands.\n- Lead with the answer using short sentences and user or business impact.\n\nReturn this exact Markdown structure:\n\n## Short answer\n## What this means\n## Key facts\n## How sure we are\n## Next steps",
            parsed.args
        ))
    }
}

impl PromptHook for SoloHook {
    fn name(&self) -> &'static str {
        "solo"
    }

    fn command(&self) -> PromptCommand {
        PromptCommand {
            trigger: "/solo".to_owned(),
            title: "Main agent only".to_owned(),
            summary: "Thorough answer, no subagents".to_owned(),
            description: "Answers thoroughly on its own, without subagents or mid-way questions. Data changes still ask first.".to_owned(),
            arg_hint: Some("<request>".to_owned()),
        }
    }

    fn rewrite(&self, input: &PromptHookInput<'_>) -> Option<String> {
        let parsed = parse_slash_command(input.text)?;

        if parsed.trigger != "/solo" {
            return None;
        }

        if parsed.args.is_empty() {
            return Some(
                "The user typed /solo without a request.\nAsk them what they would like answered thoroughly by the main agent."
                    .to_owned(),
            );
        }

        Some(format!(
            "You are running Codeberg's /solo prompt hook.\n\nGoal: answer the request below yourself, as the main agent, with a thorough and complete response. Do not call {RUN_SUBAGENTS_TOOL} or {MESSAGE_SUBAGENT_TOOL} for this message.\n\nRequest:\n{}\n\nWork without stopping to ask:\n- Pick the most likely reading when ambiguous, note what you chose, and carry on.\n- Read-only aggregate database queries with an explicit time range may run without asking; writes still require explicit approval.",
            parsed.args
        ))
    }
}
