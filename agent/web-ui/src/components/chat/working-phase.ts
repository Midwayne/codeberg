import { isToolUIPart, type UIMessage } from 'ai';

/* Thinking (waiting or reasoning) shows only an animated brain; a tool is named. */
export type WorkingPhase = { kind: 'thinking' } | { kind: 'tool'; label: string };

const thinking: WorkingPhase = { kind: 'thinking' };

const toolLabels: Record<string, string> = {
  grep: 'Searching the code',
  glob: 'Finding files',
  search: 'Searching the index',
  search_code: 'Searching the index',
  hybrid_search: 'Searching the index',
  search_bundle: 'Searching the index',
  search_graph: 'Exploring the code graph',
  search_knowledge: 'Checking saved knowledge',
  read_file: 'Reading files',
  get_chunk: 'Reading files',
  head: 'Reading files',
  sed: 'Reading files',
  file_outline: 'Outlining a file',
  find_symbol: 'Locating a symbol',
  find_references: 'Finding references',
  trace_path: 'Tracing a call path',
  get_architecture: 'Mapping the architecture',
  list_dir: 'Browsing directories',
  tree: 'Browsing directories',
  git_log: 'Reading history',
  git_blame: 'Reading history',
  detect_changes: 'Checking recent changes',
  batch: 'Running several tools',
  run_script: 'Running a script',
  browser_task: 'Browsing the web',
  web: 'Browsing the web',
};

export function toolLabel(name: string): string {
  return toolLabels[name] ?? 'Using a tool';
}

export function turnCount(messages: UIMessage[]): number {
  return messages.filter((message) => message.role === 'user').length;
}

export function workingPhase(messages: UIMessage[]): WorkingPhase {
  const latest = messages.at(-1);
  if (latest?.role !== 'assistant') return thinking;

  /* A new step opens with a bare marker before its first part; read past it. */
  const part = latest.parts.filter((entry) => entry.type !== 'step-start').at(-1);
  if (part && isToolUIPart(part)) return toolPhase(part);

  return thinking;
}

type ToolPart = Extract<UIMessage['parts'][number], { toolCallId: string }>;

/*
 * Between tool calls the model reads what came back. Naming that step keeps the label
 * steady instead of flashing the brain between each pair of tools.
 */
function toolPhase(part: ToolPart): WorkingPhase {
  if (part.state === 'output-available' || part.state === 'output-error') {
    return { kind: 'tool', label: 'Reviewing the results' };
  }

  const name = part.type === 'dynamic-tool' ? part.toolName : part.type.slice('tool-'.length);

  return { kind: 'tool', label: toolLabel(name) };
}

/* Elapsed time stays hidden for quick turns, then reads like "12s" or "1m 05s". */
export function formatElapsed(seconds: number): string {
  if (seconds < 3) return '';
  if (seconds < 60) return `${seconds}s`;

  const minutes = Math.floor(seconds / 60);
  const rest = String(seconds % 60).padStart(2, '0');

  return `${minutes}m ${rest}s`;
}
