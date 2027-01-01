import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';

import { Reveal } from './reveal';

describe('Reveal', () => {
  it('starts collapsed with its content inert until the reader opens it', () => {
    const html = renderToStaticMarkup(<Reveal label="How it works">Hidden detail</Reveal>);

    expect(html).toContain('aria-expanded="false"');
    expect(html).toMatch(/<div[^>]*inert=""[^>]*>.*Hidden detail/);
  });

  it('can start open for content the reader asked to keep visible', () => {
    const html = renderToStaticMarkup(<Reveal label="How it works" defaultOpen>Shown detail</Reveal>);

    expect(html).toContain('aria-expanded="true"');
    expect(html).not.toContain('inert');
  });
});
