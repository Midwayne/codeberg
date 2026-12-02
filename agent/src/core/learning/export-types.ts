/** Every dataset that can be exported, as local JSONL. No imports: the web UI reads it too. */
export const EXPORT_TYPES = [
  'query-positive-negative',
  'openai-chat',
  'preference',
  'eval',
  'embedding',
  'knowledge',
] as const;

export type ExportType = (typeof EXPORT_TYPES)[number];
