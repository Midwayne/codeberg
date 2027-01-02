export const CHAT_ACTIONS_STORAGE_KEY = 'codeberg.chat-actions';

/* The choice made on this page, used when browser storage cannot keep it. */
let pageChoice: boolean | undefined;

/** The floating chat actions start shown unless this browser, or this page, collapsed them. */
export function loadChatActionsOpen(): boolean {
  try {
    const stored = localStorage.getItem(CHAT_ACTIONS_STORAGE_KEY);

    return stored === null ? (pageChoice ?? true) : stored !== 'collapsed';
  } catch {
    return pageChoice ?? true;
  }
}

export function saveChatActionsOpen(open: boolean): void {
  pageChoice = open;

  try {
    localStorage.setItem(CHAT_ACTIONS_STORAGE_KEY, open ? 'shown' : 'collapsed');
  } catch {
    /* pageChoice keeps the choice for this page when browser storage is unavailable. */
  }
}
