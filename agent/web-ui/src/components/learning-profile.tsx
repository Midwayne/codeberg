import { Toggle } from './learning-controls';

import type { LearningSettings } from '../lib/learning-settings';

type ProfileSettingsProps = {
  settings: LearningSettings;
  locked: boolean;
  set: (key: keyof LearningSettings, value: boolean) => void;
};

export function ProfileSettings({ settings, locked, set }: ProfileSettingsProps) {
  return (
    <div className="pb-5">
      <Toggle
        label="Learn how you work"
        description="Remember your preferences, terms, and ongoing work."
        impact="Model call per rating reason · adds chat context"
        checked={settings.profile}
        disabled={locked}
        onChange={(value) => set('profile', value)}
        details={<p>Ask the agent to remember or forget something, or give a reason with a rating. Notes also cover where things live. Rating reasons need Record chats and feedback.</p>}
      />
    </div>
  );
}
