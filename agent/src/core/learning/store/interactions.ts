import type { AttemptRecord, FeedbackRecord, LearningEvent } from '../types.js';
import { readEvents } from './events.js';
import { effectiveFeedback } from './feedback.js';
import { knowledgeArtifacts } from './knowledge.js';
import type { LearningStoreState } from './state.js';

export async function attemptForMessage(
  state: LearningStoreState,
  conversationId: string,
  messageId: string,
): Promise<AttemptRecord | undefined> {
  return (await attempts(state))
    .filter(
      (attempt) =>
        attempt.conversation_id === conversationId && attempt.assistant_message_id === messageId,
    )
    .at(-1);
}

export async function currentFeedback(
  state: LearningStoreState,
  attemptId: string,
): Promise<FeedbackRecord | undefined> {
  return effectiveFeedback(await readEvents(state)).get(attemptId);
}

export type InteractionHistory = { attempts: AttemptRecord[]; feedback: FeedbackRecord[] };

export async function interaction(
  state: LearningStoreState,
  interactionId: string,
): Promise<InteractionHistory> {
  return interactionFrom(await readEvents(state), interactionId);
}

/** Several interactions from one read of the event log. */
export async function interactions(
  state: LearningStoreState,
  interactionIds: Iterable<string>,
): Promise<Map<string, InteractionHistory>> {
  return historiesFrom(await readEvents(state), interactionIds);
}

export function interactionFrom(
  events: LearningEvent[],
  interactionId: string,
): InteractionHistory {
  return historiesFrom(events, [interactionId]).get(interactionId)!;
}

function historiesFrom(
  events: LearningEvent[],
  interactionIds: Iterable<string>,
): Map<string, InteractionHistory> {
  const histories = new Map<string, InteractionHistory>();
  for (const id of interactionIds) histories.set(id, { attempts: [], feedback: [] });

  const byAttempt = new Map<string, Set<InteractionHistory>>();
  for (const event of events) {
    if (event.type !== 'attempt_recorded') continue;

    const attempt = event.attempt;
    const history = histories.get(attempt.interaction_id);
    if (!history) continue;

    history.attempts.push(attempt);
    const targets = byAttempt.get(attempt.attempt_id) ?? new Set<InteractionHistory>();
    targets.add(history);
    byAttempt.set(attempt.attempt_id, targets);
  }

  // Feedback can precede its attempt. Each history receives it once, in log order.
  for (const event of events) {
    if (event.type !== 'feedback_recorded') continue;

    const targets = byAttempt.get(event.feedback.attempt_id);
    if (!targets) continue;

    for (const history of targets) history.feedback.push(event.feedback);
  }

  return histories;
}

export async function attempts(state: LearningStoreState): Promise<AttemptRecord[]> {
  const byId = new Map<string, AttemptRecord>();
  for (const event of await readEvents(state)) {
    if (event.type === 'attempt_recorded') byId.set(event.attempt.attempt_id, event.attempt);
  }

  return [...byId.values()];
}

export async function stats(state: LearningStoreState): Promise<Record<string, number>> {
  const events = await readEvents(state);
  const attempts = events.filter((event) => event.type === 'attempt_recorded');
  const feedback = events.filter((event) => event.type === 'feedback_recorded');

  return {
    conversations: new Set(attempts.map((event) => event.attempt.conversation_id)).size,
    interactions: new Set(attempts.map((event) => event.attempt.interaction_id)).size,
    attempts: new Set(attempts.map((event) => event.attempt.attempt_id)).size,
    feedback_events: feedback.length,
    knowledge_artifacts: (await knowledgeArtifacts(state)).length,
  };
}
