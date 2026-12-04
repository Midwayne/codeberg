import type { UIMessage } from 'ai';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';

import { ChatActions, hasChatActions } from './chat-actions';

vi.mock('../../canvas/use-settings', () => ({ useCanvasSettings: () => ({ enabled: true }) }));

type State = Parameters<typeof ChatActions>[0]['state'];

const pinned: UIMessage = { id: 'u1', role: 'user', parts: [{ type: 'text', text: 'Where is auth?' }] };

function state(hasCanvas: boolean, pinnedMessages: UIMessage[]): State {
  return {
    sessionId: 'chat',
    hasCanvas,
    scrollRef: { current: null },
    holdScroll: () => undefined,
    pins: { pinnedIds: new Set(pinnedMessages.map((m) => m.id)), pinnedMessages, togglePin: async () => undefined },
  } as unknown as State;
}

describe('ChatActions', () => {
  it('puts the pinned messages button before the canvas link in one floating cluster', () => {
    const html = renderToStaticMarkup(<ChatActions state={state(true, [pinned])} />);

    expect(html.match(/<nav aria-label="Chat actions"/g)).toHaveLength(1);
    expect(html.indexOf('Pinned messages (1)')).toBeGreaterThan(-1);
    expect(html.indexOf('Pinned messages (1)')).toBeLessThan(html.indexOf('Open canvas in a new window'));
  });

  it('shows the cluster for pins alone and leaves room for it above the transcript', () => {
    const html = renderToStaticMarkup(<ChatActions state={state(false, [pinned])} />);

    expect(html).toContain('Pinned messages (1)');
    expect(html).not.toContain('Open canvas');
    expect(hasChatActions(state(false, [pinned]))).toBe(true);
    expect(hasChatActions(state(false, []))).toBe(false);
  });
});
