// Follow-up turn cost in a long, server-owned chat: bytes the browser uploads,
// wall time, and browser/server CPU per turn. Run from agent/:
//   node scripts/bench-chat-turn/run.mjs [trials=5] [sizes=50,200,400]
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const agent = resolve(here, '../..');
const out = mkdtempSync(join(tmpdir(), 'codeberg-turn-bench-build-'));
const trials = Number(process.argv[2] ?? 5);
const sizes = (process.argv[3] ?? '50,200,400').split(',').map(Number);

const esbuild = join(agent, 'node_modules/.bin/esbuild');
for (const entry of ['server', 'client']) {
  execFileSync(esbuild, [join(here, `${entry}.ts`), '--bundle', '--platform=node', '--format=esm',
    // Bundled CommonJS dependencies still call require().
    "--banner:js=import { createRequire } from 'node:module'; const require = createRequire(import.meta.url);",
    `--alias:@agent/core=${join(agent, 'src/core')}`, `--outfile=${join(out, `${entry}.mjs`)}`, '--log-level=error'],
  { cwd: agent, stdio: ['ignore', 'ignore', 'inherit'] });
}

const results = [];
for (const size of sizes) {
  const runs = [];
  for (let trial = 0; trial < trials; trial++) {
    const output = execFileSync(process.execPath, [join(out, 'client.mjs'), join(out, 'server.mjs'), String(size)],
      { cwd: agent, encoding: 'utf8', env: { ...process.env, NODE_PATH: join(agent, 'node_modules') } });
    runs.push(JSON.parse(output.trim().split('\n').at(-1)));
  }

  const median = (key) => [...runs.map((run) => run.median[key])].sort((a, b) => a - b)[Math.floor(runs.length / 2)];
  results.push({ historyMessages: size, wallMs: median('wallMs'), clientCpuMs: median('clientCpuMs'),
    serverCpuMs: median('serverCpuMs'), uploadKB: Number((median('uploadBytes') / 1024).toFixed(1)), requests: runs[0].requests });
}

rmSync(out, { recursive: true, force: true });
console.log(JSON.stringify(results, null, 2));
