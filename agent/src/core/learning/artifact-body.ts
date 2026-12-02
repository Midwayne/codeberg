import type { KnowledgeArtifact } from './types.js';

const USER_NOTES_HEADING = '\n## User-confirmed notes (not source-verified)\n';

/** The source-verified body, without provisional user notes. */
export function withoutUserNotes(body: string): string {
  return body.split(USER_NOTES_HEADING)[0].trim();
}

export function withUserNotes(
  body: string,
  notes?: KnowledgeArtifact['user_confirmed_notes'],
): string {
  const base = withoutUserNotes(body);
  if (!notes?.length) return base;

  return (
    `${base}\n\n## User-confirmed notes (not source-verified)\n` +
    notes.map((note) => `- ${note.text} (user-confirmed, ${note.confirmed_at})`).join('\n')
  );
}
