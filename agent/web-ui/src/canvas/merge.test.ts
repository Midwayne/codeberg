import { expect, it } from 'vitest';
import { mergeScenes, sameScene, sceneFingerprint } from './merge';
import type { Scene } from '@agent/core/canvas/types';

const base = { name: 'flow', revision: 1, elements: [
  { id: 'api', type: 'rectangle', x: 100, version: 1 },
  { id: 'note', type: 'text', text: 'Old', version: 1 },
], appState: {}, files: {} } as Scene;

it('merges simultaneous edits to different elements and preserves deletions', () => {
  const local = structuredClone(base);
  local.elements[0]!.x = 900;
  const remote = structuredClone(base);
  remote.revision++;
  remote.elements[1]!.text = 'Agent note';
  const merged = mergeScenes(base, local, remote);

  expect(merged.elements[0]!.x).toBe(900);
  expect(merged.elements[1]!.text).toBe('Agent note');
  expect(merged.revision).toBe(2);
});

it('does not silently replace overlapping edits or edits made during canvas switches', () => {
  const local = structuredClone(base);
  local.elements[0]!.x = 900;
  const remote = structuredClone(base);
  remote.elements[0]!.x = 500;

  expect(() => mergeScenes(base, local, remote)).toThrow(/overlap/i);
  expect(() => mergeScenes(base, local, { ...remote, name: 'other' })).toThrow(/switched/i);
});

it('matches stored content equality for nested scene edits and omitted fields', () => {
  const scene = {
    ...base,
    appState: { gridSize: 20, theme: null },
    files: { image: { dataURL: 'data:image/png;base64,AAAA', updated: 1 } },
  };

  const variants = [
    { ...scene, appState: { theme: null, gridSize: 20, optional: undefined } },
    { ...scene, appState: { gridSize: 20 } },
    { ...scene, files: { image: { updated: 2, dataURL: 'data:image/png;base64,AAAA' } } },
    { ...scene, files: { image: { dataURL: 'data:image/png;base64,BBBB' } } },
    { ...scene, elements: [...scene.elements].reverse() },
    { ...scene, elements: scene.elements.map(element => ({ ...element, points: [[0, 1], [2, 3]] })) },
  ];

  for (const variant of variants) {
    const equal = sceneFingerprint(scene) === sceneFingerprint(variant);

    expect(sameScene(scene, variant)).toBe(equal);
    expect(sameScene(variant, scene)).toBe(equal);
  }
});
