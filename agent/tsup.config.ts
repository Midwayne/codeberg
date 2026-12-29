import { createHash } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';

import { defineConfig } from 'tsup';

export default defineConfig({
  entry: {
    index: 'src/index.ts',
    execution: 'src/execution/main.ts',
    web: 'src/web/main.ts',
    migrate: 'src/web/sessions/migrate.ts',
    'resource-worker': 'src/web/resource-worker.ts',
  },
  format: ['esm'],
  dts: true,
  clean: true,
  target: 'node22',
  external: [
    'ai',
    '@ai-sdk/openai',
    '@ai-sdk/anthropic',
    '@ai-sdk/google',
    '@ai-sdk/mcp',
    '@ai-sdk/mcp/mcp-stdio',
  ],
  splitting: false,

  // Bind the private listener version to this exact bundle. An older web.js
  // would ignore the argument and attempt to own the public port.
  async onSuccess() {
    const bundle = await readFile('dist/web.js');
    const sha256 = createHash('sha256').update(bundle).digest('hex');

    await writeFile('dist/web.protocol.json', JSON.stringify({ socket: 1, projects: 1, catalog: 1, writer: 1, sha256 }));
  },
});
