/** One pin or unpin the user asked for, kept until the server answers it. */
export type PinChange = { messageId: string; pinned: boolean };

/**
 * A chat's pinned ids while pin saves are in flight. Each change shows at once; a failed
 * save rolls back only its own id, and the server's list replaces the local one only
 * when no other save is still pending, so a later optimistic pin never disappears.
 * Saves go out one at a time, so the server applies them in the order they were made
 * and the last answer always reflects the last change.
 */
export class PinSync {
  ids: string[] = [];

  private pending = 0;
  private touched = false;
  private queue: Promise<unknown> = Promise.resolve();

  /** Runs a save after every earlier one has settled, whether it succeeded or failed. */
  enqueue<T>(save: () => Promise<T>): Promise<T> {
    const run = this.queue.then(save, save);

    this.queue = run.catch(() => undefined);

    return run;
  }

  /** Applies the chat's saved pins, unless the user already changed a pin. */
  loaded(ids: string[]): boolean {
    if (this.touched) return false;

    this.ids = ids;

    return true;
  }

  begin(messageId: string): PinChange {
    const change = { messageId, pinned: !this.ids.includes(messageId) };

    this.touched = true;
    this.pending += 1;
    this.apply(change);

    return change;
  }

  succeeded(serverIds: string[]): void {
    this.pending -= 1;

    if (this.pending === 0) this.ids = serverIds;
  }

  failed(change: PinChange): void {
    this.pending -= 1;
    this.apply({ messageId: change.messageId, pinned: !change.pinned });
  }

  private apply({ messageId, pinned }: PinChange): void {
    const others = this.ids.filter((id) => id !== messageId);

    this.ids = pinned ? [...others, messageId] : others;
  }
}
