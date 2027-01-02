/**
 * Self-description of a hook's slash command, surfaced to UIs for autocomplete
 * and on-hover help.
 */
export interface PromptCommand {
  /** The slash token that triggers the hook, e.g. "/enhance". */
  trigger: string;
  /** Short label for the autocomplete row. */
  title: string;
  /** One-line summary shown inline in the row. */
  summary: string;
  /** Longer explanation shown on hover / in the menu's detail area. */
  description: string;
  /** Optional argument placeholder, e.g. "<request>". */
  argHint?: string;
}
