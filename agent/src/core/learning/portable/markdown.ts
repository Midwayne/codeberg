import type { KnowledgeCategory } from '../types.js';
import type { PortableEntry, PortableExcerpt, PortableMemoryPack } from './types.js';

const CATEGORY_HEADINGS: Record<KnowledgeCategory, string> = {
  services: 'Services',
  flows: 'Flows',
  concepts: 'Concepts',
  debugging: 'Debugging findings',
  procedures: 'Procedures',
};

const GUIDANCE = [
  'This memory was consolidated by Codeberg from confirmed investigations of a codebase you may not be able to read.',
  '',
  '- Treat each entry as true as of the source versions below; the code may have changed since.',
  '- Quoted excerpts are verbatim source. Do not assume code beyond them.',
  '- **Source-verified** entries were checked against quoted code. **User-confirmed** entries were confirmed by a person but not quoted from source.',
  '- Prefer high-confidence entries, and say when an answer relies on a low-confidence one.',
];

/** A standalone document an agent can load as context without any Codeberg tools. */
export function renderPortableMarkdown(
  pack: PortableMemoryPack,
  title = 'Codeberg memory',
): string {
  const sections = [`# ${title}`, `Generated ${pack.generated_at}.`, GUIDANCE.join('\n')];

  sections.push(sourceVersions(pack.repositories));

  for (const [category, heading] of Object.entries(CATEGORY_HEADINGS)) {
    const entries = pack.entries.filter((entry) => entry.category === category);
    if (entries.length) sections.push(`## ${heading}`, ...entries.map(renderEntry));
  }

  if (pack.notes.length) {
    const notes = pack.notes.map((note) => `- ${note.statement} (${note.kind})`);
    sections.push('## How the user works', notes.join('\n'));
  }

  if (!pack.entries.length && !pack.notes.length)
    sections.push('No confirmed memory is available yet.');

  return `${sections.join('\n\n')}\n`;
}

function sourceVersions(repositories: PortableMemoryPack['repositories']): string {
  const rows = Object.entries(repositories).map(([repo, commit]) => `| ${repo} | \`${commit}\` |`);
  if (!rows.length) return '## Source versions\n\nNo commits recorded.';

  return ['## Source versions', '', '| Repository | Commit |', '| --- | --- |', ...rows].join('\n');
}

function renderEntry(entry: PortableEntry): string {
  const provenance = entry.provenance === 'source_verified' ? 'source-verified' : 'user-confirmed';
  const lines = [
    `### ${entry.title}`,
    '',
    `_Confidence: ${entry.confidence} · ${provenance} · updated ${entry.updated_at.slice(0, 10)}_`,
  ];

  for (const fact of entry.facts) {
    lines.push('', `- ${fact.statement}`);
    for (const excerpt of fact.excerpts) lines.push(...renderExcerpt(excerpt));
  }

  if (entry.text) lines.push('', demoteHeadings(entry.text));

  if (entry.related.length) lines.push('', `Related: ${entry.related.join('; ')}`);

  return lines.join('\n');
}

function renderExcerpt(excerpt: PortableExcerpt): string[] {
  const location = `${excerpt.repo}/${excerpt.path}${excerpt.symbol ? ` · ${excerpt.symbol}` : ''}`;
  const fence = '`'.repeat(Math.max(3, longestBacktickRun(excerpt.quote) + 1));

  return [`  - \`${location}\``, `    ${fence}`, ...indent(excerpt.quote), `    ${fence}`];
}

function indent(text: string): string[] {
  return text.split('\n').map((line) => `    ${line}`);
}

function longestBacktickRun(text: string): number {
  return Math.max(0, ...(text.match(/`+/g) ?? []).map((run) => run.length));
}

/** Entry bodies use `##` sections; nest them under the entry's `###` title. */
function demoteHeadings(text: string): string {
  return text.replace(
    /^(#{1,4}) /gm,
    (_match, hashes: string) => `${'#'.repeat(Math.min(6, hashes.length + 2))} `,
  );
}
