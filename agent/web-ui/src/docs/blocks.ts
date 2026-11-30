/**
 * Docs pages are plain Markdown with a few `::: kind` containers that render as
 * interactive blocks. Containers do not nest and never hold `##` headings, so
 * search and "On this page" keep working on the raw Markdown.
 */
export type DocTab = { label: string; text: string };
export type DocCard = { title: string; href: string; text: string };

export type DocBlock =
  | { kind: 'markdown'; text: string }
  | { kind: 'details'; title: string; text: string }
  | { kind: 'tabs'; tabs: DocTab[] }
  | { kind: 'checklist'; items: string[] }
  | { kind: 'cards'; cards: DocCard[] };

type Container = { kind: string; title: string; lines: string[] };

const opening = /^::: (details|tabs|checklist|cards)(?: (.+))?$/;

export function parseDocBlocks(markdown: string): DocBlock[] {
  const blocks: DocBlock[] = [];
  let prose: string[] = [];
  let container: Container | undefined;
  let fenced = false;

  for (const line of markdown.split('\n')) {
    if (line.startsWith('```')) fenced = !fenced;

    const start = !fenced && !container && opening.exec(line);
    if (start) {
      container = { kind: start[1]!, title: start[2] ?? '', lines: [line] };
      continue;
    }

    if (container && !fenced && line === ':::') {
      pushProse(blocks, prose);
      prose = [];
      blocks.push(containerBlock(container));
      container = undefined;
      continue;
    }

    (container ? container.lines : prose).push(line);
  }

  if (container) prose.push(...container.lines);
  pushProse(blocks, prose);

  return blocks;
}

function pushProse(blocks: DocBlock[], lines: string[]) {
  if (lines.length) blocks.push({ kind: 'markdown', text: lines.join('\n') });
}

function containerBlock({ kind, title, lines }: Container): DocBlock {
  const body = lines.slice(1);

  switch (kind) {
    case 'details':
      return { kind, title, text: body.join('\n').trim() };
    case 'tabs':
      return { kind, tabs: splitTabs(body) };
    case 'checklist':
      return { kind, items: listItems(body) };
    case 'cards':
      return { kind, cards: listItems(body).map(card) };
    default:
      throw new Error(`Unknown docs container: ${kind}`);
  }
}

function splitTabs(lines: string[]): DocTab[] {
  const tabs: DocTab[] = [];

  for (const line of lines) {
    const label = /^== (.+)$/.exec(line);

    if (label) tabs.push({ label: label[1]!, text: '' });
    else if (tabs.length) tabs[tabs.length - 1]!.text += `${line}\n`;
  }

  return tabs.map((tab) => ({ ...tab, text: tab.text.trim() }));
}

function listItems(lines: string[]): string[] {
  return lines.filter((line) => line.startsWith('- ')).map((line) => line.slice(2).trim());
}

function card(item: string): DocCard {
  const match = /^\[([^\]]+)\]\(([^)]+)\)\s*(?:—\s*)?(.*)$/.exec(item);
  if (!match) return { title: item, href: '#', text: '' };

  return { title: match[1]!, href: match[2]!, text: match[3]! };
}
