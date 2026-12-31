// Bundle selected agent exports into a disposable directory for parity replays.
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const agent = new URL('../../agent/', import.meta.url);
const require = createRequire(new URL('package.json', agent));
const { build } = require('esbuild');

export async function loadAgentFixture(directory, modules) {
  const outfile = join(directory, 'fixture.mjs');
  const contents = modules.map((name) => `export * from './${name}.ts';`).join('\n');

  await build({
    stdin: { contents, resolveDir: fileURLToPath(new URL('src/', agent)) },
    banner: { js: "import { createRequire } from 'node:module'; const require = createRequire(import.meta.url);" },
    outfile,
    platform: 'node',
    bundle: true,
    format: 'esm',
    target: 'node24',
  });

  return import(pathToFileURL(outfile));
}
