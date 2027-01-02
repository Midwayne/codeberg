import { useId, type ReactNode } from 'react';

import { SettingDetails } from '@/features/learning/settings/learning-controls';

import './model-settings.css';

type RoleSwitch = { checked: boolean; onChange: (checked: boolean) => void };

type ModelRoleProps = {
  label: string;
  /** One line on what the role does; shown under its name. */
  caption: ReactNode;
  /** An on/off switch beside the name, for roles that can be turned off. */
  toggle?: RoleSwitch;
  /** Longer explanation, folded under "How it works". */
  details?: ReactNode;
  /** A status the reader should see without opening the details. */
  notice?: ReactNode;
  /** Only a model picker, with no effort beside it. */
  single?: boolean;
  children: ReactNode;
};

/** One model role as a row in a hairline card: name, caption, switch, and its pickers side by side. */
export function ModelRole({ label, caption, toggle, details, notice, single, children }: ModelRoleProps) {
  const captionId = useId();

  return (
    <fieldset className="model-role" aria-describedby={captionId}>
      <legend className="sr-only">{label}</legend>

      <div className="model-role-head">
        <div className="min-w-0">
          <p className="model-role-name" aria-hidden="true">{label}</p>
          <p id={captionId} className="model-role-caption">{caption}</p>
        </div>

        {toggle && (
          <input
            type="checkbox"
            role="switch"
            aria-label={label}
            aria-checked={toggle.checked}
            checked={toggle.checked}
            onChange={(event) => toggle.onChange(event.currentTarget.checked)}
            className="setting-switch mt-0.5 focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-ring"
          />
        )}
      </div>

      <div className="model-role-picks" data-single={single || undefined}>{children}</div>

      {notice && <p className="model-role-notice">{notice}</p>}
      {details && <SettingDetails>{details}</SettingDetails>}
    </fieldset>
  );
}

type ModelGroupProps = { caption: string; children: ReactNode };

/** A captioned hairline card of roles, like a Settings group. */
export function ModelGroup({ caption, children }: ModelGroupProps) {
  return (
    <section className="model-group" aria-label={caption}>
      <h3 className="model-group-caption">{caption}</h3>
      <div className="model-group-card">{children}</div>
    </section>
  );
}
