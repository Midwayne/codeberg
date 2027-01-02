//! Tool-family system prompt instructions appended for registered tool families.

use codeberg_agent::tools::script::{SCRIPT_INSTRUCTIONS, SCRIPT_TOOL};
use codeberg_agent::worklist::WORKLIST_INSTRUCTIONS;

const CANVAS_INSTRUCTIONS: &str = "\n\n\
The user asked for a diagram with this message, so the local canvas tools are available. \
Draw one alongside your written explanation, showing the relationships, structure or steps that \
matter most for the question. Do not ask permission first. Honor an explicit request for text only.\n\
Inspect canvas_get first, use canvas_add with semantic IDs and roles, run canvas_layout after \
the first batch, and fix reported layout issues with canvas_update before replying.";

const SCHEDULE_INSTRUCTIONS: &str = "\n\n\
Follow-ups: when the user says \"remind me\", \"check again in\", \"every morning\", \"let me know when\", \
or similar, call schedule_run in the same turn; do not ask whether to schedule it. Use delay_seconds \
for relative times and run_at with today's date and offset for clock times. Use list_scheduled_runs \
before adding one that may already exist. In your reply, state when it will run, in the user's time zone.";

const SUBAGENT_INSTRUCTIONS: &str = "\n\n\
Subagents: run_subagents runs independent tasks in parallel on fresh, focused agents using the \
configured subagent model. Delegate independent multi-step investigations in parallel when \
multiple areas or targets need separate checks. Brief each subagent with clear Goal, Context, \
Steps, and Return format; follow up on a finished subagent with message_subagent and its agent_id.";

/// Appends tool-family guidance to `stable_system` for every offered tool family.
pub(crate) fn append_tool_family_instructions(stable_system: &mut String, tool_names: &[String]) {
    if tool_names.iter().any(|name| name.starts_with("canvas_")) {
        stable_system.push_str(CANVAS_INSTRUCTIONS);
    }

    if tool_names.iter().any(|name| name == "schedule_run") {
        stable_system.push_str(SCHEDULE_INSTRUCTIONS);
    }

    if tool_names.iter().any(|name| name == SCRIPT_TOOL) {
        stable_system.push_str(SCRIPT_INSTRUCTIONS);
    }

    if tool_names.iter().any(|name| name == "run_subagents") {
        stable_system.push_str(SUBAGENT_INSTRUCTIONS);
    }

    if tool_names.iter().any(|name| name == "worklist_add") {
        stable_system.push_str(WORKLIST_INSTRUCTIONS);
    }
}
