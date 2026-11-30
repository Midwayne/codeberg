import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import { contextTimeline, contextTotal } from './context-model';
import { nextStep } from './flow';
import { DocsDiagram, diagramNames } from './registry';
import { rankRows } from './ranking';

it('advances flows in order and returns to the loop target after the last step', () => {
  expect([0, 1, 2].map((step) => nextStep(step, 3))).toEqual([1, 2, 0]);
  expect(nextStep(2, 3, 2)).toBe(1);
});

it('keeps the simulated context under its ceiling by clearing results, then summarizing', () => {
  const timeline = contextTimeline();
  const first = (event: string) => timeline.findIndex((state) => state.event === event);

  for (const state of timeline) expect(contextTotal(state)).toBeLessThanOrEqual(100);

  expect(first('clear')).toBeGreaterThan(0);
  expect(first('summarize')).toBeGreaterThan(first('clear'));
  expect(contextTotal(timeline[first('summarize')]!)).toBeLessThan(contextTotal(timeline[first('summarize') - 1]!));
});

it('lets an exact keyword match overtake a slightly closer semantic match', () => {
  const bySimilarity = rankRows('similarity').map((row) => row.name);
  const combined = rankRows('combined').map((row) => row.name);

  expect(bySimilarity[0]).not.toBe('retryWithBackoff');
  expect(combined[0]).toBe('retryWithBackoff');
});

it('renders every registered diagram as a labelled figure with a pause control', () => {
  for (const name of diagramNames) {
    const html = renderToStaticMarkup(<DocsDiagram name={name} caption="Caption text." />);

    expect(html, name).toMatch(/^<figure[^>]*aria-label="[^"]+"/);
    expect(html, name).toContain('Caption text.');
    expect(html, name).toMatch(/aria-label="(Pause|Play) animation"/);
  }

  expect(renderToStaticMarkup(<DocsDiagram name="missing" caption="" />)).toBe('');
});
