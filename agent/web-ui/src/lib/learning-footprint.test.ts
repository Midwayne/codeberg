import { describe, expect, it } from 'vitest';
import { DEFAULT_LEARNING_SETTINGS } from '@agent/core/learning/preferences';

import { learningFootprint } from './learning-footprint';

describe('learningFootprint', () => {
  it('reports nothing running while learning is paused, whatever the components say', () => {
    const footprint = learningFootprint({ ...DEFAULT_LEARNING_SETTINGS, enabled: false });

    expect(footprint.features.every((feature) => !feature.on)).toBe(true);
    expect(footprint.score).toBe(0);
    expect(footprint.level).toBe('Paused');
  });

  it('turns a child feature off with its parent component', () => {
    const footprint = learningFootprint({ ...DEFAULT_LEARNING_SETTINGS, knowledge: false });
    const refresh = footprint.features.find((feature) => feature.id === 'knowledgeRefresh');

    expect(DEFAULT_LEARNING_SETTINGS.knowledgeRefresh).toBe(true);
    expect(refresh?.on).toBe(false);
  });

  it('stops capture and datasets when history is not recorded, as the core does', () => {
    const footprint = learningFootprint({ ...DEFAULT_LEARNING_SETTINGS, historyCapture: false, datasets: true });
    const on = (id: string) => footprint.features.find((feature) => feature.id === id)?.on;

    expect(on('knowledgeCapture')).toBe(false);
    expect(on('datasets')).toBe(false);
  });

  it('adds no knowledge to chats when every knowledge category is off', () => {
    const categories = Object.fromEntries(Object.keys(DEFAULT_LEARNING_SETTINGS.categories).map((key) => [key, false]));
    const footprint = learningFootprint({ ...DEFAULT_LEARNING_SETTINGS, categories } as typeof DEFAULT_LEARNING_SETTINGS);

    expect(footprint.features.find((feature) => feature.id === 'knowledgeRecall')?.on).toBe(false);
  });

  it('grows when a background component is switched on', () => {
    const base = { ...DEFAULT_LEARNING_SETTINGS, codebaseLearnings: false };
    const before = learningFootprint(base).score;
    const after = learningFootprint({ ...base, codebaseLearnings: true }).score;

    expect(after).toBeGreaterThan(before);
    expect(after).toBeLessThanOrEqual(1);
  });

  it('counts free components without raising the footprint', () => {
    const base = { ...DEFAULT_LEARNING_SETTINGS, datasets: false };

    expect(learningFootprint({ ...base, datasets: true, evals: false }).score).toBe(
      learningFootprint({ ...base, evals: false }).score,
    );
  });
});
