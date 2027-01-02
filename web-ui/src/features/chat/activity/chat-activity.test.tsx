import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it, vi } from 'vitest';

import { Chat, type ChatProps } from '@/features/chat/chat';
import { ProjectApiContext } from '@/features/projects/project-api';

vi.mock('@/features/canvas/use-settings', () => ({ useCanvasSettings: () => ({ enabled: true }) }));

it.each(['submitted', 'streaming'] as const)('shows %s activity in the conversation outside the composer', (status) => {
  const chat = {
    status,
    messages: [{ id: 'request', role: 'user', parts: [{ type: 'text', text: 'Current request' }] }],
  } as ChatProps['chat'];

  const html = renderToStaticMarkup(
    <ProjectApiContext.Provider value={{ project: { id: 'demo', name: 'Demo', roots: [] }, fetch, ready: true }}>
      <Chat chat={chat} sessionId="demo" learningEnabled={false} />
    </ProjectApiContext.Provider>,
  );
  const [conversation = '', composer = ''] = html.split('<section aria-label="Message composer"');
  const label = 'class="working-loader"';

  expect(conversation).toContain(label);
  expect(conversation.indexOf('Current request')).toBeLessThan(conversation.indexOf(label));
  expect(composer).toContain('aria-label="Message"');
  expect(composer).not.toContain(label);
});
