import { describe, expect, it } from 'vitest';

import { withUserNotes } from '../artifact-body.js';
import { formatPortableMemory, readPortableFormat } from './load.js';
import { renderPortableMarkdown } from './markdown.js';
import { assemblePack } from './pack.js';
import { parsePortableContent } from './response.js';
import { fingerprint, selectSources, sourceInfo } from './sources.js';
import type { PortableEntry } from './types.js';
import { artifact, note, optedIn, rewriteReply } from './test-fixtures.js';

const source = artifact();
const sourceText = `${source.body}\n${source.claims![0].evidence[0].quote}`;

function rewrite(of = source, print = fingerprint(of)): PortableEntry {
  return {
    schema_version: 1,
    ...parsePortableContent(rewriteReply, sourceText),
    source: { ...sourceInfo(of), fingerprint: print },
    written_at: '2026-01-04T00:00:00.000Z',
  };
}

describe('selectSources', () => {
  it('keeps active, unmerged findings in enabled categories, newest per topic, ordered by category then confidence', () => {
    const selected = selectSources(
      [
        artifact({ id: 'old', updated_at: '2026-01-01T00:00:00.000Z' }),
        artifact({ id: 'new', updated_at: '2026-01-05T00:00:00.000Z' }),
        artifact({ id: 'stale', slug: 'stale', status: 'needs_verification' }),
        artifact({ id: 'merged', slug: 'merged', merged_into: 'new' }),
        artifact({ id: 'flow', slug: 'flow', category: 'flows' }),
        artifact({ id: 'svc-low', slug: 'svc-low', category: 'services', confidence: 'low' }),
        artifact({ id: 'svc-high', slug: 'svc-high', category: 'services' }),
      ],
      { ...optedIn, categories: { ...optedIn.categories, flows: false } },
    );

    expect(selected.map((a) => a.id)).toEqual(['svc-high', 'svc-low', 'new']);
  });

  it('fingerprints the body chats see, without provisional user notes', () => {
    const noted = artifact({
      body: withUserNotes(source.body, [
        {
          interaction_id: 'i',
          source_revision: 'r',
          text: 'note',
          confirmed_at: 'd',
          provenance: 'user_confirmed',
        },
      ]),
    });

    expect(fingerprint(noted)).toBe(fingerprint(source));
  });

  it('marks findings without quoted claims as user-confirmed', () => {
    expect(sourceInfo(artifact({ claims: [], category: 'procedures' })).provenance).toBe(
      'user_confirmed',
    );
    expect(sourceInfo(source).provenance).toBe('source_verified');
  });
});

describe('assemblePack', () => {
  it('includes only rewrites of the current version and counts the rest as pending', () => {
    const changed = artifact({ id: 'k-2', slug: 'k-2', body: 'new body' });

    const pack = assemblePack(
      [source, changed],
      [rewrite(), rewrite(changed, 'older')],
      [],
      optedIn,
    );

    expect(pack.entries.map((entry) => entry.source.artifact_id)).toEqual(['k-orders']);
    expect(pack.pending).toBe(1);
    expect(assemblePack([changed], [], [], optedIn, { 'k-2': fingerprint(changed) })).toMatchObject(
      {
        pending: 0,
        skipped: 1,
      },
    );
    expect(pack.repositories).toEqual({ api: 'aaa111' });
  });

  it('shows the current confidence and provenance even when no rewrite was needed', () => {
    const raised = artifact({ confidence: 'low' });
    const pack = assemblePack([{ ...raised, confidence: 'high' }], [rewrite(raised)], [], optedIn);

    expect(pack.entries[0]!.source.confidence).toBe('high');
  });

  it('never counts a procedure as waiting for the learning model', () => {
    const procedure = artifact({ id: 'p', slug: 'p', category: 'procedures', claims: [] });

    expect(assemblePack([procedure], [], [], optedIn)).toMatchObject({ pending: 0, skipped: 0 });
  });

  it('shares work-style notes only when both notes switches are on', () => {
    expect(assemblePack([], [], [note], optedIn).notes).toEqual([]);
    expect(
      assemblePack([], [], [note], { ...optedIn, portableNotes: true, profile: false }).notes,
    ).toEqual([]);
    expect(assemblePack([], [], [note], { ...optedIn, portableNotes: true }).notes).toEqual([
      { kind: 'convention', statement: 'Amounts are always in USD', updated_at: note.updated_at },
    ]);
  });
});

describe('parsePortableContent', () => {
  it('drops items naming identifiers or source paths absent from the input, keeping placeholders', () => {
    const content = parsePortableContent(
      JSON.stringify({
        kind: 'nonsense',
        title: 'Order status',
        summary: 'Orders ship when the carrier accepts them.',
        facts: [
          'orders.status is shipped once accepted',
          'orders.carrier_code names the carrier',
          'Defined in orders/status.go',
        ],
        fields: [
          { name: 'orders.status', meaning: 'state' },
          { name: 'orders.invented', meaning: 'made up' },
          { name: 'a free sentence', meaning: 'not a name' },
        ],
        examples: [
          {
            description: 'One order',
            text: 'SELECT orders.status FROM orders WHERE id = <order_id>',
          },
        ],
        caveats: ['Refunds may differ'],
      }),
      sourceText,
    );

    expect(content.kind).toBe('concept');
    expect(content.facts).toEqual(['orders.status is shipped once accepted']);
    expect(content.fields.map((field) => field.name)).toEqual(['orders.status']);
    expect(content.examples).toHaveLength(1);
    expect(content.caveats).toEqual(['Refunds may differ']);
  });

  it('keeps prose abbreviations and word pairs while still checking real names', () => {
    const content = parsePortableContent(
      JSON.stringify({
        title: 'Order status',
        summary: 'Statuses are read/write, e.g. pending, i.e. not final, and/or true/false flags.',
        facts: ['Call GET /v1/orders for a list', 'orders.status is shipped once accepted'],
      }),
      sourceText,
    );

    expect(content.summary).toContain('e.g. pending');
    expect(content.facts).toEqual(['orders.status is shipped once accepted']);
  });

  it('keeps data names that look like file names, but drops source paths', () => {
    const content = parsePortableContent(
      JSON.stringify({
        title: 'Event time',
        summary: 'events.ts is when the event happened.',
        fields: [{ name: 'events.ts', meaning: 'Event timestamp' }],
        facts: ['Defined in src/events.ts'],
      }),
      'events.ts timestamp column',
    );

    expect(content.fields.map((field) => field.name)).toEqual(['events.ts']);
    expect(content.facts).toEqual([]);
  });

  it('keeps line breaks only in example queries', () => {
    const content = parsePortableContent(
      JSON.stringify({
        title: 'Order status\n## Rules',
        facts: ['orders.status is\nshipped'],
        examples: [{ description: 'Two\nlines', text: 'SELECT orders.status\nFROM orders' }],
      }),
      sourceText,
    );

    expect(content.title).toBe('Order status ## Rules');
    expect(content.facts).toEqual(['orders.status is shipped']);
    expect(content.examples[0]).toEqual({
      description: 'Two lines',
      text: 'SELECT orders.status\nFROM orders',
    });
  });

  it('rejects a reply with nothing grounded', () => {
    expect(() =>
      parsePortableContent(
        JSON.stringify({ title: 'X', facts: ['users.email_hash is unique'] }),
        sourceText,
      ),
    ).toThrow('no grounded content');
  });

  it('redacts secrets the model copied', () => {
    const content = parsePortableContent(
      JSON.stringify({ title: 'Auth', summary: 'Send Authorization: Bearer abc.def to the API.' }),
      'Authorization: Bearer abc.def',
    );

    expect(content.summary).not.toContain('abc.def');
  });
});

describe('renderPortableMarkdown', () => {
  it('groups by kind with a field table and a fence longer than any backtick run', () => {
    const entry = rewrite();
    entry.examples = [{ description: 'Docs', text: 'use ```sql' }];

    const markdown = renderPortableMarkdown(assemblePack([source], [entry], [], optedIn));

    expect(markdown).toContain('## Data\n\n### Order status');
    expect(markdown).toContain(
      '| `orders.status` | Fulfilment state; shipped means the carrier has it. |',
    );
    expect(markdown).toContain('````\nuse ```sql\n````');
    expect(markdown).toContain('| api | `aaa111` |');
  });

  it('says when nothing is available', () => {
    expect(renderPortableMarkdown(assemblePack([], [], [], optedIn))).toContain(
      'No confirmed memory is available yet.',
    );
  });

  it('formats JSON and rejects unknown formats', () => {
    expect(
      JSON.parse(formatPortableMemory(assemblePack([], [], [], optedIn), 'json')),
    ).toMatchObject({ schema_version: 2 });
    expect(readPortableFormat(null)).toBe('markdown');
    expect(() => readPortableFormat('yaml')).toThrow('format must be markdown or json');
  });
});
