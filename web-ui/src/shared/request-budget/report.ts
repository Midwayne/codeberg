/** Estimated tokens for each kind of content in one model request. */
export interface ContextBreakdown {
  /** The stable system prompt: rules, tool guide, and tool-family sections. */
  instructions: number;
  /** System text that changes: repositories, MCP servers, skills, knowledge, profile. */
  context: number;
  /** Tool names, descriptions, and argument schemas. */
  tools: number;
  /** User and assistant text, reasoning, and tool calls. */
  conversation: number;
  /** Tool results sent in full or as spill previews. */
  toolResults: number;
  /** Pointers left where older tool results were cleared. */
  cleared: number;
  /** Summaries of older history and their archive pointers. */
  summary: number;
  /** Images, PDFs, and other files. */
  attachments: number;
}

/** What one main-agent model request carried, measured at the provider boundary. */
export interface ContextRequestReport {
  at: number;
  model: string;
  /** Working window the request was budgeted against. */
  window: number;
  /** Prompt size at which older history is summarized. */
  ceiling: number;
  /** Prompt size at which older tool results start to clear. */
  clearAt: number;
  /** Estimated prompt tokens actually sent. */
  estimated: number;
  breakdown: ContextBreakdown;
  counts: { messages: number; toolResults: number; cleared: number; spilled: number };
  /** True when the request starts from a summary of older history. */
  summarized: boolean;
  /** Provider-reported tokens, when the provider returned them. */
  usage?: { input?: number; cacheRead?: number; cacheWrite?: number; output?: number };
}

/** Per-chat context history the web UI stores beside each chat. */
export interface ChatContextStats {
  version: 1;
  /** Main-agent model requests in this chat. */
  requests: number;
  /** Times older history was summarized. */
  compactions: number;
  /** Times more tool results were cleared than in the request before. */
  clearingPasses: number;
  /** Largest estimated prompt sent. */
  peak: number;
  /** Provider-reported input tokens, summed over requests. */
  inputTokens: number;
  /** The part of `inputTokens` read from the provider's prompt cache. */
  cacheReadTokens: number;
  /** The most recent request. */
  last?: ContextRequestReport;
  recent: { at: number; estimated: number; summarized: boolean }[];
}
