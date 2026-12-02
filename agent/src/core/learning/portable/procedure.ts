import { procedureTrigger } from '../procedure/render.js';
import { redactSecrets } from '../redact.js';
import type { KnowledgeArtifact } from '../types.js';
import { sourceInfo } from './sources.js';
import type { PortableContent, PortableEntry } from './types.js';

/** A procedure's portable entry, converted without a model call. */
export function procedureEntry(artifact: KnowledgeArtifact): PortableEntry {
  return {
    schema_version: 1,
    ...procedureContent(artifact),
    source: sourceInfo(artifact),
    written_at: new Date().toISOString(),
  };
}

/**
 * Procedures already hold only tool calls and the user's words, so they are
 * converted without a model call. Reads the sections `procedureBody` writes.
 */
export function procedureContent(artifact: KnowledgeArtifact): PortableContent {
  const sections = splitSections(artifact.body);
  const steps = sections.get('Steps') ?? '';

  return redactSecrets({
    kind: 'procedure',
    title: artifact.title,
    summary: procedureTrigger(artifact.body) ?? '',
    facts: [
      ...bullets(sections.get('Inputs needed')).map((input) => `Input needed: ${input}`),
      ...(sections.get('Done when') ? [`Done when: ${sections.get('Done when')!.trim()}`] : []),
    ],
    fields: [],
    steps: [...steps.matchAll(/^\d+\. (.+)$/gm)].map((match) => match[1].trim()),
    examples: stepInputs(steps),
    caveats: [
      ...bullets(sections.get('Rules from the user')),
      ...bullets(sections.get('Never')).map((rule) => `Never: ${rule}`),
    ],
  });
}

function splitSections(body: string): Map<string, string> {
  const sections = new Map<string, string>();

  for (const part of body.split(/^## /m).slice(1)) {
    const newline = part.indexOf('\n');
    sections.set(part.slice(0, newline).trim(), part.slice(newline + 1).trim());
  }

  return sections;
}

function bullets(section?: string): string[] {
  return [...(section ?? '').matchAll(/^- (.+)$/gm)].map((match) => match[1].trim());
}

/** The tool inputs recorded when the user taught each step. */
function stepInputs(steps: string): PortableContent['examples'] {
  const examples: PortableContent['examples'] = [];
  const pattern =
    /^(\d+)\. .+\n {3}Tool: `([^`]+)`\n {3}Input used when taught:\n {3}(`{3,})\n([\s\S]*?)\n {3}\3$/gm;

  for (const [, step, tool, , input] of steps.matchAll(pattern)) {
    const text = input
      .split('\n')
      .map((line) => line.replace(/^ {3}/, ''))
      .join('\n');
    if (text.trim()) examples.push({ description: `Step ${step} input for ${tool}`, text });
  }

  return examples;
}
