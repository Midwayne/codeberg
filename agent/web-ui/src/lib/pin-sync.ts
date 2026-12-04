/** One pin or unpin the user asked for, kept until the server answers it. */
export type PinChange = { messageId: string; pinned: boolean };

/**
 * A chat's pinned ids while pin saves may overlap. Each change shows at once; a failed
 * save rolls back only its own id, and the server's list replaces the local one only
 * when no other save is still pending, so a later optimistic pin never disappears.
 */
export class PinSync {
  ids: string[] = [];

  private pending = 0;
  private touched = false;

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
