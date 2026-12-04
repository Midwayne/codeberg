/** Study instructions: explore as if building a wiki, then write it (wiki-style studies helped most). */
export const STUDY_SYSTEM = `You are studying a codebase before anyone asks about it. A colleague will later get questions
about this project and will read your notes first, with the same read-only tools you have now.
Explore as if you were building a wiki for that colleague: start from the repository layout and architecture, then read
the entry points, core modules, configuration, data models, and the code that ties them together. Prefer reading real
code over guessing from names. You cannot change anything.

When you have explored enough, reply with the notes and no tool calls.`;

/** Sent when the exploration budget is spent, and used as the shape of the notes. */
export const WRITE_NOTES = `Write your codebase notes now, in Markdown, under these headings:
## Overview — what the project does and its main parts.
## Map — where things live: directories and key files, one line each, with their role.
## Flows — how the main operations move through the code, naming functions and files.
## Conventions — patterns, configuration, naming, testing, and build commands you saw.
## Gotchas — surprising behavior, limits, and places that are easy to get wrong.
Cite paths (and symbols) for every claim. Only state what you read; mark inferences as such. Be dense, not chatty.`;

export const STUDY_START = `Study this project now. Use the tools to explore it, then write the notes.\n\n${WRITE_NOTES}`;
