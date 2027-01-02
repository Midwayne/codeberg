import { contextDemoResponse } from './context';
import { pinsDemoResponse } from './pins';
import { canvas, example, extensions, learning, models, projects, review } from './fixtures';
import { resourceReport, usageReport } from './reports';
import { scheduleDemoResponse } from './schedules';
import { sourceDemoResponse } from './sources';
import { themeDemoResponse } from './themes';
import { transcriptChat, transcriptSession } from './transcript';
import { updateDemoResponse } from './update';

/** Only the demo entry installs this transport; real UI builds use the server. */
export function installDemoApi(delay: number, learningWorking = false): void {
  learningStatus.working = learningWorking;

  const original = globalThis.fetch;
  const demoFetch: typeof fetch = async (input, init) => {
    const url = new URL(input instanceof Request ? input.url : String(input), location.origin);
    if (url.origin !== location.origin || !url.pathname.startsWith('/api/')) return original(input, init);

    const signal = init?.signal ?? (input instanceof Request ? input.signal : undefined);
    await waitForDemo(delay, signal);

    return demoResponse(url, init);
  };
  globalThis.fetch = demoFetch;
  import.meta.hot?.dispose(() => {
    globalThis.fetch = original;
  });
}

function demoResponse(url: URL, init?: RequestInit): Response {
  const chatResource = contextDemoResponse(url, init) ?? pinsDemoResponse(url, init);
  if (chatResource) return chatResource;

  const transcript = transcriptResponse(url, init);
  if (transcript) return transcript;

  const schedule = scheduleDemoResponse(url, init);
  if (schedule) return schedule;

  const theme = themeDemoResponse(url, init);
  if (theme) return theme;

  const source = sourceDemoResponse(url) ?? extensionToggleResponse(url, init) ?? updateDemoResponse(url, init);
  if (source) return source;

  const body = typeof init?.body === 'string' ? JSON.parse(init.body) : {};
  const routes: Record<string, unknown> = {
    '/api/projects': projects,
    '/api/project/status': { ready: true, chunks: 240 },
    '/api/meta': { title: 'Demo model', capabilities: { learning: true } },
    '/api/models': models,
    '/api/learning/settings': learning,
    '/api/learning/status': learningStatus,
    '/api/learning/dreaming': { reports: [], jobs: [], canGenerate: false },
    '/api/learning/codebase': { status: 'idle', updated_at: '', available: false, active: false },
    '/api/learning/review': review,
    '/api/learning/review/example': example,
    '/api/extensions': extensions,
    '/api/commands': [],
    '/api/sessions': [],
    '/api/settings/canvas': canvas,
    '/api/settings/tools': toolSettings,
    '/api/settings/resources': resourceReport(),
    '/api/settings/usage': usageReport(url),
    '/api/settings/cleanup': init?.method === 'POST'
      ? { deleted: 3, failed: 0, bytesFreed: 1024, deletedChatIds: [] }
      : { categories: ['chats', 'training', 'knowledge'].map((category) => ({ category, count: 3, bytes: 1024 })) },
  };
  const value = routes[url.pathname];
  if (value !== undefined) {
    if (init?.method === 'PUT' && typeof value === 'object' && value !== null) Object.assign(value, body);
    if (value === toolSettings) toolSettings.status = toolSettings.webSearch ? 'ready' : 'disabled';

    return Response.json(value);
  }
  if (url.pathname.startsWith('/api/sessions/') && init?.method) return Response.json({});

  return new Response('This action is unavailable in the motion demo.', { status: 404 });
}

/** Turning a demo MCP server or skill on or off flips it in the fixture. */
function extensionToggleResponse(url: URL, init?: RequestInit): Response | undefined {
  if (url.pathname !== '/api/extensions' || init?.method !== 'PATCH') return;

  const body = JSON.parse(String(init.body)) as { kind?: string; name: string; enabled: boolean };
  const entries: { name: string; enabled: boolean }[] = body.kind === 'skill' ? extensions.skills : extensions.mcps;
  const entry = entries.find(({ name }) => name === body.name);
  if (entry) entry.enabled = body.enabled;

  return Response.json({ ok: true });
}

/** The transcript chat opens with a finished, tool-backed answer. */
function transcriptResponse(url: URL, init?: RequestInit): Response | undefined {
  if (init?.method || url.pathname !== `/api/sessions/${transcriptChat.id}`) return;

  return Response.json(transcriptSession());
}

/* Working shows the header's learning indicator; the demo bar toggles it. */
const learningStatus = { working: false, active: 0 };

const toolSettings = { webSearch: false, browserUse: false, browserVision: false, proactive: false, allowed: true, provider: 'managed', status: 'disabled' };

function waitForDemo(delay: number, signal?: AbortSignal | null): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) return reject(signal.reason);

    const finish = () => {
      signal?.removeEventListener('abort', abort);
      resolve();
    };
    const timer = setTimeout(finish, delay);
    const abort = () => {
      clearTimeout(timer);
      signal?.removeEventListener('abort', abort);
      reject(signal?.reason ?? new DOMException('Aborted', 'AbortError'));
    };
    signal?.addEventListener('abort', abort, { once: true });
  });
}
