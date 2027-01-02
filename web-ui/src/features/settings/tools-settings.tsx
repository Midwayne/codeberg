import { BrowserUseSettings } from './browser-use-settings';
import { ProactiveSettings } from '@/features/models/proactive-settings';
import type { ToolSettings } from './tool-settings-types';
import { useToolSettings } from './use-tool-settings';
import { LoadingBoundary } from '@/shared/ui/loading';
import { Toggle } from '@/features/learning/settings/learning-controls';

export function ToolsSettings() {
  return <ToolsSettingsView {...useToolSettings()} />;
}

export function ToolsSettingsView({ settings, busy, error, refresh, change }: ReturnType<typeof useToolSettings>) {
  return (
    <section className="space-y-6" aria-labelledby="tools-settings-heading">
      <div className="space-y-2">
        <h2 id="tools-settings-heading" className="settings-panel-heading text-lg font-semibold">Tools</h2>
        <p className="max-w-prose text-sm leading-6 text-muted-foreground">
          Optional tools for the agent, in all projects.
        </p>
      </div>
      {error && <div role="alert" className="text-sm text-destructive">{error}{' '}
        <button className="underline underline-offset-4" onClick={() => void refresh()}>Retry</button>
      </div>}
      <LoadingBoundary loading={!settings && !error} label="Loading tool settings…" kind="control">
        {settings && <div className="space-y-4">
          <Toggle label="Web search" description="Search the public web for docs and answers."
            checked={settings.webSearch} disabled={busy || !settings.allowed} onChange={(value) => void change(value)}
            details={<p>Off stops the local search service and cancels setup. URL fetching and code search still work. An external search service is managed separately.</p>} />
          <SearchServiceStatus settings={settings} />
          <BrowserUseSettings settings={settings} busy={busy} change={change} />
          <ProactiveSettings settings={settings} busy={busy} change={change} />
        </div>}
      </LoadingBoundary>
      <p role="status" className="text-xs text-muted-foreground">{busy ? 'Saving…' : 'Saves automatically.'}</p>
    </section>
  );
}

function SearchServiceStatus({ settings }: { settings: ToolSettings }) {
  const messages = {
    disabled: 'Web search is off. The local search service is stopped.',
    starting: 'Setting up web search… the first run can take minutes. Turn it off to cancel.',
    ready: settings.provider === 'external' ? 'Using your external search service.' : 'Web search is ready.',
    error: 'Web search needs attention. Check the message and retry.',
    unavailable: 'Start Codeberg with the launcher, or set an external SearXNG service and restart.',
  };

  return <p role={settings.status === 'error' ? 'alert' : 'status'} className="max-w-prose text-xs leading-5 text-muted-foreground">
    {messages[settings.status]}{settings.message && ` ${settings.message}`}
  </p>;
}
