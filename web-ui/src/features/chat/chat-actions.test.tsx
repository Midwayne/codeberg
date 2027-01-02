import type { UIMessage } from 'ai';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { ChatActions, ChatActionsTray, useChatActionsVisibility } from './chat-actions';

const settings = vi.hoisted(() => ({ enabled: true }));

vi.mock('@/features/canvas/use-settings', () => ({ useCanvasSettings: () => settings }));

beforeEach(() => {
  settings.enabled = true;
});

type State = Parameters<typeof ChatActions>[0]['state'];

const pinned: UIMessage = { id: 'u1', role: 'user', parts: [{ type: 'text', text: 'Where is auth?' }] };

function state(hasCanvas: boolean, pinnedMessages: UIMessage[], error?: string): State {
  return {
    sessionId: 'chat',
    hasCanvas,
    busy: false,
    scrollRef: { current: null },
    holdScroll: () => undefined,
    pins: {
      pinnedIds: new Set(pinnedMessages.map((m) => m.id)),
      pinnedMessages,
      togglePin: async () => undefined,
      dismissError: () => undefined,
      ...(error ? { error: { message: error, id: 1 } } : {}),
    },
  } as unknown as State;
}

function Actions({ chat }: { chat: State }) {
  return <ChatActions state={chat} visibility={useChatActionsVisibility(chat)} />;
}

function Visibility({ chat }: { chat: State }) {
  return <output>{JSON.stringify(useChatActionsVisibility(chat))}</output>;
}

function visibility(chat: State): { showCanvas: boolean; visible: boolean } {
  return JSON.parse(renderToStaticMarkup(<Visibility chat={chat} />).replace(/<\/?output>/g, '').replace(/&quot;/g, '"'));
}

describe('ChatActions', () => {
  it('puts the pinned messages button before the canvas link in one floating cluster', () => {
    const html = renderToStaticMarkup(<Actions chat={state(true, [pinned])} />);

    expect(html.match(/<nav aria-label="Chat actions"/g)).toHaveLength(1);
    expect(html.indexOf('Pinned messages (1)')).toBeGreaterThan(-1);
    expect(html.indexOf('Pinned messages (1)')).toBeLessThan(html.indexOf('Open canvas in a new window'));
  });

  it('counts as visible exactly when it draws something, so the transcript padding matches', () => {
    settings.enabled = false;
    expect(visibility(state(true, []))).toEqual({ showCanvas: false, visible: false });
    expect(renderToStaticMarkup(<Actions chat={state(true, [])} />)).toBe('');

    expect(visibility(state(false, [], 'Could not update the pin')).visible).toBe(true);
    expect(renderToStaticMarkup(<Actions chat={state(false, [], 'Could not update the pin')} />)).toContain('role="alert"');

    settings.enabled = true;
    expect(visibility(state(true, []))).toEqual({ showCanvas: true, visible: true });
  });
});

describe('ChatActionsTray', () => {
  it('collapsed, hides the actions from pointer and keyboard and shows the pin count on its toggle', () => {
    const html = renderToStaticMarkup(
      <ChatActionsTray pinCount={3} defaultOpen={false}><button type="button">Action</button></ChatActionsTray>,
    );

    expect(html).toMatch(/inert=""[^>]*data-open="false"/);
    expect(html).toContain('aria-label="Show chat actions"');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toMatch(/>3<\/span>/);
  });

  it('shown, offers to hide the actions without a count', () => {
    const html = renderToStaticMarkup(<ChatActionsTray pinCount={3} defaultOpen><span /></ChatActionsTray>);

    expect(html).toContain('data-open="true"');
    expect(html).not.toContain('inert');
    expect(html).toContain('aria-label="Hide chat actions"');
    expect(html).not.toMatch(/>3<\/span>/);
  });
});
