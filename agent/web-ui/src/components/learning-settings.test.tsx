import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import { DEFAULT_LEARNING_SETTINGS } from '@agent/core/learning/preferences';
import { LearningSettingsView } from './learning-settings';

it('explains token impact and exposes independently named controls', () => {
  const html = renderToStaticMarkup(<LearningSettingsView settings={DEFAULT_LEARNING_SETTINGS} busy={false} onChange={() => undefined} />);
  for (const label of ['Enable learning', 'Codebase knowledge', 'Learning history', 'Dataset capture', 'Training review', 'Evaluations', 'Learn from confirmed answers', 'Learn how you work', 'Record chats and feedback', 'Use knowledge in chats', 'Automatic source refresh', 'Daily knowledge consolidation', 'Services', 'Flows', 'Concepts', 'Debugging', 'Procedures', 'Share memory with other agents', 'Include how you work', 'Codebase learnings']) expect(html).toContain(label);
  expect(html).toContain('Background model calls');
  expect(html).toContain('No model calls');
  expect(html).toContain('role="switch"');
});
it('keeps component preferences checked but locks them when learning is paused', () => {
  const html = renderToStaticMarkup(<LearningSettingsView settings={{ ...DEFAULT_LEARNING_SETTINGS, enabled: false }} busy={false} onChange={() => undefined} />);
  expect(html).toContain('Learning is paused');
  expect(html).toMatch(/disabled=""[^>]*aria-label="Codebase knowledge"[^>]*aria-checked="true"/);
  expect(html).toContain('Existing data is kept');
});
it('keeps portable memory off by default and offers downloads only once opted in', () => {
  const off = renderToStaticMarkup(<LearningSettingsView settings={DEFAULT_LEARNING_SETTINGS} busy={false} onChange={() => undefined} />);
  expect(off).toMatch(/aria-label="Share memory with other agents" aria-checked="false"/);
  expect(off).not.toContain('Download Markdown');

  const on = renderToStaticMarkup(<LearningSettingsView settings={{ ...DEFAULT_LEARNING_SETTINGS, portable: true }} busy={false} onChange={() => undefined} />);
  expect(on).toContain('Download Markdown');
  expect(on).toContain('Download JSON');
});
it('explains why portable findings are missing from the pack', async () => {
  const { portableBacklog } = await import('./learning-portable');
  const status = { entries: 2, notes: 0, pending: 3, skipped: 1, generated_at: '', markdown_path: '', json_path: '' };

  expect(portableBacklog({ ...status, learning_model: true })).toBe(' · 3 waiting to be ported · 1 could not be ported until they change');
  expect(portableBacklog({ ...status, skipped: 0, learning_model: false })).toBe(' · 3 need a learning model in Models');
  expect(portableBacklog({ ...status, pending: 0, skipped: 0, learning_model: true })).toBe('');
  expect(
    portableBacklog({ ...status, skipped: 0, learning_model: true, stalled: { error: 'disk full', outage: false } }),
  ).toBe(' · porting stopped: disk full; it resumes when those findings change');
  expect(
    portableBacklog({ ...status, skipped: 0, learning_model: true, stalled: { error: 'fetch failed', outage: true } }),
  ).toBe(' · porting stopped: fetch failed; it resumes on its own after the outage');
});
it('keeps codebase learnings off by default and independent of codebase knowledge', () => {
  const html = renderToStaticMarkup(<LearningSettingsView settings={{ ...DEFAULT_LEARNING_SETTINGS, knowledge: false }} busy={false} onChange={() => undefined} />);

  expect(html).toMatch(/aria-label="Codebase learnings" aria-checked="false"/);
  expect(html).not.toMatch(/disabled=""[^>]*aria-label="Codebase learnings"/);
});
