// Install the synthetic bridges first. Only fixture preferences can vary.
import './runtime_search_contract.mjs';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const path = join(process.env.HOME, 'tool-fixture.json');
const { env, managed } = JSON.parse(readFileSync(path, 'utf8'));

for (const key of ['CODEBERG_WEB_USE', 'CODEBERG_PROACTIVE_USE', 'CODEBERG_PROACTIVE_TOKENS', 'CODEBERG_SEARXNG_URL']) {
  if (key in env) process.env[key] = env[key];
  else delete process.env[key];
}

if (!managed) {
  delete process.env.CODEBERG_SEARCH_CONTROL_URL;
  delete process.env.CODEBERG_SEARCH_CONTROL_TOKEN;
}
