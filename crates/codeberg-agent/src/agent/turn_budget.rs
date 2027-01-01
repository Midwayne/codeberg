//! Optional per-turn step budget matching `agent/src/core/agent/turn-budget.ts`.

use codeberg_llm::Message;

/// Prompt appended on the last step of a budgeted turn when tools are disabled.
pub const FINAL_ANSWER_REQUEST: &str = "This turn has used its step budget. Do not call tools. Answer now from what you found, and say what remains unchecked.";

/// Parses `CODEBERG_MAX_TURN_STEPS` (minimum 2; unset disables the cap).
pub fn turn_max_steps<F>(env: F) -> Option<usize>
where
    F: Fn(&str) -> Option<String>,
{
    let raw = env("CODEBERG_MAX_TURN_STEPS")?;
    let trimmed = raw.trim();

    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    let steps = trimmed.parse::<usize>().ok()?;

    (steps >= 2).then_some(steps)
}

/// Returns `true` when `step_number` (0-based) is the final budgeted step.
pub fn is_final_step(step_number: usize, max_steps: Option<usize>) -> bool {
    max_steps.is_some_and(|limit| step_number >= limit.saturating_sub(1))
}

/// Appends `FINAL_ANSWER_REQUEST` on the final budgeted step so the model summarizes.
pub fn final_step_messages(
    step_number: usize,
    max_steps: Option<usize>,
    messages: &[Message],
) -> Option<Vec<Message>> {
    if !is_final_step(step_number, max_steps) {
        return None;
    }

    let mut next = messages.to_vec();
    next.push(Message::user_text(FINAL_ANSWER_REQUEST));

    Some(next)
}
