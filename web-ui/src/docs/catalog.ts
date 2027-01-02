import gettingStarted from '@/docs/content/getting-started.md?raw';
import models from '@/docs/content/models.md?raw';
import configuration from '@/docs/content/configuration.md?raw';
import environment from '@/docs/content/environment.md?raw';
import mcps from '@/docs/content/mcps.md?raw';
import skills from '@/docs/content/skills.md?raw';
import projects from '@/docs/content/projects.md?raw';
import indexing from '@/docs/content/indexing.md?raw';
import tools from '@/docs/content/tools.md?raw';
import learning from '@/docs/content/learning.md?raw';
import knowledge from '@/docs/content/knowledge.md?raw';
import storage from '@/docs/content/storage.md?raw';
import troubleshooting from '@/docs/content/troubleshooting.md?raw';
import chats from '@/docs/content/chats.md?raw';
import browserUse from '@/docs/content/browser-use.md?raw';
import evaluations from '@/docs/content/evaluations.md?raw';
import whatsNew from '@/docs/content/whats-new.md?raw';
import { bundledReleases } from '@/features/whats-new/changelog';
import { releaseNotesMarkdown } from '@/features/whats-new/releases';

export type DocPage = {
  id: string;
  title: string;
  group: 'Setup' | 'Concepts' | 'Guides';
  summary: string;
  content: string;
};

export const docPages: DocPage[] = [
  { id: 'getting-started', title: 'Getting started', group: 'Setup', content: gettingStarted,
    summary: 'Install Codeberg, connect a model, and ask your first question.' },
  { id: 'models', title: 'Models and credentials', group: 'Setup', content: models,
    summary: 'Connect a provider and choose chat and learning models.' },
  { id: 'configuration', title: 'Configuration', group: 'Setup', content: configuration,
    summary: 'Manage startup settings and files in Codeberg home, normally ~/.codeberg.' },
  { id: 'environment', title: 'Environment variables', group: 'Setup', content: environment,
    summary: 'Reference for startup, provider, tool, and indexing settings.' },
  { id: 'mcps', title: 'MCP servers', group: 'Setup', content: mcps,
    summary: 'Connect external tools for one project or all projects.' },
  { id: 'skills', title: 'Skills', group: 'Setup', content: skills,
    summary: 'Give the agent reusable instructions and import existing skills.' },
  { id: 'projects', title: 'Projects', group: 'Concepts', content: projects,
    summary: 'Give each project directory its own search index, chats, knowledge, and extensions.' },
  { id: 'indexing', title: 'Indexing and search', group: 'Concepts', content: indexing,
    summary: 'Turn source files into searchable chunks, with optional semantic search.' },
  { id: 'tools', title: 'Tools and answers', group: 'Concepts', content: tools,
    summary: 'Describe the task; the agent chooses tools to gather source evidence.' },
  { id: 'knowledge', title: 'Knowledge', group: 'Concepts', content: knowledge,
    summary: 'Save source-backed findings that help the agent answer better over time.' },
  { id: 'learning', title: 'Learning', group: 'Concepts', content: learning,
    summary: 'Collect reviewed data for custom model post-training, evaluation, and RL environments.' },
  { id: 'chats', title: 'Chats', group: 'Guides', content: chats,
    summary: 'Manage conversations, keep work running, and recover interrupted responses.' },
  { id: 'browser-use', title: 'Browser Use', group: 'Guides', content: browserUse,
    summary: 'Delegate website tasks to an agent running a local browser.' },
  { id: 'evaluations', title: 'Evaluations', group: 'Guides', content: evaluations,
    summary: 'Compare models against reviewed, held-out examples.' },
  { id: 'storage', title: 'Data and maintenance', group: 'Guides', content: storage,
    summary: 'Know what is stored, what leaves your machine, and how to clean up.' },
  { id: 'troubleshooting', title: 'Troubleshooting', group: 'Guides', content: troubleshooting,
    summary: 'Recover from missing models, indexing failures, and extension errors.' },
  { id: 'whats-new', title: "What's new", group: 'Guides',
    content: `${whatsNew.trim()}\n\n${releaseNotesMarkdown(bundledReleases)}`,
    summary: 'Release notes for every Codeberg version, newest first.' },
];

export const docGroups = ['Setup', 'Concepts', 'Guides'] as const;

export function findDocPage(path: string): DocPage | undefined {
  const id = path.replace(/^\/docs\/?/, '').replace(/\/$/, '') || 'getting-started';

  return docPages.find((page) => page.id === id);
}

export function headingId(text: string): string {
  return text.toLowerCase().replace(/[^a-z0-9\s-]/g, '').trim().replace(/\s+/g, '-');
}

export function documentHeadings(markdown: string): { id: string; title: string }[] {
  let fenced = false;
  const headings: { id: string; title: string }[] = [];

  for (const line of markdown.split('\n')) {
    if (line.startsWith('```')) fenced = !fenced;
    if (fenced) continue;

    const match = /^## (.+)$/.exec(line);
    if (match) headings.push({ id: headingId(match[1]!), title: match[1]! });
  }

  return headings;
}
