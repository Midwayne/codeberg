import { Toggle } from '@/features/learning/settings/learning-controls';
import { BrowserUseSpend } from '@/features/usage/browser-use-spend';

import type { ToolSettings } from './tool-settings-types';
import type { useToolSettings } from './use-tool-settings';

type BrowserUseSettingsProps = {
  settings: ToolSettings;
  busy: boolean;
  change: ReturnType<typeof useToolSettings>['change'];
};

export function BrowserUseSettings({ settings, busy, change }: BrowserUseSettingsProps) {
  return (
    <div className="space-y-3 border-t border-border pt-6">
      <Toggle
        label="Browser Use"
        description="Hand browser tasks to a separate local agent."
        impact="Billed by your model provider"
        checked={settings.browserUse}
        disabled={busy || !settings.allowed}
        onChange={(value) => void change({ browserUse: value })}
        details={(
          <>
            <p>
              A browser opens only when the agent delegates a task, and closes after unless you ask to leave it open
              to continue in it later. New sessions use a fresh profile; retained browsers keep their tabs and logins.
            </p>
            <p>Off cancels active browser tasks and closes retained browsers. Finished actions stay done.</p>
            <p>
              Requires uv and Chrome or Chromium. First use downloads Python and Browser Use. Uses your chat model
              unless a browser model is set.{' '}
              <a href="/docs/browser-use" className="underline underline-offset-4">Setup guide</a>
            </p>
          </>
        )}
      />

      <BrowserUseSpend enabled={settings.browserUse} />

      <Toggle
        label="Browser vision"
        description="Let the browser agent use screenshots."
        checked={settings.browserVision}
        disabled={busy || !settings.allowed}
        onChange={(value) => void change({ browserVision: value })}
        details={(
          <p>
            Browser Use needs a model with vision input support in models.yml, even when screenshots are off.
            Changes apply from the next browser task.
          </p>
        )}
      />
    </div>
  );
}
