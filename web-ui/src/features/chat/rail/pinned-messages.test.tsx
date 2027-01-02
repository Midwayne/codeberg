import type { UIMessage } from 'ai';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';

import { Message } from '@/features/chat/messages/message';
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

  it('shows a dismissible save error even after the last pin is gone', () => {
    const html = renderToStaticMarkup(
      <PinnedMessages messages={[]} onJump={noop} onUnpin={noop} error="Could not update the pin" onDismissError={noop} />,
    );

    expect(html).toContain('role="alert"');
    expect(html).toContain('aria-label="Dismiss"');
    expect(html).not.toContain('Pinned messages (');
  });

  it('stacks an error under the open list instead of over it', () => {
    const html = renderToStaticMarkup(
      <PinnedMessages messages={[message('u1', 'user', 'Where is auth?')]} onJump={noop} onUnpin={noop} error="Could not update the pin" defaultOpen />,
    );

    const column = /<div class="absolute right-0 top-full[^"]*flex-col[^"]*">([\s\S]*)<\/div><\/div>$/.exec(html)?.[1] ?? '';
    expect(column.indexOf('Jump to pinned message')).toBeGreaterThan(-1);
    expect(column.indexOf('Jump to pinned message')).toBeLessThan(column.indexOf('role="alert"'));
  });

  it('disables unpinning from the list while a response runs', () => {
    const html = renderToStaticMarkup(<PinnedMessages messages={[message('u1', 'user', 'Pinned')]} onJump={noop} defaultOpen />);

    expect(html).toMatch(/<button[^>]*disabled=""[^>]*aria-label="Unpin: Pinned"/);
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
