import type { CleanupCategory } from '../lib/resources';

export const sectionGroups = ['General', 'Agent', 'Learning', 'System'] as const;

export const sections = [
  { id: 'appearance', label: 'Appearance', shortLabel: 'Appearance', group: 'General' },
  { id: 'projects', label: 'Projects', shortLabel: 'Projects', group: 'General' },
  { id: 'tools', label: 'Tools', shortLabel: 'Tools', group: 'Agent' },
  { id: 'schedules', label: 'Scheduled runs', shortLabel: 'Schedules', group: 'Agent' },
  { id: 'mcps', label: 'MCP servers', shortLabel: 'MCPs', group: 'Agent' },
  { id: 'skills', label: 'Skills', shortLabel: 'Skills', group: 'Agent' },
  { id: 'canvas', label: 'Canvas', shortLabel: 'Canvas', group: 'Agent' },
  { id: 'learning', label: 'Learning', shortLabel: 'Learning', group: 'Learning' },
  { id: 'usage', label: 'Usage', shortLabel: 'Usage', group: 'System' },
  { id: 'resources', label: 'Resource usage', shortLabel: 'Resources', group: 'System' },
  { id: 'cleanup', label: 'Free up resources', shortLabel: 'Cleanup', group: 'System' },
] as const satisfies readonly { id: string; label: string; shortLabel: string; group: (typeof sectionGroups)[number] }[];

export const labels: Record<CleanupCategory, string> = {
  chats: 'Saved chats',
  training: 'Training data',
  knowledge: 'Knowledge documents',
};

export const descriptions: Record<CleanupCategory, string> = {
  chats: 'Saved conversations, including archived chats. Pinned chats are kept.',
  training:
    'Candidates and their training, evaluation, and dismissed copies. Recently reviewed examples are kept together.',
  knowledge:
    'Generated service, flow, concept, and debugging documents, plus consolidation reports and revisions. Original repository files are kept.',
};

export { buttonClass } from './button-styles';
