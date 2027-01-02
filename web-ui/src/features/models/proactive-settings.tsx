import type { ToolSettings } from '@/features/settings/tool-settings-types';
import type { useToolSettings } from '@/features/settings/use-tool-settings';
import { Toggle } from '@/features/learning/settings/learning-controls';

/** The agent's default budget, for servers that do not report theirs. */
const DEFAULT_TOKENS = 4096;

/** Proactive compute while background jobs run. It needs no web access, so it is never locked by CODEBERG_WEB_USE. */
export function ProactiveSettings({ settings, busy, change }: {
  settings: ToolSettings;
  busy: boolean;
  change: ReturnType<typeof useToolSettings>['change'];
}) {
  return (
    <div className="space-y-3 border-t border-border pt-6">
      <Toggle label="Keep working while jobs run"
        description="Read code and plan next steps while a background job runs."
        impact={`Up to ${(settings.proactiveTokens ?? DEFAULT_TOKENS).toLocaleString('en')} extra tokens per wait`}
        checked={settings.proactive} disabled={busy}
        onChange={(value) => void change({ proactive: value })}
        details={<p>Answers arrive sooner. Change the limit with CODEBERG_PROACTIVE_TOKENS. Applies to new chat turns. <a href="/docs/tools#keep-working-while-a-job-runs" className="underline underline-offset-4">Learn more</a></p>} />
    </div>
  );
}
