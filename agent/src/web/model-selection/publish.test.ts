import { createHash } from 'node:crypto';
import { mkdtemp, readFile, rm, stat, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { expect, it, onTestFinished } from 'vitest';

import { publishCatalog } from './publish.js';
import { ModelSettingsStore } from './settings.js';

it('publishes only available defaults from the exact source, independently of saved choices', async () => {
  const home = await mkdtemp(join(tmpdir(), 'model-catalog-'));
  onTestFinished(() => rm(home, { recursive: true, force: true }));

  const yaml = `# private comment
providers:
  openai:
    models:
      chat: {context_window: 2048, efforts: [none, low]}
  anthropic:
    models:
      hidden: {context_window: 4096, efforts: [low]}
`;
  await writeFile(join(home, 'models.yml'), yaml);
  const chat = { key: 'openai:chat', effort: 'none' } as const;
  const settings = new ModelSettingsStore({
    home,
    defaultChat: chat,
    defaultLearning: chat,
    availableProvider: (provider) => provider === 'openai',
    env: { OPENAI_API_KEY: 'synthetic-private-value' },
  });

  const defaults = await settings.current();
  await writeFile(join(home, 'model-settings.json'), JSON.stringify({
    chat: { ...chat, effort: 'low' },
    private: 'disk-only',
  }));

  const socket = join(home, 'web.sock');
  await publishCatalog(socket, settings);

  const path = join(home, 'models-v1.json');
  const text = await readFile(path, 'utf8');
  expect((await stat(path)).mode & 0o777).toBe(0o600);
  expect(JSON.parse(text)).toEqual({
    source: createHash('sha256').update(yaml).digest('hex'),
    defaults,
  });
  expect(text).not.toMatch(/synthetic-private-value|private comment|disk-only|anthropic:hidden/);
});
