import { ModelRole } from './model-role';
import { OptionalModel } from './optional-model';

import type { CatalogModel, ModelSelection } from '../lib/models';

type SummarySettingsProps = {
  models: readonly CatalogModel[];
  value?: ModelSelection | null;
  /** The chat model's name, which an unset summary model follows. */
  follows?: string;
  onChange: (value: ModelSelection | null) => void;
};

/** Model that condenses older chat history. Unset follows the chat model. */
export function SummarySettings({ models, value, follows, onChange }: SummarySettingsProps) {
  return (
    <ModelRole
      label="Summaries"
      caption="Condenses older history in long chats."
      details={
        <p>
          Runs when a chat nears its context budget. A smaller model lowers that cost; the chat
          model still writes every answer. Applies to the next message.
        </p>
      }
    >
      <OptionalModel id="summary" models={models} value={value} fallback="Same as chat" follows={follows}
        onChange={onChange} />
    </ModelRole>
  );
}
