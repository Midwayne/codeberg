import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';

import { JsonBlock } from './json-render';
import { localStore, parseSpec } from './ui-spec';

describe('interactive answers', () => {
  it('previews available children while streaming and rejects incomplete final specs', () => {
    const code = '{"root":"s","elements":{"s":{"type":"Stack","children":["a","b"]},"a":{"type":"Text","props":{"text":"Ready"}}';
    const html = renderToStaticMarkup(<JsonBlock code={code} isIncomplete />);

    expect(html).toContain('>Ready</p>');
    expect(html).toContain('inert');
    expect(parseSpec(code, false)).toBeNull();
    expect(parseSpec(code + '}}', false)).toBeNull();
  });

  it('permits local actions and rejects unregistered actions', () => {
    function button(action: string) {
      const press = { action, params: { statePath: '/open', value: true } };
      const b = { type: 'Button', props: { label: 'Open' }, on: { press } };

      return parseSpec(JSON.stringify({ root: 'b', elements: { b } }), false);
    }

    expect(button('setState')?.elements.b?.on?.press).toMatchObject({ action: 'setState' });
    expect(button('sendEmail')).toBeNull();
  });

  it('isolates edited state from other blocks and restored messages', () => {
    const initial = { form: { name: 'Ada' } };
    const first = localStore(initial);

    first.set('/form/name', 'Grace');

    expect(first.get('/form/name')).toBe('Grace');
    expect(localStore(initial).get('/form/name')).toBe('Ada');
  });

  it('rejects overlays that would open on history replay', () => {
    const modal = { type: 'Dialog', props: { title: 'Update', openPath: '/open' } };
    const code = JSON.stringify({ root: 'modal', state: { open: true }, elements: { modal } });

    expect(parseSpec(code, false)).toBeNull();
  });
});

describe('SpecStream answers', () => {
  const patches = [
    '{"op":"add","path":"/root","value":"box"}',
    '{"op":"add","path":"/state","value":{"title":"Status"}}',
    '{"op":"add","path":"/elements/box","value":{"type":"Card","props":{"title":{"$state":"/title"}},"children":["text"]}}',
    '{"op":"add","path":"/elements/text","value":{"type":"Text","props":{"text":"Done"}}}',
  ];

  it('previews complete patches and replays the saved answer with its last line', () => {
    const code = patches.join('\n');
    const preview = renderToStaticMarkup(<JsonBlock code={code.slice(0, -3)} isIncomplete />);
    const final = renderToStaticMarkup(<JsonBlock code={code} isIncomplete={false} />);

    expect(preview).toContain('>Status<');
    expect(preview).not.toContain('Done');
    expect(final).toContain('>Status<');
    expect(final).toContain('>Done<');
  });

  it('rejects broken streams and writes outside the spec', () => {
    const code = patches.join('\n');

    expect(parseSpec(code + '\n{', false)).toBeNull();
    expect(parseSpec(code + '\n{"op":"add","path":"/other","value":true}', false)).toBeNull();
  });
});
