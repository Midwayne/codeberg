import { useEffect, useState } from 'react';

import { actionClass } from '@/shared/ui/button-styles';
import { subSettingsClass, Toggle } from '@/features/learning/settings/learning-controls';

import type { LearningSettings } from '@/features/learning/settings/learning-settings-api';
import {
  downloadPortableMemory,
  loadPortableStatus,
  type PortableFormat,
  type PortableStatus,
} from './portable-memory';
import { useProjectApi } from '@/features/projects/project-api';

type PortableSettingsProps = {
  settings: LearningSettings;
  busy: boolean;
  locked: boolean;
  set: (key: keyof LearningSettings, value: boolean) => void;
};

export function PortableSettings({ settings, busy, locked, set }: PortableSettingsProps) {
  const active = settings.enabled && settings.portable;

  // Refetch once each save finishes; a request during the save would see the old settings.
  const revision = busy ? undefined : JSON.stringify(settings);

  return (
    <div className="py-5">
      <Toggle
        label="Share memory with other agents"
        description="Keep a plain-facts memory pack for agents that can't read this code."
        impact="One model call per 6 findings to port · longer learning replies"
        details={<p>Covers data, APIs, fields, concepts, and procedures. New findings are added as Codeberg learns; existing ones are ported in the background.</p>}
        checked={settings.portable}
        disabled={locked}
        onChange={(value) => set('portable', value)}
      />
      <div className={subSettingsClass}>
        <Toggle
          label="Include how you work"
          description="Add your work-style notes to the pack. Needs Learn how you work."
          checked={settings.portableNotes}
          disabled={locked || !settings.portable || !settings.profile}
          onChange={(value) => set('portableNotes', value)}
          small
        />
        {active && <PortableDownloads revision={revision} />}
      </div>
    </div>
  );
}

const STATUS_POLL_MS = 10_000;

/** Fetched after each save, and every few seconds while findings are still being ported. */
function usePortableStatus(api: typeof fetch, revision?: string) {
  const [status, setStatus] = useState<PortableStatus>();
  const [tick, setTick] = useState(0);

  useEffect(() => {
    if (revision === undefined) return;

    let active = true;

    loadPortableStatus(api)
      .then((next) => active && setStatus(next))
      .catch(() => active && setStatus(undefined));

    return () => {
      active = false;
    };
  }, [api, revision, tick]);

  const porting = Boolean(status?.pending && status.learning_model && !status.stalled);

  useEffect(() => {
    if (!porting) return;

    const timer = setTimeout(() => setTick((value) => value + 1), STATUS_POLL_MS);

    return () => clearTimeout(timer);
  }, [porting, status]);

  return status;
}

function stalledText({ error, outage }: NonNullable<PortableStatus['stalled']>): string {
  const resumes = outage ? 'it resumes on its own after the outage' : 'it resumes when those findings change';

  return `porting stopped: ${error}; ${resumes}`;
}

/** Why some findings are not in the pack yet, if any are missing. */
export function portableBacklog(status: PortableStatus): string {
  const waiting = status.learning_model ? 'waiting to be ported' : 'need a learning model in Models';
  const parts = [
    ...(status.stalled ? [stalledText(status.stalled)] : []),
    ...(status.pending && !status.stalled ? [`${status.pending} ${waiting}`] : []),
    ...(status.skipped ? [`${status.skipped} could not be ported until they change`] : []),
  ];

  return parts.map((part) => ` · ${part}`).join('');
}

function PortableStatusLine({ status }: { status?: PortableStatus }) {
  if (!status) return null;

  return (
    <p className="text-xs leading-5 text-muted-foreground">
      {status.entries} findings · {status.notes} notes{portableBacklog(status)}. Other agents can read{' '}
      <code className="break-all">{status.markdown_path}</code>
    </p>
  );
}

function PortableDownloads({ revision }: { revision?: string }) {
  const { fetch: api } = useProjectApi();
  const status = usePortableStatus(api, revision);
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
      <PortableStatusLine status={status} />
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
