import { expect, it } from 'vitest';
import { parseDocBlocks } from './blocks';

it('splits containers from surrounding markdown and keeps their titles', () => {
  const blocks = parseDocBlocks('Lead.\n\n::: details More limits\nBody **bold**.\n:::\n\nAfter.');

  expect(blocks).toEqual([
    { kind: 'markdown', text: 'Lead.\n' },
    { kind: 'details', title: 'More limits', text: 'Body **bold**.' },
    { kind: 'markdown', text: '\nAfter.' },
  ]);
});

it('splits tab containers into labelled panes', () => {
  const blocks = parseDocBlocks('::: tabs\n== OpenAI\nuse openai\n== Anthropic\nuse anthropic\n:::');

  expect(blocks).toEqual([{ kind: 'tabs', tabs: [
    { label: 'OpenAI', text: 'use openai' },
    { label: 'Anthropic', text: 'use anthropic' },
  ] }]);
});

it('reads checklist and card items from list lines', () => {
  const [checklist, cards] = parseDocBlocks([
    '::: checklist',
    '- [Install](#install) — one command',
    '- Ask a question',
    ':::',
    '::: cards',
    '- [Chats](/docs/chats) — Keep work running.',
    ':::',
  ].join('\n'));

  expect(checklist).toEqual({ kind: 'checklist', items: ['[Install](#install) — one command', 'Ask a question'] });
  expect(cards).toEqual({ kind: 'cards', cards: [{ title: 'Chats', href: '/docs/chats', text: 'Keep work running.' }] });
});

it('ignores container markers inside fenced examples', () => {
  const markdown = '```md\n::: details Not a container\n:::\n```';

  expect(parseDocBlocks(markdown)).toEqual([{ kind: 'markdown', text: markdown }]);
});

it('keeps an unclosed container as plain markdown rather than dropping text', () => {
  const markdown = 'Lead.\n::: details Open\nStill visible.';

  expect(parseDocBlocks(markdown)).toEqual([{ kind: 'markdown', text: markdown }]);
});

it('reads flow steps, loop targets, and named diagrams', () => {
  const [flow, loop, diagram] = parseDocBlocks([
    '::: flow How it works',
    '- Index — Chunks and a graph.',
    '- Answer — With `citations`.',
    ':::',
    '::: loop 2 Sleep cycle',
    '- Start — Once.',
    '- Sleep — Wait.',
    '- Check — Then decide.',
    ':::',
    '::: diagram context-window',
    'Illustrative numbers.',
    ':::',
  ].join('\n'));

  expect(flow).toEqual({ kind: 'flow', title: 'How it works', steps: [
    { title: 'Index', text: 'Chunks and a graph.' },
    { title: 'Answer', text: 'With `citations`.' },
  ] });
  expect(loop).toMatchObject({ kind: 'flow', title: 'Sleep cycle', loop: 2 });
  expect(diagram).toEqual({ kind: 'diagram', name: 'context-window', caption: 'Illustrative numbers.' });
});
