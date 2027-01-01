import type { Writable } from 'node:stream';
import type { ToolLoopAgent, ToolSet, UIMessage } from 'ai';

import { commands, encode, type Reply, type StartCommand } from './protocol.js';
import { WorkerRuntime, type ExecutionRuntime } from './runtime.js';
import { sanitizeError } from './sanitize.js';
import { ExecutionSlot } from './slot.js';
import { streamTurn } from './stream.js';

type AgentFactory<Tools extends ToolSet> = (prompt: string) => ToolLoopAgent<never, Tools>;

export interface WorkerOptions {
  input?: AsyncIterable<Buffer>;
  output?: Writable;
  maxConcurrent?: number;
  runtime?: ExecutionRuntime;
  onShutdown?: () => Promise<void>;
}

class FrameWriter {
  private chain: Promise<void> = Promise.resolve();

  constructor(private readonly output: Writable) {}

  send(reply: Reply): Promise<void> {
    const frame = encode(reply);

    const next = this.chain.then(
      () => new Promise<void>((resolve, reject) => {
        this.output.write(frame, (error) => {
          if (error) reject(error);
          else resolve();
        });
      }),
    );

    this.chain = next.catch(() => undefined);

    return next;
  }
}

function defaultConcurrency(): number {
  const parsed = Number(process.env.CODEBERG_EXECUTION_MAX_CONCURRENCY);
  if (!Number.isSafeInteger(parsed) || parsed < 1) return 4;

  return Math.min(parsed, 32);
}

function stop(): void {
  process.exitCode = 1;
  process.stdin.destroy();
}

async function executeProductionTurn(
  runtime: ExecutionRuntime,
  writer: FrameWriter,
  command: StartCommand,
  signal: AbortSignal,
): Promise<void> {
  let failure: unknown;
  let failed = false;

  try {
    await runtime.execute(command, signal, {
      onEvent: (data) => writer.send({ type: 'event', id: command.id, data }),
      onTool: (data) => writer.send({ type: 'tool', id: command.id, data }),
      onUsage: (data) => writer.send({ type: 'usage', id: command.id, data }),
    });
  } catch (error) {
    failed = true;
    failure = error;
  }

  const status = signal.aborted ? 'cancelled' : failed ? 'failed' : 'completed';
  const legacyDemo = process.env.CODEBERG_DEMO_AGENT === '1' && command.messages === undefined && command.task === undefined;
  const reply: Reply = status === 'failed' && !legacyDemo
    ? { type: 'end', id: command.id, status, error: sanitizeError(failure) }
    : { type: 'end', id: command.id, status };

  await writer.send(reply);
}

/** Runs the framed stdio execution loop on the given streams (defaults to process stdio). */
export async function runWorker(options: WorkerOptions = {}): Promise<void> {
  const input = options.input ?? process.stdin;
  const output = options.output ?? process.stdout;
  const runtime = options.runtime ?? new WorkerRuntime();
  const slots = new ExecutionSlot(options.maxConcurrent ?? defaultConcurrency());
  const writer = new FrameWriter(output);
  const inflight = new Set<Promise<void>>();
  let gracefulShutdown = false;

  await writer.send({ type: 'ready' });

  try {
    for await (const command of commands(input)) {
      if (command.op === 'shutdown') {
        gracefulShutdown = true;
        slots.beginShutdown();
        break;
      }

      if (command.op === 'cancel') {
        slots.cancel(command.id);
        continue;
      }

      const lease = slots.start(command.id);
      if (!lease.ok) {
        await writer.send({ type: 'rejected', id: command.id, code: lease.code });
        continue;
      }

      const task = executeProductionTurn(runtime, writer, command, lease.signal)
        .finally(() => {
          lease.release();
          inflight.delete(task);
        });

      inflight.add(task);
    }
  } finally {
    if (!gracefulShutdown) slots.close();

    await Promise.allSettled([...inflight]);
    await runtime.close();
    await options.onShutdown?.();

    if (gracefulShutdown) {
      await writer.send({ type: 'shutdown' });
    }
  }
}

export function serveWorker(options: WorkerOptions = {}): void {
  process.stdout.on('error', stop);
  void runWorker(options).catch(stop);
}

/** Legacy single-factory demo entrypoint used by subagent fixtures. */
export function serve<Tools extends ToolSet>(createAgent: AgentFactory<Tools>): void {
  const runtime: ExecutionRuntime = {
    execute: async (command, signal, sinks) => {
      const prompt = command.prompt ?? '';
      const message: UIMessage = { id: String(command.id), role: 'user', parts: [{ type: 'text', text: prompt }] };
      await streamTurn(createAgent(prompt), [message], signal, (data) => sinks.onEvent(data));
    },
    close: async () => undefined,
  };

  if (process.env.CODEBERG_DEMO_AGENT !== '1') return stop();

  serveWorker({ maxConcurrent: 1, runtime });
}
