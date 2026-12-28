// Node 24 can load the agent's TypeScript matcher without a build.
import { deepStrictEqual } from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { messageSearchHits } from '../../agent/src/core/session-search.ts';

const reader = process.argv[2];
if (!reader) throw new Error('Pass the release search_compare executable');

function check(query, count) {
  const text = '🐾' + 'a'.repeat(count) + 'İ\u0085\ufeffmatch ΣΟΣ 🐾' + 'z'.repeat(120);
  const messages = [{ role: 'user', parts: [{ type: 'text', text }] }];
  const expected = messageSearchHits(messages, query);
  const result = spawnSync(reader, [query], {
    encoding: 'utf8',
    input: JSON.stringify(messages),
    timeout: 30000,
  });

  if (result.error) throw result.error;

  if (expected.some((hit) => !hit.snippet.isWellFormed())) {
    if (!result.status || !result.stderr.includes('FromUtf16Error')) {
      throw new Error('Expected a declined comparison for a split surrogate');
    }

    return false;
  }

  if (result.status !== 0) throw new Error(result.stderr);
  deepStrictEqual(JSON.parse(result.stdout), expected);

  return true;
}

let matched = 0;
let declined = 0;

for (const query of ['match', 'ΣΟΣ', 'i̇', '🐾', '\ufeffmatch\u00a0']) {
  for (const count of [0, 1, 50, 52, 53, 54, 55, 56, 100]) {
    if (check(query, count)) matched++;
    else declined++;
  }
}

console.log({ matched, declined });
