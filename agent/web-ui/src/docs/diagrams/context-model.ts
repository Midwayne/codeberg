/**
 * An illustrative model of one chat's context, in percent of the working ceiling.
 * It mirrors the documented order of events, not exact token counts: tool results
 * from earlier turns become short notes past half the ceiling, and older messages
 * are summarized as the ceiling nears.
 */
export type ContextEvent = 'grow' | 'clear' | 'summarize';

export type ContextState = {
  turn: number;
  instructions: number;
  summary: number;
  history: number;
  notes: number;
  results: number;
  event: ContextEvent;
};

export const contextTurns = 36;

const perTurn = { history: 3, results: 5 };
const clearAt = 50;
const summarizeAt = 85;
const recentHistory = 9;

export function contextTotal(state: ContextState): number {
  return state.instructions + state.summary + state.history + state.notes + state.results;
}

export function contextTimeline(turns = contextTurns): ContextState[] {
  const timeline: ContextState[] = [];
  let state: ContextState = { turn: 0, instructions: 10, summary: 0, history: 0, notes: 0, results: 0, event: 'grow' };

  for (let turn = 1; turn <= turns; turn++) {
    state = nextTurn({ ...state, turn });
    timeline.push(state);
  }

  return timeline;
}

function nextTurn(previous: ContextState): ContextState {
  const grown = {
    ...previous,
    history: previous.history + perTurn.history,
    results: previous.results + perTurn.results,
    event: 'grow' as ContextEvent,
  };

  if (contextTotal(grown) > summarizeAt) return summarize(grown);
  if (contextTotal(grown) > clearAt && grown.results > perTurn.results) return clearResults(grown);

  return grown;
}

/** Earlier turns' results shrink to notes; the newest turn's results stay whole. */
function clearResults(state: ContextState): ContextState {
  const cleared = state.results - perTurn.results;

  return { ...state, results: perTurn.results, notes: state.notes + cleared * 0.1, event: 'clear' };
}

/** Older messages and their notes condense into one bounded summary. */
function summarize(state: ContextState): ContextState {
  return {
    ...state,
    summary: 4,
    history: Math.min(state.history, recentHistory),
    notes: 0,
    results: perTurn.results,
    event: 'summarize',
  };
}
