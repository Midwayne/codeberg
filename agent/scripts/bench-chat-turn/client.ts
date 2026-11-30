import { fork } from 'node:child_process';
import { performance } from 'node:perf_hooks';

import { saveSession, setSessionModel } from '../../web-ui/src/lib/sessions.js';
import { RunTransport } from '../../web-ui/src/sessions/run-transport.js';
import { createWorkspaceChat } from '../../web-ui/src/sessions/workspace-chat.js';

/*
 * One trial: the real browser chat code sends `turns` follow-ups to a real server
 * whose chat already holds `historySize` messages. Reports per-turn medians.
 */
const [serverPath, historyArg, turnsArg] = process.argv.slice(2);
const historySize = Number(historyArg);
const turns = Number(turnsArg ?? 5);

const server = fork(serverPath!, [String(historySize)], { stdio: ['ignore', 'ignore', 'inherit', 'ipc'] });
server.on('exit', (code) => {
  if (code) process.exit(code);
});
const { port } = await reply<{ port: number }>('ready');

const traffic = { bytes: 0, requests: [] as string[], pending: 0 };
const api: typeof fetch = async (input, init) => {
  const body = typeof init?.body === 'string' ? init.body : '';
  traffic.bytes += Buffer.byteLength(body);
  traffic.requests.push(`${init?.method ?? 'GET'} ${new URL(String(input), 'http://x').pathname}`);
  traffic.pending++;

  try {
    return await fetch(new URL(String(input), `http://127.0.0.1:${port}`), init);
  } finally {
    traffic.pending--;
  }
};

process.on('uncaughtException', (error) => {
  console.error(error);
  server.kill();
  process.exit(1);
});

const record = await (await api('/api/sessions/chat')).json() as { messages: never[]; title: string; serverRunId?: string };
const workspace = createWorkspaceChat({
  id: 'chat',
  messages: record.messages,
  title: record.title,
  // Opened as chat-resume.ts opens a saved chat.
  origin: { saved: true, serverRun: Boolean(record.serverRunId) },
  persist: (save) => saveSession(save, api),
  persistModel: (choice) => setSessionModel('chat', choice, api),
  transport: new RunTransport(api),
  serverOwned: true,
});

const samples: { wallMs: number; clientCpuMs: number; serverCpuMs: number; uploadBytes: number; requests: string[] }[] = [];

for (let turn = 0; turn < turns; turn++) {
  traffic.bytes = 0;
  traffic.requests = [];
  const serverStart = await serverCpu();
  const cpuStart = process.cpuUsage();
  const start = performance.now();

  await workspace.chat.sendMessage({ text: `Follow-up ${turn}: what calls authenticate?` });
  await idle();

  const wallMs = performance.now() - start;
  const cpu = process.cpuUsage(cpuStart);
  await new Promise((resolve) => setTimeout(resolve, 50));

  samples.push({
    wallMs,
    clientCpuMs: (cpu.user + cpu.system) / 1000,
    serverCpuMs: (await serverCpu()) - serverStart,
    uploadBytes: traffic.bytes,
    requests: [...traffic.requests],
  });
}

const saved = await (await api('/api/sessions/chat')).json() as { messages: unknown[] };
if (saved.messages.length !== historySize + turns * 2) throw new Error(`saved ${saved.messages.length} messages`);
if (JSON.stringify(saved.messages) !== JSON.stringify(workspace.chat.messages)) throw new Error('browser and server transcripts differ');

server.send({ type: 'stop' });
console.log(JSON.stringify({ historySize, turns, median: medians(samples), requests: samples.at(-1)!.requests }));

/** Waits until no request the chat issued is still in flight. */
async function idle() {
  do await new Promise((resolve) => setTimeout(resolve, 5));
  while (traffic.pending > 0);
}

async function serverCpu(): Promise<number> {
  server.send({ type: 'cpu' });

  return (await reply<{ ms: number }>('cpu')).ms;
}

function reply<T>(type: string): Promise<T> {
  return new Promise((resolve) => {
    const listen = (message: { type: string } & T) => {
      if (message.type !== type) return;

      server.off('message', listen);
      resolve(message);
    };
    server.on('message', listen);
  });
}

function medians(rows: typeof samples) {
  const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)]!;
  const keys = ['wallMs', 'clientCpuMs', 'serverCpuMs', 'uploadBytes'] as const;

  return Object.fromEntries(keys.map((key) => [key, Number(median(rows.map((row) => row[key])).toFixed(1))]));
}
