import type { SubagentSettings as Settings } from '@agent/core/model-types.js';

import { ModelRole } from './model-role';
import { OptionalModel } from './optional-model';

import type { CatalogModel } from '../lib/models';

type SubagentSettingsProps = {
  models: readonly CatalogModel[];
  value: Settings;
  /** The summary model's name, which an unset subagent model follows. */
  follows?: string;
  onChange: (value: Settings) => void;
};

/** Whether the agent may start parallel subagents, and the model they run on. */
export function SubagentSettings({ models, value: settings, follows, onChange }: SubagentSettingsProps) {
  return (
    <ModelRole
      label="Subagents"
      caption="Parallel checks, each making its own model calls."
      toggle={{ checked: settings.enabled, onChange: (enabled) => onChange({ ...settings, enabled }) }}
      details={
        <p>
          The agent can split independent checks, such as health, metrics, and logs for several
          services, across subagents. A small, fast model keeps them cheap; the chat model reviews
          every report and writes the answer. Applies to the next message.{' '}
          <a href="/docs/tools#split-work-across-subagents" className="underline underline-offset-2">How subagents work</a>
        </p>
      }
    >
      <OptionalModel
        id="subagent"
        models={models}
        value={settings.model}
        fallback="Same as summary"
        follows={follows}
        disabled={!settings.enabled}
        onChange={(model) => onChange({ ...settings, model })}
      />
    </ModelRole>
  );
}
