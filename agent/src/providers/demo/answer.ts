/** Longest slice of a tool result quoted back in the demo answer. */
const QUOTE_CHARS = 600;

/** How many times the long answer repeats its body section. */
const LONG_SECTIONS = 12;

/**
 * Canned markdown covering the parts the chat renders: headings, lists, a
 * table, inline code, a fenced block, and a quote of the real tool result.
 * Ask for something "long" to get a reply that scrolls.
 */
export function demoAnswer(question: string, toolOutput: string | undefined): string {
  const sections = /\blong\b/i.test(question) ? LONG_SECTIONS : 1;

  const parts = [
    '## Demo answer',
    'This reply comes from the **demo agent**, a scripted model that needs no API key. ' +
      'It streams the same message parts a real model would, so the chat UI behaves as usual.',
    toolOutput === undefined ? noToolNote() : toolSection(toolOutput),
    ...Array.from({ length: sections }, (_, index) => bodySection(index + 1)),
    tipsSection(),
  ];

  return parts.join('\n\n');
}

/** The message shown when a question asks the demo agent to fail. */
export function demoFailure(): string {
  return 'The demo agent failed on purpose because the message contained "fail".';
}

function noToolNote(): string {
  return '> No tool was called for this reply.';
}

function toolSection(toolOutput: string): string {
  const quote = toolOutput.length > QUOTE_CHARS ? `${toolOutput.slice(0, QUOTE_CHARS)}…` : toolOutput;

  return ['### What the search returned', '```json', quote, '```'].join('\n');
}

function bodySection(index: number): string {
  return [
    `### Section ${index}`,
    '1. A numbered step with `inline code`.',
    '2. Another step that links to [the docs](/docs).',
    '',
    '| Part | Rendered as |',
    '| --- | --- |',
    '| Reasoning | Thinking panel |',
    '| Tool call | Tool card |',
    '| Text | Markdown |',
    '',
    '```ts',
    'export function greet(name: string): string {',
    '  return `Hello, ${name}`;',
    '}',
    '```',
  ].join('\n');
}

function tipsSection(): string {
  return [
    '### Try these',
    '- Include **long** for a reply that scrolls.',
    '- Include **plain** to skip the tool call.',
    '- Include **think** to watch the thinking state for about 10 seconds.',
    '- Include **fail** to see the error state.',
  ].join('\n');
}
