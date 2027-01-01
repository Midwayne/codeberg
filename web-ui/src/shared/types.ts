export interface SearchResult {
  id: number;
  /** Repo key the hit came from (multi-repo runs); "" or absent on older daemons.
   *  Chunk ids are only unique per repo, so identity is (repo, id). */
  repo?: string;
  path: string;
  symbol: string;
  start_line: number;
  end_line: number;
  score: number;
  snippet: string;
}

/** Standardized reasoning efforts plus `max`, which OpenAI Responses gateways
 *  accept via providerOptions.openai.reasoningEffort. */
export const REASONING_EFFORTS = [
  'provider-default',
  'none',
  'minimal',
  'low',
  'medium',
  'high',
  'xhigh',
  'max',
] as const;

export type ReasoningEffort = (typeof REASONING_EFFORTS)[number];
