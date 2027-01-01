import { createHash } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';

import { defineConfig } from 'tsup';
import { promptCommandCatalog } from './src/core/hooks/catalog.js';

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

  // Bind the private listener and execution worker versions to these exact
  // bundles. An older web.js or execution.js would mismatch launcher flags.
  async onSuccess() {
    const bundle = await readFile('dist/web.js');
    const executionBundle = await readFile('dist/execution.js');
    const commands = JSON.stringify(promptCommandCatalog());
    const manifest = {
      socket: 1,
      projects: 1,
      catalog: 1,
      writer: 1,
      execution: 1,
      sha256: digest(bundle),
      executionSha256: digest(executionBundle),
      commandsSha256: digest(commands),
    };

    await writeFile('dist/web.commands.json', commands);
    await writeFile('dist/web.protocol.json', JSON.stringify(manifest));
  },
});

function digest(content: string | Buffer): string {
  return createHash('sha256').update(content).digest('hex');
}
