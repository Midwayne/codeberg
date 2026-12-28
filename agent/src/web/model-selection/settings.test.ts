import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, describe, expect, it } from 'vitest';

import { ModelSettingsStore } from './settings.js';

const dirs: string[] = [];
afterEach(async () => {
  await Promise.all(dirs.splice(0).map((path) => rm(path, { recursive: true, force: true })));
});

async function fixture() {
  const home = await mkdtemp(join(tmpdir(), 'codeberg-models-'));
  dirs.push(home);
  await writeFile(
    join(home, 'models.yml'),
    `providers:
  openai:
    models:
      gpt-5.6-sol:
        context_window: 200000
        efforts: [none, low, medium, high]
      gpt-5.6-luna:
        context_window: 32000
        efforts: [none, low]
`,
  );

  return home;
}

describe('ModelSettingsStore', () => {
  it('reads declared input capabilities and defaults older catalogs to text', async () => {
    const home = await fixture();
    await writeFile(
      join(home, 'models.yml'),
      `providers:
  google:
    models:
      gemini:
        context_window: 32000
        efforts: [none]
        inputs: [text, vision, audio, video, pdf]
      legacy:
        context_window: 32000
        efforts: [none]
`,
    );
    const store = new ModelSettingsStore({
      home,
      defaultChat: { key: 'google:gemini', effort: 'none' },
      defaultLearning: { key: 'google:legacy', effort: 'none' },
    });

    expect((await store.current()).models.map((model) => model.inputs)).toEqual([
      ['text', 'vision', 'audio', 'video', 'pdf'],
      ['text'],
    ]);
    await writeFile(
      join(home, 'models.yml'),
      `providers:
  google:
    models:
      bad:
        context_window: 32000
        efforts: [none]
        inputs: [text, hologram]
`,
    );
    await expect(store.current()).rejects.toThrow(/inputs/);
  });
  it('reads optional per-model settings and resolves instructions beside models.yml', async () => {
    const home = await fixture();
    await writeFile(
      join(home, 'models.yml'),
      'providers:\n  openai:\n    models:\n      small:\n        context_window: 32000\n        efforts: [none]\n        tier: light\n        tool_batch: true\n        tool_output_limit: 4000\n        instructions: prompts/small.md\n      plain:\n        context_window: 32000\n        efforts: [none]\n',
    );
    const store = new ModelSettingsStore({
      home,
      defaultChat: { key: 'openai:small', effort: 'none' },
      defaultLearning: { key: 'openai:plain', effort: 'none' },
    });

    expect((await store.current()).models.map((model) => model.overrides)).toEqual([
      { tier: 'light', toolBatch: true, toolOutputLimit: 4000, instructionsFile: join(home, 'prompts/small.md') },
      undefined,
    ]);
  });

  it.each([
    ['tier: tiny', /tier/],
    ['tool_batch: maybe', /tool_batch/],
    ['tool_output_limit: 10', /tool_output_limit/],
    ['tool_output_limit: 3999', /tool_output_limit/],
    ['instructions: ""', /instructions/],
  ])('rejects %s', async (field, error) => {
    const home = await fixture();
    await writeFile(
      join(home, 'models.yml'),
      `providers:\n  openai:\n    models:\n      bad:\n        context_window: 32000\n        efforts: [none]\n        ${field}\n`,
    );
    const store = new ModelSettingsStore({
      home,
      defaultChat: { key: 'openai:bad', effort: 'none' },
      defaultLearning: { key: 'openai:bad', effort: 'none' },
    });

    await expect(store.current()).rejects.toThrow(error);
  });

  it('accepts max effort for Responses models and rejects it for other providers', async () => {
    const home = await fixture();
    await writeFile(
      join(home, 'models.yml'),
      'providers:\n  openai:\n    models:\n      sol-max:\n        model: gpt-5.6-sol\n        context_window: 32000\n        efforts: [high, max]\n',
    );
    const store = new ModelSettingsStore({
      home,
      defaultChat: { key: 'openai:sol-max', effort: 'max' },
      defaultLearning: { key: 'openai:sol-max', effort: 'max' },
    });

    expect((await store.current()).models[0].efforts).toEqual(['high', 'max']);
    expect((await store.current()).chat).toEqual({ key: 'openai:sol-max', effort: 'max' });
    await writeFile(
      join(home, 'models.yml'),
      'providers:\n  anthropic:\n    models:\n      claude:\n        context_window: 32000\n        efforts: [max]\n',
    );
    await expect(store.current()).rejects.toThrow(/max.*openai/i);
  });

  it('keeps distinct keyed variants of one provider model and migrates legacy selections', async () => {
    const home = await fixture();
    await writeFile(
      join(home, 'models.yml'),
      `providers:
  openai:
    models:
      sol-small:
        model: gpt-5.6-sol
        context_window: 32000
        efforts: [low, high]
      sol-large:
        model: gpt-5.6-sol
        context_window: 200000
        efforts: [none, high]
`,
    );
    await writeFile(
      join(home, 'model-settings.json'),
      JSON.stringify({
        chat: { model: 'openai:gpt-5.6-sol', effort: 'high' },
        learning: { model: 'openai:gpt-5.6-sol', effort: 'high' },
      }),
    );
    const defaults = { key: 'openai:gpt-5.6-sol', effort: 'high' as const };
    const store = new ModelSettingsStore({
      home,
      defaultChat: defaults,
      defaultLearning: defaults,
    });

    expect((await store.current()).models).toMatchObject([
      { key: 'openai:sol-small', model: 'openai:gpt-5.6-sol', contextWindow: 32000 },
      { key: 'openai:sol-large', model: 'openai:gpt-5.6-sol', contextWindow: 200000 },
    ]);
    expect((await store.current()).chat).toEqual({ key: 'openai:sol-small', effort: 'high' });
    const updated = await store.update({
      chat: { key: 'openai:sol-large', effort: 'none' },
      learning: { key: 'openai:sol-small', effort: 'low' },
    });

    expect(updated.chat).toEqual({ key: 'openai:sol-large', effort: 'none' });
    expect(updated.learning).toEqual({ key: 'openai:sol-small', effort: 'low' });
    expect(JSON.parse(await readFile(join(home, 'model-settings.json'), 'utf8'))).toMatchObject({
      chat: updated.chat,
      learning: updated.learning,
    });
  });

  it('uses the first catalog model when no environment model is configured', async () => {
    const home = await fixture();
    const store = new ModelSettingsStore({
      home,
      defaultChat: { key: '', effort: 'provider-default' },
      defaultLearning: { key: '', effort: 'provider-default' },
    });

    const chosen = await store.current();
    expect(chosen.chat).toEqual({ key: 'openai:gpt-5.6-sol', effort: 'none' });
    expect(chosen.learning).toEqual(chosen.chat);
  });
  it('loads model and effort allowlists with context windows and persists independent selections', async () => {
    const home = await fixture();
    const defaults = { key: 'openai:gpt-5.6-sol', effort: 'low' as const };
    const store = new ModelSettingsStore({
      home,
      defaultChat: defaults,
      defaultLearning: defaults,
    });

    expect((await store.current()).models).toMatchObject([
      {
        model: 'openai:gpt-5.6-sol',
        provider: 'openai',
        contextWindow: 200000,
        efforts: ['none', 'low', 'medium', 'high'],
      },
      { model: 'openai:gpt-5.6-luna', contextWindow: 32000 },
    ]);
    const updated = await store.update({
      chat: { key: 'openai:gpt-5.6-sol', effort: 'high' },
      learning: { key: 'openai:gpt-5.6-luna', effort: 'none' },
    });

    expect(updated.chat).toEqual({ key: 'openai:gpt-5.6-sol', effort: 'high' });
    expect(updated.learning).toEqual({ key: 'openai:gpt-5.6-luna', effort: 'none' });
    expect(
      (
        await new ModelSettingsStore({
          home,
          defaultChat: defaults,
          defaultLearning: defaults,
        }).current()
      ).learning,
    ).toEqual(updated.learning);
    expect(JSON.parse(await readFile(join(home, 'model-settings.json'), 'utf8'))).toMatchObject({
      chat: updated.chat,
      learning: updated.learning,
    });
  });

  it('summarizes on the chat model by default and persists a chosen summary model', async () => {
    const home = await fixture();
    const defaults = { key: 'openai:gpt-5.6-sol', effort: 'low' as const };
    const store = new ModelSettingsStore({ home, defaultChat: defaults, defaultLearning: defaults });
    const summary = { key: 'openai:gpt-5.6-luna', effort: 'none' as const };

    expect((await store.current()).summary).toBeNull();

    const chosen = await store.update({ chat: defaults, learning: defaults, summary });

    expect(chosen.summary).toEqual(summary);

    // Older clients omit the field; that must not reset the choice.
    const kept = await store.update({ chat: defaults, learning: defaults });

    expect(kept.summary).toEqual(summary);

    await expect(
      store.update({ chat: defaults, learning: defaults, summary: { ...summary, effort: 'high' } }),
    ).rejects.toThrow(/effort/i);

    const reset = await store.update({ chat: defaults, learning: defaults, summary: null });

    expect(reset.summary).toBeNull();
  });

  it('saves the evaluation judge apart from summaries and keeps it when a client omits it', async () => {
    const home = await fixture();
    const defaults = { key: 'openai:gpt-5.6-luna', effort: 'none' as const };
    const store = new ModelSettingsStore({ home, defaultChat: defaults, defaultLearning: defaults });
    const judge = { enabled: true, model: { key: 'openai:gpt-5.6-sol', effort: 'high' as const } };

    expect((await store.current()).judge).toEqual({ enabled: true, model: null });

    const chosen = await store.update({ chat: defaults, learning: defaults, judge });

    expect(chosen).toMatchObject({ judge, summary: null });
    expect((await store.update({ chat: defaults, learning: defaults })).judge).toEqual(judge);

    const off = await store.update({ chat: defaults, learning: defaults, judge: { ...judge, enabled: false } });

    expect(off.judge).toEqual({ ...judge, enabled: false });
    await expect(store.update({ chat: defaults, learning: defaults, judge: judge.model })).rejects.toThrow(/enabled switch/);
  });

  it('falls back to the chat model when the saved summary model leaves the catalog', async () => {
    const home = await fixture();
    const defaults = { key: 'openai:gpt-5.6-sol', effort: 'low' as const };
    await writeFile(
      join(home, 'model-settings.json'),
      JSON.stringify({ chat: defaults, learning: defaults, summary: { key: 'openai:removed', effort: 'low' } }),
    );

    const store = new ModelSettingsStore({ home, defaultChat: defaults, defaultLearning: defaults });

    expect((await store.current()).summary).toBeNull();
  });

  it('rejects unknown models and unsupported efforts without changing stored settings', async () => {
    const home = await fixture();
    const defaults = { key: 'openai:gpt-5.6-sol', effort: 'low' as const };
    const store = new ModelSettingsStore({
      home,
      defaultChat: defaults,
      defaultLearning: defaults,
    });

    await expect(
      store.update({ chat: { key: 'openai:unlisted', effort: 'low' }, learning: defaults }),
    ).rejects.toThrow(/model/i);
    await expect(
      store.update({ chat: defaults, learning: { key: 'openai:gpt-5.6-luna', effort: 'high' } }),
    ).rejects.toThrow(/effort/i);
    expect((await store.current()).chat).toEqual(defaults);
  });

  it('rejects invalid catalog windows instead of using unsafe context budgets', async () => {
    const home = await fixture();
    await writeFile(
      join(home, 'models.yml'),
      'providers:\n  openai:\n    models:\n      bad:\n        context_window: -1\n        efforts: [low]\n',
    );
    const store = new ModelSettingsStore({
      home,
      defaultChat: { key: 'openai:bad', effort: 'low' },
      defaultLearning: { key: 'openai:bad', effort: 'low' },
    });

    await expect(store.current()).rejects.toThrow(/context_window/i);
  });
});

it('keeps disk extensions private, ignores client extensions and clears an explicit null choice', async () => {
  const home = await fixture();
  const path = join(home, 'model-settings.json');
  const initial = { key: 'openai:gpt-5.6-sol', effort: 'none' } as const;
  const store = new ModelSettingsStore({ home, defaultChat: initial, defaultLearning: initial });

  await writeFile(path, JSON.stringify({
    future: { version: 2 },
    chat: { model: 'gpt-5.6-sol', effort: 'none', custom: true },
    judge: { enabled: false, extra: 4, model: { ...initial, option: 3 } },
    summary: { ...initial, extra: true },
  }));

  const chat = { key: 'openai:gpt-5.6-luna', effort: 'low' };
  const result = await store.update({
    future: 'injected',
    chat: { ...chat, custom: false },
    learning: { ...initial, injected: true },
    summary: null,
    judge: { enabled: true, extra: 5, model: { ...chat, option: 9 } },
  });

  expect(result).not.toHaveProperty('future');
  expect(result.chat).toEqual(chat);
  expect(result.judge).toEqual({ enabled: true, model: chat });

  const saved = JSON.parse(await readFile(path, 'utf8'));
  expect(saved.future).toEqual({ version: 2 });
  expect(saved.chat).toEqual({ ...chat, custom: true });
  expect(saved.learning).toEqual(initial);
  expect(saved.judge).toEqual({ enabled: true, extra: 4, model: { ...chat, option: 3 } });
  expect(saved.summary).toBeNull();
});

it('retains an omitted extension on a selection unavailable in the current catalog', async () => {
  const home = await fixture();
  const path = join(home, 'model-settings.json');
  const chat = { key: 'openai:gpt-5.6-sol', effort: 'none' } as const;
  const store = new ModelSettingsStore({ home, defaultChat: chat, defaultLearning: chat });
  const summary = { key: 'other:future', effort: 'none', option: 5 };

  await writeFile(path, JSON.stringify({ summary }));
  const result = await store.update({ chat, learning: chat });

  expect(result.summary).toBeNull();
  expect(JSON.parse(await readFile(path, 'utf8')).summary).toEqual(summary);
});
