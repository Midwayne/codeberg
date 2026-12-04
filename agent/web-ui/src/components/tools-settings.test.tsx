import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import { ToolsSettingsView } from './tools-settings';
import type { useToolSettings } from '../lib/use-tool-settings';

function render(overrides: Partial<ReturnType<typeof useToolSettings>> = {}) {
  return renderToStaticMarkup(<ToolsSettingsView settings={{ browserUse: false, browserVision: false, proactive: false, webSearch: false, allowed: true, provider: 'managed', status: 'disabled' }}
    busy={false} error="" refresh={async () => {}} change={async () => {}} {...overrides} />);
}

it('offers accessible switches that reflect the saved settings', () => {
  const html = render();

  expect(html).toMatch(/role="switch"[^>]*aria-label="Web search"[^>]*aria-checked="false"/);
  expect(html).toMatch(/role="switch"[^>]*aria-label="Browser vision"[^>]*aria-checked="false"/);
});

it('keeps the toggle available during background setup but disables it while saving', () => {
  const settings = { browserUse: false, browserVision: false, proactive: false, webSearch: true, allowed: true, provider: 'managed' as const, status: 'starting' as const };

  expect(render({ settings })).toContain('Setting up web search');
  expect(render({ settings })).not.toContain('disabled=""');
  expect(render({ settings, busy: true })).toContain('disabled=""');
});

it('shows actionable errors and respects the launcher master switch', () => {
  expect(render({ error: 'Could not save.' })).toContain('role="alert"');
  expect(render({ error: 'Could not save.' })).toContain('Retry');
  expect(render({ settings: { browserUse: false, browserVision: false, proactive: false, webSearch: false, allowed: false, provider: 'managed', status: 'disabled',
    message: 'Web access is disabled by CODEBERG_WEB_USE=false.' } })).toContain('disabled=""');
});

it('folds setup detail away until asked, keeping the Browser Use guide reachable', () => {
  const html = render();
  const folded = [...html.matchAll(/aria-expanded="false"/g)].length;

  expect(folded).toBe(4);
  expect(html).toMatch(/inert=""[^]*href="\/docs\/browser-use"/);
});

it('keeps both switches usable when search control is unavailable without claiming the worker stopped', () => {
  const html = render({ settings: { browserUse: true, browserVision: false, proactive: false, webSearch: false, allowed: true,
    provider: 'managed', status: 'error', message: 'Search control unavailable. Restart Codeberg and retry.' } });

  expect(html).toContain('aria-label="Web search"');
  expect(html).toContain('aria-label="Browser Use"');
  expect(html).not.toContain('disabled=""');
  expect(html).toContain('Search control unavailable');
  expect(html).not.toContain('The local search service is stopped.');
});

it('keeps the proactive switch usable when web access is turned off, since it needs none', () => {
  const html = render({ settings: { browserUse: false, browserVision: false, proactive: true, webSearch: false, allowed: false,
    provider: 'managed', status: 'disabled' } });

  expect(html).toMatch(/aria-label="Keep working while jobs run" aria-checked="true"/);
  expect(html).not.toMatch(/disabled=""[^>]*aria-label="Keep working while jobs run"/);
});

it('shows the configured proactive budget per wait', () => {
  const html = render({ settings: { browserUse: false, browserVision: false, proactive: true, proactiveTokens: 32768,
    webSearch: false, allowed: true, provider: 'managed', status: 'disabled' } });

  expect(html).toContain('Up to 32,768 extra tokens per wait');
});
