import type { ToolLoopAgent, ToolSet, UIMessage } from 'ai';
import { streamTurn } from './stream.js';
import { commands, encode, type Reply } from './protocol.js';
import { ExecutionSlot } from './slot.js';

type AgentFactory<Tools extends ToolSet> = (prompt: string) => ToolLoopAgent<never, Tools>;

function stop(): void {
  process.exitCode = 1;
  process.stdin.destroy();
}

async function send(reply: Reply): Promise<void> {
  const frame = encode(reply);

  await new Promise<void>((resolve, reject) => {
    process.stdout.write(frame, (error) => {
      if (error) reject(error);
      else resolve();
    });
  });
}

async function execute<Tools extends ToolSet>(
  createAgent: AgentFactory<Tools>,
  id: number,
  prompt: string,
  signal: AbortSignal,
): Promise<void> {
  let failed = false;

  try {
    const message: UIMessage = { id: String(id), role: 'user', parts: [{ type: 'text', text: prompt }] };

    await streamTurn(createAgent(prompt), [message], signal, (data) => send({ type: 'event', id, data }));
  } catch {
    failed = true;
  }

  const status = signal.aborted ? 'cancelled' : failed ? 'failed' : 'completed';

  await send({ type: 'end', id, status });
}

async function main<Tools extends ToolSet>(createAgent: AgentFactory<Tools>): Promise<void> {
  if (process.env.CODEBERG_DEMO_AGENT !== '1') return stop();

  const slot = new ExecutionSlot();
  let active: Promise<void> | undefined;

  process.stdout.on('error', stop);
  await send({ type: 'ready' });

  try {
    for await (const command of commands(process.stdin)) {
      const { id } = command;

      if (command.op === 'cancel') {
        slot.cancel(id);
        continue;
      }

      const lease = slot.start(id);
      if (!lease.ok) {
        await send({ type: 'rejected', id, code: lease.code });
        continue;
      }

      // Keep reading control frames while the only admitted turn runs.
      active = execute(createAgent, id, command.prompt, lease.signal).catch(stop).finally(lease.release);
    }
  } finally {
    slot.close();
    await active;
  }
}

export function serve<Tools extends ToolSet>(createAgent: AgentFactory<Tools>): void {
  void main(createAgent).catch(stop);
}
