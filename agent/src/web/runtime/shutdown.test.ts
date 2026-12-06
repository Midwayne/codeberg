import type { Server } from 'node:http';
import { afterEach, expect, it, vi } from 'vitest';

vi.mock('../../core/browser/sessions.js', () => ({ closeBrowserSessions: async () => undefined }));
vi.mock('../../core/module-log.js', () => ({ writeModuleLog: () => undefined }));

const { installShutdown, SHUTDOWN_LIMIT_MS } = await import('./shutdown.js');

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
});

const closes = { close: (done: () => void) => done() } as unknown as Server;

function install(env: NodeJS.ProcessEnv = {}, server = closes) {
  const handlers = new Map<string, () => void>();
  vi.spyOn(process, 'on').mockImplementation(((event: string, handler: () => void) => {
    handlers.set(event, handler);

    return process;
  }) as typeof process.on);
  vi.spyOn(process, 'once').mockImplementation((() => process) as typeof process.once);
  const exit = vi.spyOn(process, 'exit').mockImplementation((() => undefined) as typeof process.exit);

  installShutdown(server, [], env);

  return { handlers, exit };
}

it('finishes one graceful shutdown when SIGTERM arrives twice', async () => {
  const { handlers, exit } = install();

  handlers.get('SIGTERM')!();
  handlers.get('SIGTERM')!();

  // The repeat must not cut the shutdown short; only its end exits.
  expect(exit).not.toHaveBeenCalled();
  await vi.waitFor(() => expect(exit).toHaveBeenCalledOnce());
  expect(exit).toHaveBeenCalledWith(143);
});

it('shuts down on a closed terminal, unless the launcher runs under nohup', async () => {
  const { handlers, exit } = install();

  handlers.get('SIGHUP')!();
  await vi.waitFor(() => expect(exit).toHaveBeenCalledWith(129));

  vi.restoreAllMocks();
  const nohup = install({ CODEBERG_HANGUP_IGNORED: '1' });

  // Node does not keep nohup's ignore, so a handler must absorb the hangup.
  nohup.handlers.get('SIGHUP')!();
  await new Promise((resolve) => setTimeout(resolve, 10));
  expect(nohup.exit).not.toHaveBeenCalled();
});

it('exits after its time limit when a graceful shutdown hangs', async () => {
  vi.useFakeTimers();
  const hangs = { close: () => undefined } as unknown as Server;
  const { handlers, exit } = install({}, hangs);

  handlers.get('SIGTERM')!();
  await vi.advanceTimersByTimeAsync(SHUTDOWN_LIMIT_MS - 1);
  expect(exit).not.toHaveBeenCalled();

  await vi.advanceTimersByTimeAsync(1);
  expect(exit).toHaveBeenCalledWith(143);
});
