import { useState } from 'react';
import { ensureOk, jsonInit } from './http';

type ExtensionDraftOptions = {
  api: typeof fetch;
  scope: string;
  /** True while another action (a skill import) holds the form. */
  blocked: boolean;
  onAdded: () => void;
};

/** The "write a skill" form: its fields, and saving them. */
export function useExtensionDraft({ api, scope, blocked, onAdded }: ExtensionDraftOptions) {
  const [name, setName] = useState('');
  const [description, setDescription] = useState('');
  const [instructions, setInstructions] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [saved, setSaved] = useState('');

  async function add(): Promise<void> {
    await postExtension(api, { kind: 'skill', scope, name, content: skillFile(name, description, instructions) });

    setSaved(`${name} added. Available on the next chat turn.`);
    setName('');
    setDescription('');
    setInstructions('');
    onAdded();
  }

  function submit(event: React.SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || blocked) return;

    setError('');
    setSaved('');
    setBusy(true);

    void add()
      .catch((reason: unknown) => setError(String(reason)))
      .finally(() => setBusy(false));
  }

  return {
    name, setName, description, setDescription, instructions, setInstructions,
    busy, error, saved, submit,
  };
}

async function postExtension(api: typeof fetch, extension: Record<string, unknown>): Promise<void> {
  const response = await api('/api/extensions', jsonInit('POST', extension));

  await ensureOk(response);
}

function skillFile(name: string, description: string, instructions: string): string {
  return `---\nname: ${JSON.stringify(name)}\ndescription: ${JSON.stringify(description)}\n---\n\n${instructions}\n`;
}
