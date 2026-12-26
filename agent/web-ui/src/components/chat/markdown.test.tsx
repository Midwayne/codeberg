import { renderToReadableStream, renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';

import { INTERACTIVE_ANSWERS } from '@agent/core/prompts/interactive-answers';
import { Part } from './message-body';
import Markdown from './markdown';

describe('markdown citations', () => {
  it('keeps adjacent citations inside the paragraph they support', () => {
    const html = renderToStaticMarkup(
      <Markdown>{'The consumer processes events. [src/consumer.ts:12-20] [src/service.ts:30-40]'}</Markdown>,
    );

    expect(html.match(/<p\b/g)).toHaveLength(1);
    expect(html).toMatch(/<p\b[^>]*>The consumer processes events\.[\s\S]*aria-label="src\/consumer.ts:12-20"[\s\S]*aria-label="src\/service.ts:30-40"[\s\S]*<\/p>/);
  });

  it('keeps citations inline in a numbered list before following prose', () => {
    const html = renderToStaticMarkup(
      <Markdown>{'1. **Trigger:** Processes events. [src/consumer.ts:12] [src/service.ts:30] Then persists.\n2. **Write:** Saves items. [src/repository.ts:42]'}</Markdown>,
    );

    expect(html.match(/<li\b/g)).toHaveLength(2);
    expect(html).toMatch(/<li\b[^>]*>[\s\S]*aria-label="src\/consumer.ts:12"[\s\S]*aria-label="src\/service.ts:30"[\s\S]*Then persists\.[\s\S]*<\/li>/);
    expect(html).not.toMatch(/<\/p>\s*<div[^>]*>\s*<span class="group\/cite/);
  });

  it.each(['\n', '  \n', '\\\n', '\n\n'])('attaches citation-only lines separated by %j to their supporting text', (separator) => {
    const html = renderToStaticMarkup(
      <Markdown>{`**Trigger:** Processes events.${separator}[src/consumer.ts:12]\n\n[src/service.ts:30]\n\n**Write:** Saves items.${separator}[src/repository.ts:42]`}</Markdown>,
    );

    expect(html.match(/<p\b/g)).toHaveLength(2);
    expect(html).toMatch(/Processes events\.[\s\S]*aria-label="src\/consumer.ts:12"[\s\S]*aria-label="src\/service.ts:30"[\s\S]*<\/p>/);
    expect(html).not.toContain('<br');
    expect(html).not.toMatch(/<\/p>[\s\S]*aria-label="src\/consumer.ts:12"/);
  });
});

async function renderAnswer(code: string) {
  const stream = await renderToReadableStream(<Markdown interactive>{'~~~json-render\n' + code + '\n~~~'}</Markdown>);

  await stream.allReady;

  return new Response(stream).text();
}

describe('json-render blocks', () => {
  const props = { matches: [{ path: 'src/main.ts', symbol: 'main', score: 0.92, snippet: '<start>' }] };

  function render(type: string) {
    const code = JSON.stringify({ root: 'results', elements: { results: { type, props } } });

    return renderAnswer(code);
  }

  it('renders expandable matches with escaped snippets', async () => {
    const html = await render('SearchResults');

    expect(html).toContain('<details');
    expect(html).toContain('92%');
    expect(html).toContain('&lt;start&gt;');
  });

  it('shows unsupported components as source', async () => {
    const html = await render('Unknown');

    expect(html).toContain('Unknown');
    expect(html).not.toContain('<details');
  });
});

describe('composed interfaces', () => {
  function render(elements: Record<string, unknown>) {
    const state = { title: 'Test report', show: false };
    const spec = JSON.stringify({ root: 'card', elements, state });

    return renderAnswer(spec);
  }

  it('resolves state, visibility and nested catalog components', async () => {
    const html = await render({
      card: { type: 'Card', props: { title: { $state: '/title' } }, children: ['button', 'hidden'] },
      button: { type: 'Button', props: { label: 'Expand' } },
      hidden: { type: 'Text', props: { text: 'More details' }, visible: { $state: '/show' } },
    });

    expect(html).toContain('<button');
    expect(html).toContain('Test report');
    expect(html).not.toContain('More details');
  });

  it('does not load model-provided remote images', async () => {
    const html = await render({ card: { type: 'Image', props: { src: 'https://example.com/track', alt: 'Logo' } } });

    expect(html).not.toContain('<img');
  });

  it('falls back to code for cyclic trees', async () => {
    const html = await render({ card: { type: 'Stack', props: {}, children: ['card'] } });

    expect(html).toContain('<pre');
  });
});

it('keeps JSON UI examples in ordinary Markdown as source code', () => {
  const code = '{"root":"b","elements":{"b":{"type":"Button","props":{"label":"Run"}}}}';
  const html = renderToStaticMarkup(<Markdown>{'~~~json-render\n' + code + '\n~~~'}</Markdown>);

  expect(html).toContain('<pre');
  expect(html).toContain('Button');
});

it('previews the web agent example while streaming and enables it when complete', async () => {
  const example = INTERACTIVE_ANSWERS.match(/```json-render[\s\S]*?```/)![0];

  async function answer(text: string, state: 'streaming' | 'done') {
    const stream = await renderToReadableStream(<Part part={{ type: 'text', text, state }} />);

    await stream.allReady;

    return new Response(stream).text();
  }

  const preview = await answer(example.slice(0, example.lastIndexOf('\n{')) + '\n{"op"', 'streaming');

  expect(preview).toContain('role="switch"');
  expect(preview).toContain('inert');

  const final = await answer(example, 'done');

  expect(final).toContain('role="switch"');
  expect(final).not.toContain('inert');
});
