import { DefaultChatTransport, type ChatTransport, type UIMessage } from 'ai';
import type { Chat } from '@ai-sdk/react';
import { reconnectingStream, resumeWithoutAbortError, retryAdmission } from './run-reconnect';
import { jsonInit } from '@/shared/api/http';
import { runRequestBody, runStatusUrl, runStreamUrl } from './run-request';

type Submission = Parameters<ChatTransport<UIMessage>['sendMessages']>[0];

/** Request identity belongs to a submission; cancelling a subscription never sends Stop. */
export class RunTransport implements ChatTransport<UIMessage> {
  private readonly delegate: DefaultChatTransport<UIMessage>;
  private runId?: string;
  private requestId?: string;
  private after = 0;
  private opening?: Promise<unknown>;
  private signal?: AbortSignal;
  private resumed?: AbortController;
  private messages?: () => UIMessage[];
  private serverHistory?: () => boolean;
  private submission?: Submission;
  private replaying = false;

  constructor(private readonly api: typeof fetch = fetch,
    private readonly wait = () => new Promise<void>((resolve) => setTimeout(resolve, 500))) {
    this.delegate = new DefaultChatTransport({ api: '/api/chat', fetch: async (input, init) => {
      const response = await this.api(input, { ...init, signal: this.signal ?? init?.signal });
      const runId = response.headers.get('x-codeberg-run');
      if (runId) this.runId = runId;

      return response;
    }, prepareReconnectToStreamRequest: ({ id }) => ({ api: runStreamUrl(id, this.runId, this.after) }),
    prepareSendMessagesRequest: (request) => ({ body: runRequestBody(request, this.serverHistory?.() === true) }) });
  }

  sendMessages: ChatTransport<UIMessage>['sendMessages'] = async (request) => {
    if (this.replaying) return this.replayStream(request);

    this.signal = request.abortSignal;
    this.after = 0;
    this.runId = undefined;
    this.requestId = crypto.randomUUID();
    const body = { ...request.body, requestId: this.requestId };
    this.submission = { ...request, messages: structuredClone(request.messages), body: structuredClone(body) };

    return this.admit(request.abortSignal);
  };

  reconnectToStream: ChatTransport<UIMessage>['reconnectToStream'] = async (request) => {
    // The SDK does not supply an abort signal when resuming a saved run.
    this.resumed = new AbortController();
    const signal = this.resumed.signal;
    this.signal = signal;
    return resumeWithoutAbortError(signal, async () => {
      const state = await this.prepareResume(request.chatId);
      if (state === 'missing' && !this.runId && this.submission) return this.admit(signal);
      if (state !== 'resume') return null;

      const stream = await this.delegate.reconnectToStream(request);

      return stream ? this.follow(stream, request.chatId, signal) : null;
    });
  };

  /** `serverHistory`: the server owns this chat's saved history, so requests can omit what it already has. */
  bindMessages(read: () => UIMessage[], serverHistory?: () => boolean): void {
    this.messages = read;
    this.serverHistory = serverHistory;
  }

  /** An idle history reload must discover the latest server run from its chat ID. */
  reset(): void {
    this.runId = undefined;
    this.requestId = undefined;
    this.after = 0;
    this.opening = undefined;
    this.signal = undefined;
    this.resumed = undefined;
    this.submission = undefined;
    this.replaying = false;
  }

  get isReplaying(): boolean {
    return this.replaying;
  }

  /** The server accepted the current turn as a run, which saves the transcript itself. */
  get accepted(): boolean { return this.runId !== undefined; }

  private async prepareResume(chatId: string): Promise<'missing' | 'idle' | 'resume'> {
    const response = await this.api(this.statusUrl(chatId));
    if (response.status === 404) return 'missing';
    if (!response.ok) throw new Error('Could not reconnect to the search. Try again.');

    const run = await response.json() as { id: string; status: string; requestId?: string; messageId?: string; eventCount: number };
    this.checkOwnership(run);
    const fresh = !this.runId;
    if (run.status !== 'running' && this.messages?.().at(-1)?.id === run.messageId
      && (fresh || this.after >= run.eventCount)) return 'idle';

    if (fresh) {
      this.runId = run.id;
      this.after = 0;
    }

    return 'resume';
  }

  async stop(chatId: string): Promise<void> {
    this.resumed?.abort();
    await this.opening?.catch(() => undefined);
    const stop = this.runId ? { runId: this.runId } : { requestId: this.requestId };
    const response = await this.api(`/api/chat/${encodeURIComponent(chatId)}/stop`, jsonInit('POST', stop));
    if (!response.ok) throw new Error('Could not stop the server search. Reconnect and try Stop again.');
  }

  async retry(chat: Pick<Chat<UIMessage>, 'id' | 'messages' | 'resumeStream' | 'regenerate'>): Promise<void> {
    const response = await this.api(this.statusUrl(chat.id));
    if (response.status === 404 && !this.runId && this.submission) {
      await chat.resumeStream();
      return;
    }
    if (!response.ok) throw new Error('Could not read the search status. Reload this chat.');

    const run = await response.json() as { id: string; status: string; requestId?: string };
    this.checkOwnership(run);
    if (run.status === 'running' || run.status === 'completed') {
      this.runId = run.id;
      await this.replay(chat);
    } else {
      this.after = 0;
      await chat.regenerate();
    }
  }

  /** Regenerate resets SDK parser state; its transport request only replays the saved run. */
  private async replay(chat: Pick<Chat<UIMessage>, 'messages' | 'regenerate'>): Promise<void> {
    const messages = chat.messages;
    this.replaying = true;
    try {
      await chat.regenerate();
    } finally {
      this.replaying = false;
      // Keep the previous partial answer if opening the replay failed before any events.
      if (chat.messages.length < messages.length) chat.messages = messages;
    }
  }

  private async replayStream(request: Submission) {
    this.signal = request.abortSignal;
    this.after = 0;
    const stream = await this.delegate.reconnectToStream({ chatId: request.chatId });
    if (!stream) throw new Error('Search run is unavailable. Reload the chat.');

    return this.follow(stream, request.chatId, request.abortSignal);
  }

  /** Replace partial client state only after its stopped subscription has settled. */
  async synchronize(chat: Pick<Chat<UIMessage>, 'id' | 'messages'>): Promise<void> {
    const response = await this.api(`/api/sessions/${encodeURIComponent(chat.id)}`);
    if (!response.ok) throw new Error('Search stopped, but its saved history could not be loaded. Retry before continuing.');

    const record = await response.json() as { messages: UIMessage[] };
    chat.messages = record.messages;
  }

  private async admit(signal?: AbortSignal) {
    if (!this.submission) throw new Error('No pending submission. Reload this chat.');

    const request = { ...this.submission, abortSignal: signal };
    const opening = retryAdmission(() => this.delegate.sendMessages(request), this.wait, signal);
    this.opening = opening;
    const stream = await opening;

    return this.follow(stream, request.chatId, signal);
  }

  private statusUrl(chatId: string): string {
    return runStatusUrl(chatId, this.runId, this.requestId);
  }

  private checkOwnership(run: { requestId?: string }): void {
    if (this.requestId && !this.runId && run.requestId !== this.requestId) {
      throw new Error('Chat changed in another tab. Reload it before continuing.');
    }
  }

  private follow(stream: ReadableStream<import('ai').UIMessageChunk>, chatId: string, signal?: AbortSignal) {
    return reconnectingStream(stream, { signal, wait: this.wait, consumed: () => {
      this.after++;
    },
      reconnect: () => this.delegate.reconnectToStream({ chatId }),
    });
  }
}
