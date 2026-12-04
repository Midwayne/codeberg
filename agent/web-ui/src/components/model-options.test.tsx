import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';

import { ModelOptions } from './model-options';

const models = [
  { key: 'openai:mini', model: 'openai:mini', provider: 'openai', label: 'Mini' },
  { key: 'anthropic:fast', model: 'anthropic:haiku', provider: 'anthropic', label: 'Haiku' },
  { key: 'openai:large', model: 'openai:large', provider: 'openai', label: 'Large' },
  { key: 'openrouter:mini', model: 'openrouter:mini', provider: 'openrouter', label: 'Mini' },
];

const render = (props: Partial<Parameters<typeof ModelOptions>[0]> = {}) =>
  renderToStaticMarkup(<select>{<ModelOptions models={models} {...props} />}</select>);

describe('ModelOptions', () => {
  it('groups models under their provider in first-seen order', () => {
    const html = render();

    expect(html.match(/<optgroup label="[^"]+"/g)).toEqual([
      '<optgroup label="openai"', '<optgroup label="anthropic"', '<optgroup label="openrouter"',
    ]);
    expect(html).toMatch(/label="openai">.*Mini.*Large.*<\/optgroup>/);
  });

  it('names a model by its label, adding the key suffix and the provider only when needed', () => {
    const html = render();

    expect(html).toContain('<option value="anthropic:fast">Haiku (fast)</option>');
    expect(html).toContain('<option value="openai:large">Large</option>');
    expect(html).toContain('<option value="openai:mini">Mini · openai</option>');
  });

  it('marks options that cannot be chosen and says why', () => {
    const html = render({ blocked: (model) => model.key === 'openai:large' ? "can't read this chat's files" : undefined });

    expect(html).toContain('<option value="openai:large" disabled="">Large · can&#x27;t read this chat&#x27;s files</option>');
    expect(html).toContain('<option value="openai:mini">');
  });
});
