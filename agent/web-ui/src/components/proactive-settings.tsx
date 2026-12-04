import type { ToolSettings } from '@agent/core/web/types.js';
import type { useToolSettings } from '../lib/use-tool-settings';
import { Toggle } from './learning-controls';

/** Proactive compute while background jobs run. It needs no web access, so it is never locked by CODEBERG_WEB_USE. */
export function ProactiveSettings({ settings, busy, change }: {
  settings: ToolSettings;
  busy: boolean;
  change: ReturnType<typeof useToolSettings>['change'];
}) {
  return (
    <div className="space-y-3 border-t border-border pt-6">
      <Toggle label="Keep working while jobs run"
        description="When the agent waits on a background job, it keeps reading code and preparing next steps first. Off by default."
        checked={settings.proactive} disabled={busy}
        onChange={(value) => void change({ proactive: value })} />
      <p className="max-w-prose text-sm leading-6 text-muted-foreground">
        Answers arrive sooner, but each wait can use extra chat-model tokens: 4,096 by default, set with
        CODEBERG_PROACTIVE_TOKENS. Applies to new chat turns.
        {' '}<a href="/docs/tools#keep-working-while-a-job-runs" className="underline underline-offset-4">How it works</a>
      </p>
    </div>
  );
}
