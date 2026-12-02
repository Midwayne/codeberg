import { useState } from 'react';

import { actionClass } from './button-styles';
import { Toggle } from './learning-controls';

import type { LearningSettings } from '../lib/learning-settings';
import { downloadPortableMemory, type PortableFormat } from '../lib/portable-memory';
import { useProjectApi } from '../lib/project-api';

type PortableSettingsProps = {
  settings: LearningSettings;
  locked: boolean;
  set: (key: keyof LearningSettings, value: boolean) => void;
};

export function PortableSettings({ settings, locked, set }: PortableSettingsProps) {
  const active = settings.enabled && settings.portable;

  return (
    <div className="py-5">
      <Toggle
        label="Share memory with other agents"
        description="Build a self-contained memory pack from confirmed findings and procedures, with quoted source, for agents that cannot read this codebase. Off until you turn it on; packs are built only when you download them."
        impact="No model calls · local file only"
        checked={settings.portable}
        disabled={locked}
        onChange={(value) => set('portable', value)}
      />
      <div className="pl-4 sm:pl-5">
        <Toggle
          label="Include how you work"
          description="Add your work-style notes to the pack. Needs Learn how you work."
          checked={settings.portableNotes}
          disabled={locked || !settings.portable || !settings.profile}
          onChange={(value) => set('portableNotes', value)}
          small
        />
        {active && <PortableDownloads />}
      </div>
    </div>
  );
}

function PortableDownloads() {
  const { fetch: api } = useProjectApi();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  async function download(format: PortableFormat) {
    setBusy(true);
    setError('');

    try {
      await downloadPortableMemory(format, api);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-2 py-3">
      <div className="flex flex-wrap gap-2">
        <button type="button" className={actionClass} disabled={busy} onClick={() => void download('markdown')}>
          Download Markdown
        </button>
        <button type="button" className={actionClass} disabled={busy} onClick={() => void download('json')}>
          Download JSON
        </button>
      </div>
      {error && (
        <p role="alert" className="text-sm leading-6 text-destructive">
          Could not build the memory pack. {error}
        </p>
      )}
    </div>
  );
}
