//! Compact rule reminder appended to user messages for light-tier models.

use codeberg_llm::{ContentBlock, Message, ModelTier, Role};

/// Rules small models drop first once the transcript grows long.
pub const TIER_REMINDER: &str = concat!(
    "<reminder>\n",
    "Answer only from code you retrieved in this conversation. Cite every code claim as [path:start-end].\n",
    "Put independent tool calls in one response. Keep searching until you can cite the answer.\n",
    "If evidence is missing, say what you found and what you could not verify. Do not guess.\n",
    "Keep the answer short: lead with the answer, cite code instead of pasting it, and do not narrate the search.\n",
    "</reminder>"
);

/// Appends `TIER_REMINDER` to each user message when running a fast/light-tier model.
///
/// Messages that already carry the reminder are left untouched so prepared
/// messages remain byte-identical across tool steps and cache prefixes hit.
pub fn with_tier_reminder(messages: &[Message], tier: Option<ModelTier>) -> Vec<Message> {
    if tier != Some(ModelTier::Light) {
        return messages.to_vec();
    }

    messages
        .iter()
        .map(|message| {
            if message.role != Role::User {
                return message.clone();
            }

            let has_reminder = message
                .content
                .iter()
                .any(|block| matches!(block, ContentBlock::Text { text } if text == TIER_REMINDER));

            if has_reminder {
                return message.clone();
            }

            let mut next = message.clone();
            next.content.push(ContentBlock::Text {
                text: TIER_REMINDER.to_owned(),
            });
            next
        })
        .collect()
}
