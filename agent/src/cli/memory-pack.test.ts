import { expect, it } from 'vitest';

import { formatArgument } from './memory-pack.js';

it('reads the format in either spelling and rejects anything else', () => {
  expect(formatArgument([])).toBeUndefined();
  expect(formatArgument(['--format', 'json'])).toBe('json');
  expect(formatArgument(['--format=json'])).toBe('json');

  for (const args of [['--format'], ['--formt=json'], ['--format', 'json', 'extra']])
    expect(() => formatArgument(args)).toThrow('Usage: memory-pack');
});
