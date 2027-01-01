import { join } from 'node:path';
import type { UIMessage, UIMessageChunk } from 'ai';

import { closeBrowserSessions } from '../core/browser/sessions.js';
import { chatScope } from '../core/chat-scope.js';
import { flushLogs } from '../core/log-writer.js';
import { codebergHome } from '../core/paths.js';
import { projectDataHome } from '../core/projects.js';
import { toolJournal, type ToolJournalContext, type ToolObservation } from '../core/runs/tools.js';
import { createWebModelPool, type ModelAgentPool } from '../web/model-selection/runtime.js';
import { demoAgent, demoProductionAgent } from './demo.js';
import { streamTurn } from './stream.js';
import { executeTask } from './tasks.js';
import type { StartCommand, UsageMetric } from './types.js';
import { createStepUsageReporter, emitBrowserUsage, emitDecisionUsage, turnUsage } from './usage.js';

export interface TurnSinks {
  onEvent: (chunk: unknown) => Promise<void>;
  onTool: (entry: ToolObservation) => Promise<void>;
  onUsage: (metric: UsageMetric) => Promise<void>;
}

export interface ExecutionRuntime {
  execute(command: StartCommand, signal: AbortSignal, sinks: TurnSinks): Promise<void>;
  close(): Promise<void>;
}

/** Owns pooled project agents and executes production turns, demo turns, and auxiliary tasks. */
export class WorkerRuntime implements ExecutionRuntime {
  private readonly pools = new Map<string, ModelAgentPool>();

  async execute(command: StartCommand, signal: AbortSignal, sinks: TurnSinks): Promise<void> {
    if (command.task) {
      await executeTask(command.task, signal, { emit: sinks.onEvent, onUsage: sinks.onUsage });

      return;
    }

    if (process.env.CODEBERG_DEMO_AGENT === '1') {
      await this.executeDemo(command, signal, sinks);

      return;
    }

    await this.executeProduction(command, signal, sinks);
  }

  async close(): Promise<void> {
    const pools = [...this.pools.values()];
    this.pools.clear();

    await Promise.allSettled(pools.map((pool) => pool.close()));
    await closeBrowserSessions();
    await flushLogs();
  }

  private async executeDemo(command: StartCommand, signal: AbortSignal, sinks: TurnSinks): Promise<void> {
    if (command.messages === undefined && command.prompt !== undefined) {
      const message: UIMessage = { id: String(command.id), role: 'user', parts: [{ type: 'text', text: command.prompt }] };
      await streamTurn(demoAgent(), [message], signal, (chunk) => sinks.onEvent(chunk));

      return;
    }

    const messages = resolveMessages(command);
    const onStepEnd = createStepUsageReporter(command, sinks.onUsage);

    await runWithToolJournal(sinks.onTool, () =>
      streamTurn(demoProductionAgent(), messages, signal, (chunk: UIMessageChunk) => sinks.onEvent(chunk), onStepEnd));
  }

  private async executeProduction(command: StartCommand, signal: AbortSignal, sinks: TurnSinks): Promise<void> {
    const selection = command.selection;
    if (!selection) throw new Error('Choose a chat model first.');

    const messages = resolveMessages(command);
    const pool = this.poolFor(command);
    const release = pool.retain(selection);
    const onStepEnd = createStepUsageReporter(command, sinks.onUsage);
    const scopeDir = chatScopeDir(command);

    const run = () => turnUsage.run(sinks.onUsage, () =>
      runWithToolJournal(sinks.onTool, async () => {
        const agent = await pool.forSelection(selection);
        await streamTurn(agent, messages, signal, (chunk: UIMessageChunk) => sinks.onEvent(chunk), onStepEnd);
      }));

    try {
      await (scopeDir ? chatScope.run(scopeDir, run) : run());
    } finally {
      await release();
    }
  }

  private poolFor(command: StartCommand): ModelAgentPool {
    const home = command.home ?? codebergHome(process.env);
    const projectId = command.projectId ?? 'default';
    const baseDaemon = (command.daemonUrl ?? process.env.CODEBERG_DAEMON_URL ?? 'http://127.0.0.1:8080').replace(/\/$/, '');
    const daemonUrl = command.projectId && !baseDaemon.endsWith(`/projects/${command.projectId}`)
      ? `${baseDaemon}/projects/${command.projectId}`
      : baseDaemon;
    const key = JSON.stringify([home, projectId, daemonUrl]);
    const existing = this.pools.get(key);
    if (existing) return existing;

    const env = buildTurnEnv(home, command.projectId);
    const pool = createWebModelPool(
      daemonUrl,
      false,
      env,
      undefined,
      emitDecisionUsage,
      emitBrowserUsage,
    );

    this.pools.set(key, pool);

    return pool;
  }
}

function resolveMessages(command: StartCommand): UIMessage[] {
  if (command.messages) return command.messages;

  return [{ id: String(command.id), role: 'user', parts: [{ type: 'text', text: command.prompt ?? '' }] }];
}

function chatScopeDir(command: StartCommand): string | undefined {
  if (!command.chatId) return undefined;

  const home = command.home ?? codebergHome(process.env);
  const root = command.projectId ? projectDataHome(home, command.projectId) : home;

  return join(root, 'web-sessions', command.chatId);
}

function buildTurnEnv(home: string, projectId?: string): NodeJS.ProcessEnv {
  const env: NodeJS.ProcessEnv = { ...process.env, CODEBERG_HOME: home };

  if (projectId) {
    const projectHome = projectDataHome(home, projectId);
    env.CODEBERG_PROJECT_ID = projectId;
    env.CODEBERG_PROJECT_HOME = projectHome;
    env.CODEBERG_LOG_DIR = join(projectHome, 'logs');
  }

  return env;
}

async function runWithToolJournal(
  onTool: (entry: ToolObservation) => Promise<void>,
  fn: () => Promise<void>,
): Promise<void> {
  const context: ToolJournalContext = {
    pending: new Set(),
    append: onTool,
  };

  try {
    await toolJournal.run(context, fn);
  } finally {
    await Promise.allSettled([...context.pending]);
  }
}
