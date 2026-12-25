import { appendFileSync, mkdirSync } from 'node:fs';
import { appendFile, mkdir } from 'node:fs/promises';
import { dirname } from 'node:path';

/**
 * Buffered, asynchronous appends for log files, so writing a log line never
 * blocks the event loop. Lines for one file keep their order, and anything
 * still buffered is written synchronously when the process exits.
 */
const pending = new Map<string, string[]>();
const created = new Set<string>();
let flushing: Promise<void> | undefined;

export function appendLogLine(path: string, line: string): void {
  const lines = pending.get(path);

  if (lines) {
    lines.push(line);
  } else {
    pending.set(path, [line]);
  }

  flushing ??= Promise.resolve().then(writePending);
}

/** Resolves once every line appended so far is on disk. */
export async function flushLogs(): Promise<void> {
  while (flushing) await flushing;
}

async function writePending(): Promise<void> {
  try {
    while (pending.size > 0) {
      const batch = [...pending];
      pending.clear();

      await Promise.all(batch.map(([path, lines]) => writeFile(path, lines.join(''))));
    }
  } finally {
    flushing = undefined;
  }
}

async function writeFile(path: string, text: string): Promise<void> {
  try {
    const directory = dirname(path);

    if (!created.has(directory)) {
      await mkdir(directory, { recursive: true, mode: 0o700 });
      created.add(directory);
    }

    await appendFile(path, text, { mode: 0o600 });
  } catch (error) {
    console.error(`cannot write log ${path}:`, error);
  }
}

function writePendingSync(): void {
  for (const [path, lines] of pending) {
    try {
      mkdirSync(dirname(path), { recursive: true, mode: 0o700 });
      appendFileSync(path, lines.join(''), { mode: 0o600 });
    } catch (error) {
      console.error(`cannot write log ${path}:`, error);
    }
  }

  pending.clear();
}

process.on('exit', writePendingSync);
