import { isRecord } from '../../record.js';
import { invalidResponse } from '../failure.js';
import { parseModelJson } from '../knowledge-response.js';
import { redactSecrets } from '../redact.js';
import { PORTABLE_KINDS, type PortableContent, type PortableKind } from './types.js';

const MAX_TEXT = 600;
const MAX_EXAMPLE = 4_000;
const MAX_ITEMS = 20;

/**
 * Names an agent would act on: dotted names whose parts have two or more
 * characters (`orders.status`, not "e.g."), snake_case, camelCase, and paths
 * that start with a slash (`/v1/orders`, not "and/or").
 */
const IDENTIFIER = new RegExp(
  [
    String.raw`\b[A-Za-z_]\w+(?:\.[A-Za-z_]\w+)+\b`,
    String.raw`\b[A-Za-z][A-Za-z\d]*_[A-Za-z\d_]+\b`,
    String.raw`\b[a-z]+[A-Z][A-Za-z\d]*\b`,
    String.raw`(?<![\w/])\/[A-Za-z{<][\w{}<>.-]*(?:\/[\w{}<>:.-]+)*`,
  ].join('|'),
  'g',
);

/** Source paths mean nothing to an agent without the repository. */
const SOURCE_PATH =
  /(?:[\w.-]+\/)+[\w.-]+\.(?:go|ts|tsx|js|jsx|mjs|py|rb|java|kt|rs|c|h|cc|cpp|cs|php|swift|scala|vue|svelte)\b/i;

/**
 * Lenient parse: an item naming anything absent from the input is dropped, so
 * one invented column never discards the rest.
 */
export function parsePortableContent(raw: string, sourceText: string): PortableContent {
  return validatePortableContent(parseModelJson(raw, 'portable memory writer'), sourceText);
}

/** Validate one already-parsed entry, such as the portable part of an extraction reply. */
export function validatePortableContent(value: unknown, sourceText: string): PortableContent {
  if (!isRecord(value)) throw invalidResponse('portable memory writer returned no JSON object');

  const grounded = groundedIn(sourceText);
  const text = (item: unknown, limit = MAX_TEXT, multiline = false) =>
    cleanText(item, limit, grounded, multiline);

  const content: PortableContent = {
    kind: PORTABLE_KINDS.includes(value.kind as PortableKind)
      ? (value.kind as PortableKind)
      : 'concept',
    title: text(value.title, 120) ?? '',
    summary: text(value.summary) ?? '',
    facts: list(value.facts).flatMap((item) => text(item) ?? []),
    fields: records(value.fields).flatMap(({ name, meaning }) => {
      const kept = { name: text(name, 120), meaning: text(meaning) };

      return kept.name && kept.meaning && hasIdentifier(kept.name, grounded)
        ? [kept as { name: string; meaning: string }]
        : [];
    }),
    steps: list(value.steps).flatMap((item) => text(item) ?? []),
    examples: records(value.examples).flatMap(({ description, text: body }) => {
      const kept = { description: text(description), text: text(body, MAX_EXAMPLE, true) };

      return kept.description && kept.text ? [kept as { description: string; text: string }] : [];
    }),
    caveats: list(value.caveats).flatMap((item) => text(item) ?? []),
  };

  return requireContent(content);
}

function requireContent(content: PortableContent): PortableContent {
  if (!content.title) throw invalidResponse('portable memory entry has no grounded title');

  const useful =
    content.summary || content.facts.length || content.fields.length || content.steps.length;
  if (!useful) throw invalidResponse('portable memory entry has no grounded content');

  return redactSecrets(content);
}

function cleanText(
  item: unknown,
  limit: number,
  grounded: (name: string) => boolean,
  multiline: boolean,
): string | undefined {
  if (typeof item !== 'string') return undefined;

  // Only example queries keep line breaks; elsewhere one would break the pack's structure.
  const value = multiline ? item.trim() : oneLine(item);
  if (!value || value.length > limit || SOURCE_PATH.test(value)) return undefined;

  return identifiers(value).every(grounded) ? value : undefined;
}

/** A field must name something, not just describe it. */
function hasIdentifier(name: string, grounded: (name: string) => boolean): boolean {
  return /^[\w.$:/{}<>[\]-]+$/.test(name) && grounded(name);
}

/** Placeholders such as <customer_id> are the model's own and need no grounding. */
function identifiers(text: string): string[] {
  return (text.replace(/<[\w-]+>/g, ' ').match(IDENTIFIER) ?? []).map((name) =>
    name.replace(/[.:/-]+$/, ''),
  );
}

function groundedIn(sourceText: string): (name: string) => boolean {
  const haystack = sourceText.toLowerCase();

  return (name) => haystack.includes(name.toLowerCase());
}

export function oneLine(text: string): string {
  return text.replace(/\s+/g, ' ').trim();
}

function list(value: unknown): unknown[] {
  return Array.isArray(value) ? value.slice(0, MAX_ITEMS) : [];
}

function records(value: unknown): Record<string, unknown>[] {
  return list(value).filter(isRecord);
}
