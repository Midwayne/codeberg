import type { SubagentType } from './subagent-roles';

export interface SubagentReport {
  agent_id: string;
  description: string;
  agent_type: SubagentType;
  /** `queued`/`running` only appear in live progress; `incomplete` means a configured step budget ran out. */
  status: 'queued' | 'running' | 'completed' | 'incomplete' | 'failed';
  report?: string;
  /** Live progress only: `report` is a preview; the full text was sent in an earlier snapshot. */
  report_truncated?: boolean;
  error?: string;
  tool_calls: number;
  steps?: number;
  /** Live progress only: the latest tool call, e.g. `grep · timeout`. */
  activity?: string;
  /** Live progress only: when the subagent left the queue (epoch ms), so the chat can tick its own clock. */
  started_at?: number;
  elapsed_ms?: number;
  usage?: { input_tokens: number; output_tokens: number };
  /** Full transcript in the context store, readable with context tools. */
  transcript?: string;
}
