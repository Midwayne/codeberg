import { lstatSync } from 'node:fs';
import type { Server } from 'node:http';
import { dirname, isAbsolute } from 'node:path';

export const HOST = '127.0.0.1';

// Darwin's sockaddr_un has 104 bytes including the terminator. Node can
// silently truncate longer paths, leaving the proxy unable to reach us.
const MAX_SOCKET_BYTES = 103;

export function listenWeb(server: Server, port: number, socket?: string): void {
  if (socket === undefined) {
    server.listen(port, HOST);

    return;
  }

  if (!isAbsolute(socket) || Buffer.byteLength(socket) > MAX_SOCKET_BYTES) {
    throw new Error('Use a short absolute path for the private web socket.');
  }

  const directory = lstatSync(dirname(socket));

  if (!directory.isDirectory() || directory.uid !== process.getuid?.() || (directory.mode & 0o077) !== 0) {
    throw new Error('Use an owner-only directory for the private web socket.');
  }

  server.listen(socket);
}

/** Both children must agree on ownership before accepting browser requests. */
export function webProtocol(args: string[]) {
  if (args[0] !== '--web-socket-v1') {
    if (args.includes('--tools-owner-v1')) throw new Error('Delegated Tools requires a private web socket.');

    return { socket: undefined, projects: false, catalog: false, writer: false } as const;
  }

  const [, socket, projects, catalog, writer, tools, ...unknown] = args;
  if (
    !socket ||
    (projects !== undefined && projects !== '--local-projects-v1') ||
    (catalog !== undefined && catalog !== '--model-catalog-v1') ||
    (writer !== undefined && writer !== '--model-writer-v1') ||
    (tools !== undefined && tools !== '--tools-owner-v1') ||
    unknown.length
  ) {
    throw new Error('Unsupported private web options. Update the launcher and agent together.');
  }

  const protocol = { socket, projects: Boolean(projects), catalog: Boolean(catalog), writer: Boolean(writer) };

  return tools ? { ...protocol, tools: true as const } : protocol;
}
