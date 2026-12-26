import { createServer } from 'node:http';
import { once } from 'node:events';
import { it } from 'vitest';

import { DaemonClient } from '../client.js';
import { searchCodeSource } from './search-code.js';

it.skipIf(!process.env.AGENT_REPLAY)('measures local search transport for 100 queries', async () => {
  const results = Array.from({ length: 8 }, (_, i) => ({ id: i + 1, repo: 'a', path: 'a.ts' }));
  const result = { body: 'x'.repeat(2500), truncated: false };
  const expansions = { 0: result, 1: result, 2: { body: 'x'.repeat(1000), truncated: true } };
  let calls = 0;
  const server = createServer((req, res) => {
    calls++;
    req.resume();
    const url = new URL(req.url!, 'http://localhost');
    res.end(JSON.stringify(url.pathname === '/search'
      ? { results, ...(url.searchParams.has('expand') && { expansions }) }
      : { result }));
  });

  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  try {
    const address = server.address();
    if (!address || typeof address === 'string') throw new Error('No port');
    const daemon = new DaemonClient(`http://127.0.0.1:${address.port}`);
    const tools = await searchCodeSource({ daemon, defaultK: 8, onResults: () => {} }).tools();
    for (let trial = 0; trial < 6; trial++) {
      calls = 0;
      const start = performance.now();
      for (let i = 0; i < 100; i++) {
        await tools.search_code.execute!({ query: 'foo' } as never, { messages: [], toolCallId: 'a', context: undefined });
      }
      if (trial) console.log({ calls, ms: Math.round(performance.now() - start) });
    }
  } finally {
    server.close();
    server.closeAllConnections();
  }
}, 30000);
