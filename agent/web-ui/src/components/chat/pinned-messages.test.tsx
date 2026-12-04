import type { UIMessage } from 'ai';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';

import { Message } from './message';
import { PinnedMessages } from './pinned-messages';

const noop = () => undefined;

function message(id: string, role: 'user' | 'assistant', text: string): UIMessage {
  return { id, role, parts: [{ type: 'text', text }] };
}

describe('PinnedMessages', () => {
  it('renders nothing when the chat has no pins', () => {
    expect(renderToStaticMarkup(<PinnedMessages messages={[]} onJump={noop} onUnpin={noop} />)).toBe('');
  });

  it('closed, is one button with the pin count; open, lists a jump and unpin per pin', () => {
    const pins = [message('u1', 'user', 'Where is auth?'), message('a1', 'assistant', 'In auth.ts')];

    const closed = renderToStaticMarkup(<PinnedMessages messages={pins} onJump={noop} onUnpin={noop} />);
    expect(closed).toContain('aria-label="Pinned messages (2)"');
    expect(closed).toContain('aria-expanded="false"');
    expect(closed).not.toContain('In auth.ts');

    const open = renderToStaticMarkup(<PinnedMessages messages={pins} onJump={noop} onUnpin={noop} defaultOpen />);
    expect(open).toContain('Jump to pinned message: Where is auth?');
    expect(open).toContain('Unpin: In auth.ts');
  });

  it('shows a save error even after the last pin is gone', () => {
    const html = renderToStaticMarkup(<PinnedMessages messages={[]} onJump={noop} onUnpin={noop} error="Could not update the pin" />);

    expect(html).toContain('role="alert"');
    expect(html).not.toContain('Pinned messages (');
  });
});

describe('Message pin action', () => {
  it('offers Pin on an unpinned message and Unpin, always visible, on a pinned one', () => {
    const user = message('u1', 'user', 'Pin me');

    const unpinned = renderToStaticMarkup(<Message message={user} onTogglePin={noop} />);
    expect(unpinned).toContain('aria-label="Pin message"');
    expect(unpinned).toContain('opacity-0');

    const pinned = renderToStaticMarkup(<Message message={user} pinned onTogglePin={noop} />);
    expect(pinned).toContain('aria-label="Unpin message"');
    expect(pinned).toContain('aria-pressed="true"');
    expect(pinned).toContain('data-pinned="true"');
    expect(pinned).not.toContain('opacity-0');
  });

  it('offers no pin for a message without an id', () => {
    const html = renderToStaticMarkup(<Message message={message('', 'assistant', 'Streaming')} onTogglePin={noop} />);

    expect(html).not.toContain('Pin message');
  });
});
