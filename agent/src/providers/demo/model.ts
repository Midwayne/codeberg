import type {
  LanguageModelV4,
  LanguageModelV4Content,
  LanguageModelV4StreamPart,
  LanguageModelV4Usage,
} from '@ai-sdk/provider';

import { demoTurn, type DemoTurn } from './script.js';

/** Characters per streamed text or reasoning delta. */
const CHUNK_CHARS = 12;

/** Default pause between streamed deltas; CODEBERG_DEMO_DELAY_MS overrides it. */
const DEFAULT_DELAY_MS = 20;

/** A scripted LanguageModelV4 for UI work: no network, no API key. */
export function demoModel(modelId: string, delayMs = demoDelay(process.env)): LanguageModelV4 {
  return {
    specificationVersion: 'v4',
    provider: 'demo',
    modelId,
    supportedUrls: {},

    async doGenerate(options) {
      const turn = settled(demoTurn(options));

      // Background work such as learning takes a while, like a real model call.
      await pause(delayMs * turn.thinkBeats, options.abortSignal);

      return { content: turn.content, finishReason: finishOf(turn), usage: usageOf(turn.content), warnings: [] };
    },

    async doStream(options) {
      const turn = demoTurn(options);

      return { stream: streamTurn(turn, delayMs, options.abortSignal) };
    },
  };
}

/** The pause between deltas: CODEBERG_DEMO_DELAY_MS, clamped to 0–1000 ms. */
export function demoDelay(env: NodeJS.ProcessEnv): number {
  const value = Number(env.CODEBERG_DEMO_DELAY_MS);
  if (env.CODEBERG_DEMO_DELAY_MS === undefined || !Number.isFinite(value)) return DEFAULT_DELAY_MS;

  return Math.max(0, Math.min(1000, value));
}

function settled(turn: DemoTurn): Extract<DemoTurn, { kind: 'content' }> {
  if (turn.kind === 'error') throw new Error(turn.message);

  return turn;
}

function streamTurn(turn: DemoTurn, delayMs: number, signal?: AbortSignal): ReadableStream<LanguageModelV4StreamPart> {
  return new ReadableStream({
    async start(controller) {
      controller.enqueue({ type: 'stream-start', warnings: [] });

      for (const part of partsOf(turn)) {
        if (signal?.aborted) return controller.error(signal.reason);

        controller.enqueue(part);

        // The model thinks for a while once reasoning opens (or before plain text), then writes it out.
        if (opensTurn(part) && turn.kind === 'content') await pause(delayMs * turn.thinkBeats, signal);

        if (part.type === 'text-delta' || part.type === 'reasoning-delta') await pause(delayMs, signal);
      }

      controller.close();
    },
  });
}

function opensTurn(part: LanguageModelV4StreamPart): boolean {
  return part.type === 'reasoning-start' || (part.type === 'text-start' && part.id === 'demo-0');
}

function partsOf(turn: DemoTurn): LanguageModelV4StreamPart[] {
  if (turn.kind === 'error') return [{ type: 'error', error: new Error(turn.message) }];

  const content = turn.content.flatMap((part, index) => contentParts(part, `demo-${index}`));
  const finish: LanguageModelV4StreamPart = { type: 'finish', finishReason: finishOf(turn), usage: usageOf(turn.content) };

  return [...content, finish];
}

function contentParts(part: LanguageModelV4Content, id: string): LanguageModelV4StreamPart[] {
  switch (part.type) {
    case 'text':
      return [{ type: 'text-start', id }, ...deltas(part.text, 'text-delta', id), { type: 'text-end', id }];
    case 'reasoning':
      return [{ type: 'reasoning-start', id }, ...deltas(part.text, 'reasoning-delta', id), { type: 'reasoning-end', id }];
    default:
      return [part as LanguageModelV4StreamPart];
  }
}

function deltas(text: string, type: 'text-delta' | 'reasoning-delta', id: string): LanguageModelV4StreamPart[] {
  const parts: LanguageModelV4StreamPart[] = [];

  for (let start = 0; start < text.length; start += CHUNK_CHARS) {
    parts.push({ type, id, delta: text.slice(start, start + CHUNK_CHARS) });
  }

  return parts;
}

function finishOf(turn: Extract<DemoTurn, { kind: 'content' }>) {
  return { unified: turn.finish, raw: turn.finish };
}

/** A rough four-characters-per-token count, so usage and context panels have numbers to show. */
function usageOf(content: LanguageModelV4Content[]): LanguageModelV4Usage {
  const chars = content.reduce((total, part) => total + ('text' in part ? part.text.length : 0), 0);
  const output = Math.ceil(chars / 4);

  return {
    inputTokens: { total: 1_200, noCache: 1_200, cacheRead: 0, cacheWrite: 0 },
    outputTokens: { total: output, text: output, reasoning: 0 },
  };
}

/** Waits `ms`, ending early when the reply is stopped so a long think does not hold the stream. */
function pause(ms: number, signal?: AbortSignal): Promise<void> {
  if (ms <= 0 || signal?.aborted) return Promise.resolve();

  return new Promise((resolve) => {
    const done = () => {
      clearTimeout(timer);
      signal?.removeEventListener('abort', done);
      resolve();
    };
    const timer = setTimeout(done, ms);
    signal?.addEventListener('abort', done, { once: true });
  });
}
