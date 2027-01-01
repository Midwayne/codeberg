// Only the candidate runs this observer. A proxied file lookup invalidates the trial.
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { home } from './runtime_pending.mjs';

const original = globalThis.fetch;
writeFileSync(join(home, 'citation-observer'), '');

globalThis.fetch = async (input, init) => {
  if (String(input).endsWith('/tools/call') && typeof init?.body === 'string') {
    const tool = JSON.parse(init.body);
    if (tool.name === 'read_file') writeFileSync(join(home, 'citation-fallback'), '');
  }

  return original(input, init);
};
