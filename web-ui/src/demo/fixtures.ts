import { DEFAULT_LEARNING_SETTINGS } from '@/features/learning/settings/preferences';
import type { ModelSettings } from '@/features/models/models';
import type { ProjectCatalog } from '@/features/projects/project-api';
import type { ReviewDashboard, ReviewExample } from '@/features/learning/review/training';

export const projects: ProjectCatalog = {
  defaultId: 'demo',
  projects: [{ id: 'demo', name: 'Codeberg demo', roots: [{ key: 'demo', root: '/demo/codeberg' }],
    configDirectory: '/demo/config' }],
  catalogPath: '/demo/projects.json',
};

export const models: ModelSettings = {
  models: [{ key: 'demo:model', model: 'demo:model', provider: 'demo', label: 'Demo model',
    contextWindow: 128000, efforts: ['low', 'high'], inputs: ['text'] },
  { key: 'demo:small', model: 'demo:small', provider: 'demo', label: 'Demo small',
    contextWindow: 64000, efforts: ['none', 'low', 'medium'], inputs: ['text'] }],
  chat: { key: 'demo:model', effort: 'low' },
  learning: { key: 'demo:model', effort: 'low' },
  summary: null,
  subagents: { enabled: true, model: null },
  judge: { enabled: true, model: null },
  decisions: null,
  decisionModels: [{ key: 'demo:decisions', provider: 'demo', model: 'decisions', label: 'Demo decisions',
    api: 'openai', endpoint: 'https://example.invalid/decisions', apiKeyEnv: 'DEMO_DECISIONS_KEY' }],
};

export const canvas = { enabled: true };
export const learning = structuredClone(DEFAULT_LEARNING_SETTINGS);
export const extensions = {
  mcps: [
    { name: 'issues', kind: 'http', scope: 'global', enabled: true },
    { name: 'databases', kind: 'stdio', scope: 'project', enabled: false },
    { name: 'browser', kind: 'stdio', scope: 'repository', enabled: true },
  ],
  mcpEnabled: true,
  skills: [
    { name: 'code-review', description: 'Use when reviewing repository changes.', scope: 'global', enabled: true },
    { name: 'explain-flow', description: 'Use when tracing a request end to end.', scope: 'project', enabled: false },
  ],
  warnings: [],
};

export const review: ReviewDashboard = {
  stats: { total: 1, ready: 1, training: 0, eval: 0, dismissed: 0, stale: 0, by_kind: { sft: 1 } },
  candidates: [{ id: 'example', kind: 'sft', query: 'How does incremental indexing work?',
    extracted_at: new Date().toISOString(), state: 'ready', eligible: true,
    repositories: ['Codeberg demo'], answer_preview: 'The watcher schedules changed files for indexing.', proposed_files: [] }],
};

export const example: ReviewExample = {
  id: 'example', kind: 'sft', query: 'How does incremental indexing work?',
  payload: { answer: 'The watcher schedules changed files for indexing. The indexer replaces their semantic chunks.' },
  feedback: [], repositories: [{ name: 'Codeberg demo' }], provenance: 'Simulated demo example', confidence: 'high',
};
