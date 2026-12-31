// Compare the actual TypeScript store with Rust without printing private settings.
import { spawnSync } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const require = createRequire(new URL('../../agent/package.json', import.meta.url));
const { build } = require('esbuild');

const reader = process.argv[2];
if (!reader) throw new Error('Pass the managed_search_compare executable');

const controls = {
  CODEBERG_SEARCH_CONTROL_URL: 'http://127.0.0.1:40000',
  CODEBERG_UPDATE_CONTROL_URL: 'http://127.0.0.1:40001',
  CODEBERG_SEARCH_CONTROL_TOKEN: 'synthetic-search-token',
  CODEBERG_UPDATE_CONTROL_TOKEN: 'synthetic-update-token',
};

const on = JSON.stringify({ webSearch: true, browserUse: true, browserVision: true, proactive: false });
const ready = { status: 'ready', url: 'http://127.0.0.1:42000' };

const cases = [
  [null, {}, null],
  ['{', {}, ready],
  [on, {}, null],
  [on, {}, ready],
  [on, { CODEBERG_PROACTIVE_USE: 'yes' }, { status: 'starting' }],
  [on, { CODEBERG_WEB_USE: 'off' }, { status: 'disabled' }],
  [on, { CODEBERG_SEARXNG_URL: ' http://example.invalid/// ' }, { status: 'disabled' }],
  [on, { CODEBERG_SEARXNG_URL: 'http://example.invalid/' }, { status: 'error' }],
  [on, {}, { ...ready, url: controls.CODEBERG_UPDATE_CONTROL_URL }],
  [on, {}, { ...ready, url: 'http://127.1:40000/' }],
  [on, {}, { ...ready, message: controls.CODEBERG_SEARCH_CONTROL_TOKEN }],
  [JSON.stringify({ webSearch: false, proactive: true, proactiveChosen: true }), {}, { status: 'disabled' }],
];

async function compare(Store, home, stored, env, worker) {
  const path = join(home, 'tool-settings.json');
  if (stored === null) await rm(path, { force: true });
  else await writeFile(path, stored);

  const managed = worker !== null;
  const calls = [];
  const store = new Store({
    home,
    env: managed ? { ...env, ...controls } : env,
    fetch: async (_, request) => {
      calls.push([request.method, JSON.parse(request.body).enabled]);

      return Response.json(worker);
    },
  });

  const expected = await store.environment();
  if (Object.values(controls).some((value) => JSON.stringify(expected).includes(value))) {
    throw new Error('control value reached the agent environment');
  }

  const reply = { code: 200, body: JSON.stringify(worker) };
  const result = spawnSync(reader, ['--environment'], {
    input: JSON.stringify({ stored, managed, reply, path, expected, calls }),
    encoding: 'utf8',
    env,
    timeout: 5000,
  });

  if (result.status !== 0 || result.stdout !== 'matched\n' || result.stderr) {
    throw new Error('private environment mismatch or unexpected output');
  }
}

const home = await mkdtemp(join(tmpdir(), 'tool-env-'));
try {
  const outfile = join(home, 'settings.mjs');
  await build({
    entryPoints: [require.resolve('./src/web/tools/settings.ts')],
    banner: { js: "import { createRequire } from 'node:module'; const require = createRequire(import.meta.url);" },
    outfile,
    platform: 'node',
    bundle: true,
    format: 'esm',
    target: 'node24',
  });

  const { ToolSettingsStore } = await import(pathToFileURL(outfile));
  for (const fixture of cases) await compare(ToolSettingsStore, home, ...fixture);

  console.log(cases.length, 'private environments matched');
} finally {
  await rm(home, { recursive: true, force: true });
}
