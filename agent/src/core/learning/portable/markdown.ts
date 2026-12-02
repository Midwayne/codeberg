import { oneLine } from './response.js';
import type { PortableEntry, PortableKind, PortableMemoryPack } from './types.js';

const KIND_HEADINGS: Record<PortableKind, string> = {
  data: 'Data',
  api: 'APIs',
  procedure: 'Procedures',
  rule: 'Rules',
  concept: 'Concepts',
};

const GUIDANCE = [
  'Codeberg keeps this memory up to date from investigations a person confirmed. Use it to answer questions, query data and call APIs without reading the source code.',
  '',
  '- Each entry was true at the source versions below; the system may have changed since.',
  '- **Source-verified** entries were checked against the code. **User-confirmed** entries were confirmed by a person.',
  '- Prefer high-confidence entries, and say when an answer relies on a low-confidence one or a caveat.',
  '- Examples are templates: replace placeholders such as `<customer_id>` before running them, and never guess values.',
];

/** A standalone document an agent can load as context without any Codeberg tools. */
export function renderPortableMarkdown(
  pack: PortableMemoryPack,
  title = 'Codeberg memory',
): string {
  const sections = [`# ${title}`, `Updated ${pack.generated_at}.`, GUIDANCE.join('\n')];

  sections.push(sourceVersions(pack.repositories));

  for (const [kind, heading] of Object.entries(KIND_HEADINGS)) {
    const entries = pack.entries.filter((entry) => entry.kind === kind);
    if (entries.length) sections.push(`## ${heading}`, ...entries.map(renderEntry));
  }

  if (pack.notes.length) {
    const notes = pack.notes.map((note) => `- ${oneLine(note.statement)} (${note.kind})`);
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
  const provenance =
    entry.source.provenance === 'source_verified' ? 'source-verified' : 'user-confirmed';
  const lines = [
    `### ${oneLine(entry.title)}`,
    `_Confidence: ${entry.source.confidence} · ${provenance} · updated ${entry.source.updated_at.slice(0, 10)}_`,
  ];

  if (entry.summary) lines.push(oneLine(entry.summary));

  if (entry.facts.length) lines.push(entry.facts.map((fact) => `- ${oneLine(fact)}`).join('\n'));

  if (entry.fields.length) lines.push(fieldTable(entry.fields));

  if (entry.steps.length)
    lines.push(entry.steps.map((step, index) => `${index + 1}. ${oneLine(step)}`).join('\n'));

  for (const example of entry.examples)
    lines.push(`${oneLine(example.description)}\n\n${fenced(example.text)}`);

  if (entry.caveats.length)
    lines.push(entry.caveats.map((caveat) => `- Caveat: ${oneLine(caveat)}`).join('\n'));

  return lines.join('\n\n');
}

function fieldTable(fields: PortableEntry['fields']): string {
  const cell = (text: string) => text.replaceAll('|', '\\|').replaceAll('\n', ' ');
  const rows = fields.map((field) => `| \`${cell(field.name)}\` | ${cell(field.meaning)} |`);

  return ['| Field | Meaning |', '| --- | --- |', ...rows].join('\n');
}

function fenced(text: string): string {
  const longest = Math.max(0, ...(text.match(/`+/g) ?? []).map((run) => run.length));
  const fence = '`'.repeat(Math.max(3, longest + 1));

  return `${fence}\n${text}\n${fence}`;
}
