import { HttpError } from '../../http-error.js';
import { writeModuleLog } from '../../module-log.js';
import type { RepositoryVersion } from '../types.js';
import { CodebaseLearningsStore } from './store.js';
import type { CodebaseLearningsRecord, CodebaseLearningsStatus, CodebaseStudyRuntime } from './types.js';

/** A changed codebase is studied again at most this often. */
const RESTUDY_MS = 24 * 60 * 60_000;

/** A failed study is retried after this, not on every background tick. */
const RETRY_MS = 6 * 60 * 60_000;

/** Characters of notes a chat receives. */
const CONTEXT_CHARS = 24_000;

export interface CodebaseLearningsOptions {
  root: string;
  runtime?: CodebaseStudyRuntime;
  /** Learning on and the Codebase learnings switch on: notes reach chats. */
  active: () => boolean;
  /** Whether a study may run now, e.g. not during maintenance; defaults to `active`. */
  canStudy?: () => boolean;
  repositories?: () => Promise<RepositoryVersion[]>;
}

/**
 * Proactive study of a project's code before questions arrive. Opt-in per
 * project; the notes reach chats as context and are refreshed when the
 * code moves.
 */
export class CodebaseLearnings {
  private readonly store: CodebaseLearningsStore;
  private running?: { promise: Promise<void>; controller: AbortController };

  /** Counts started studies, so a stopped one knows whether a newer one has begun. */
  private started = 0;

  /** Changes whenever saved notes change, so chats rebuild their prompt. */
  revision = 0;

  constructor(private readonly options: CodebaseLearningsOptions) {
    this.store = new CodebaseLearningsStore(options.root);
  }

  get available(): boolean {
    return Boolean(this.options.runtime);
  }

  async status(): Promise<CodebaseLearningsStatus> {
    const record = await this.store.read();
    const status = this.running ? 'studying' : settled(record);

    return { ...record, status, available: this.available, active: this.options.active() };
  }

  /** Study now, from Settings. Runs at most one study at a time. */
  async request(): Promise<CodebaseLearningsStatus> {
    if (!this.available) throw new HttpError(409, 'Codebase studies need the Codeberg app and a learning model.');
    if (!this.options.active()) throw new HttpError(409, 'Turn on Codebase learnings first.');
    if (!this.canStudy()) throw new HttpError(409, 'Try again once learning maintenance finishes.');

    this.start();

    return this.status();
  }

  /** From the learning background tick: study when there are no notes, or the code moved. */
  async scheduleIfDue(now = Date.now()): Promise<void> {
    if (!this.available || !this.canStudy() || this.running) return;

    const record = await this.store.read();
    if (await this.due(record, now)) this.start();
  }

  /** The notes for a chat's context, or '' when off or not studied yet. */
  async context(): Promise<string> {
    if (!this.options.active()) return '';

    const record = await this.store.read();
    if (!record.notes) return '';

    return contextBlock(record);
  }

  /**
   * Abort a running study. It no longer counts as running, so a new one can start at once.
   * Resolves once the stopped study has finished winding down (its last write is on disk);
   * callers that only need it stopped can ignore the promise.
   */
  stop(): Promise<void> {
    const winding = this.running?.promise ?? Promise.resolve();

    this.running?.controller.abort();
    this.running = undefined;

    return winding;
  }

  private canStudy(): boolean {
    return this.options.active() && (this.options.canStudy?.() ?? true);
  }

  private async due(record: CodebaseLearningsRecord, now: number): Promise<boolean> {
    if (record.status === 'failed' && now - Date.parse(record.updated_at) < RETRY_MS) return false;
    if (!record.notes || !record.studied_at) return true;

    if (now - Date.parse(record.studied_at) < RESTUDY_MS) return false;

    const current = await this.options.repositories?.() ?? [];

    return versionKey(current) !== versionKey(record.repositories ?? []);
  }

  private start(): void {
    if (this.running) return;

    const controller = new AbortController();
    const run = ++this.started;

    // A disk error while saving must never become an unhandled rejection that stops the app.
    const promise = this.study(controller.signal, run)
      .catch((error: unknown) => writeModuleLog('learning-agent', 'codebase_study_save_failed', { error: String(error) }))
      .finally(() => {
        if (this.running?.controller === controller) this.running = undefined;
      });

    this.running = { promise, controller };
  }

  private async study(signal: AbortSignal, run: number): Promise<void> {
    const previous = await this.store.read();
    const started = Date.now();

    try {
      await this.store.write({ ...previous, status: 'studying', updated_at: new Date().toISOString(), error: undefined });
      const repositories = await this.options.repositories?.() ?? [];
      const result = await this.options.runtime!.study(signal);

      // Stopped just as it finished: a stopped study saves nothing.
      signal.throwIfAborted();

      await this.store.write({ status: 'ready', updated_at: new Date().toISOString(), studied_at: new Date().toISOString(),
        repositories, notes: result.notes, files: result.files, output_tokens: result.outputTokens, model: result.model });
      this.revision++;
      writeModuleLog('learning-agent', 'codebase_study_completed', { duration_ms: Date.now() - started, output_tokens: result.outputTokens });
    } catch (error) {
      if (signal.aborted) return this.stopped(previous, run);

      await this.store.write({ ...previous, status: 'failed', updated_at: new Date().toISOString(), error: String(error) });
      writeModuleLog('learning-agent', 'codebase_study_failed', { duration_ms: Date.now() - started, error: String(error) });
    }
  }

  /**
   * Stopped (shutdown or opt-out) is not a failure: put back the earlier
   * record so a study can run soon. A study started since owns the record,
   * running or finished, so a slow-to-stop study must not overwrite it.
   */
  private async stopped(previous: CodebaseLearningsRecord, run: number): Promise<void> {
    if (run !== this.started) return;

    await this.store.write({ ...previous, status: settled(previous) });
  }
}

/** A saved 'studying' outlives a restart or a stop; with no study running it reads as its last outcome. */
function settled(record: CodebaseLearningsRecord): CodebaseLearningsRecord['status'] {
  if (record.status !== 'studying') return record.status;

  return record.notes ? 'ready' : 'idle';
}

function versionKey(repositories: readonly RepositoryVersion[]): string {
  return JSON.stringify(repositories.map(({ path, commit }) => [path, commit ?? '']).sort());
}

function contextBlock(record: CodebaseLearningsRecord): string {
  const commits = (record.repositories ?? []).map((repo) => `${repo.path}@${(repo.commit ?? 'unknown').slice(0, 12)}`).join(', ');
  const notes = record.notes!.length > CONTEXT_CHARS ? `${record.notes!.slice(0, CONTEXT_CHARS)}\n[notes cut]` : record.notes!;

  return [
    `<codebase_learnings studied_at="${record.studied_at ?? ''}" code="${commits}">`,
    'Notes from a background study of this project\'s code, written before your question. They can be out of date:',
    'use them to know where to look, and check the current code before relying on a detail.',
    '',
    notes,
    '</codebase_learnings>',
  ].join('\n');
}
