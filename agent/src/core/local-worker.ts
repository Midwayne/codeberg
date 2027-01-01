import { promisify } from 'node:util';
import { execFile, spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { isAbsolute } from 'node:path';

const verified = new Map<string, Promise<void>>();

async function verify(binary: string) {
  try {
    const { stdout } = await promisify(execFile)(binary, ['--capabilities'], { timeout: 5000 });

    if (JSON.parse(stdout)?.agent_worker === 1) return;
  } catch {
    // Command and parse errors can include private paths or arbitrary output.
  }

  throw new Error('Cannot verify the local agent worker. Check permissions and update codeberg-d to match the agent.');
}

/** Share concurrent probes, but let a later request recover from a failed check. */
function ensureVerified(binary: string): Promise<void> {
  const cached = verified.get(binary);
  if (cached) return cached;

  const probe = verify(binary).catch((error) => {
    verified.delete(binary);
    throw error;
  });
  verified.set(binary, probe);

  return probe;
}

interface Pending {
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
}

/** A private line protocol over inherited pipes. Never retry an uncertain commit. */
export class LocalWorker {
  private connection?: ReturnType<typeof connect>;

  constructor(private readonly root: string, private readonly binary: string) {
    if (!isAbsolute(binary)) throw new Error('CODEBERG_AGENT_WORKER must be an absolute path to codeberg-d');
  }

  cancel() {
    this.connection?.close(new Error('Worker cancelled'));
  }

  async request<T>(input: object): Promise<T> {
    await ensureVerified(this.binary);

    const line = JSON.stringify(input) + '\n';
    this.connection ??= connect(this.root, this.binary, () => {
      this.connection = undefined;
    });

    return this.connection.send(line) as Promise<T>;
  }
}

function connect(root: string, binary: string, reset: () => void) {
  const child = spawn(binary, ['--agent-worker'], { cwd: root, stdio: ['pipe', 'pipe', 'inherit'] });
  const pending: Pending[] = [];
  let idle: NodeJS.Timeout | undefined;
  let closed = false;

  function close(error: Error) {
    if (closed) return;
    closed = true;
    clearTimeout(idle);
    reset();
    child.kill();
    for (const item of pending.splice(0)) item.reject(error);
  }

  child.on('error', close);
  child.stdin.on('error', close);
  child.on('close', () => close(new Error('Local agent worker closed')));
  createInterface({ input: child.stdout }).on('line', (line) => {
    try {
      const result = JSON.parse(line);
      const next = pending.shift();
      if (result.error) next?.reject(new Error(result.error));
      else next?.resolve(result.value);

      if (!pending.length) idle = setTimeout(() => {
        closed = true;
        reset();
        child.stdin.end();
      }, 1000);
    } catch {
      close(new Error('Invalid response from local agent worker'));
    }
  });

  return {
    close,
    send: (line: string) => new Promise<unknown>((resolve, reject) => {
      clearTimeout(idle);
      pending.push({ resolve, reject });
      child.stdin.write(line);
    }),
  };
}
