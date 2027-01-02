import { useId, type ReactNode } from 'react';

import { Reveal } from '@/shared/ui/reveal';

import '@/shared/ui/switch.css';

type ComponentsProps = { label: string; disabled: boolean; children: ReactNode };

export function Components({ label, disabled, children }: ComponentsProps) {
  return (
    <details className="mt-2 border-t border-border">
      <summary
        className={`min-h-11 cursor-pointer py-3 text-sm ${disabled ? 'text-muted-foreground' : 'text-foreground'}`}
      >
        {label}
      </summary>
      <div className="grid gap-x-6 sm:grid-cols-2">{children}</div>
    </details>
  );
}

type ToggleProps = {
  label: string;
  description?: string;
  impact?: string;
  details?: ReactNode;
  detailsLabel?: string;
  checked: boolean;
  disabled: boolean;
  onChange: (value: boolean) => void;
  small?: boolean;
};

export function Toggle({ label, description, impact, details, detailsLabel, checked, disabled, onChange, small = false }: ToggleProps) {
  const id = useId();

  return (
    <div data-setting-row={small ? undefined : ''}>
      <label className="flex min-h-11 cursor-pointer items-start justify-between gap-4 py-3 has-disabled:cursor-default">
        <span className="min-w-0">
          <span className={`block ${small ? 'text-sm' : 'text-[0.9375rem] tracking-[-0.015em]'}`}>{label}</span>
          {description && (
            <span id={id} className="mt-1 block max-w-prose text-sm leading-6 text-muted-foreground">
              {description}
            </span>
          )}
          {impact && <span className="setting-impact">{impact}</span>}
        </span>
        <input
          type="checkbox"
          role="switch"
          checked={checked}
          disabled={disabled}
          aria-label={label}
          aria-checked={checked}
          aria-describedby={description ? id : undefined}
          onChange={(event) => onChange(event.currentTarget.checked)}
          className="setting-switch mt-0.5 focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-ring"
        />
      </label>
      {details && <SettingDetails label={detailsLabel}>{details}</SettingDetails>}
    </div>
  );
}

/* Folded explanation under a setting: paragraphs read as muted prose. */
export function SettingDetails({ label = 'How it works', children }: { label?: string; children: ReactNode }) {
  return (
    <div className="-mt-1 pb-2">
      <Reveal label={label}>
        <div className="max-w-prose space-y-2 pb-1 text-sm leading-6 text-muted-foreground">{children}</div>
      </Reveal>
    </div>
  );
}

/* Sub-options sit under a setting's card: indented on the left, and inset on
   the right by the card's padding and border so their switches line up. */
export const subSettingsClass = 'pl-4 pr-[calc(1rem+1px)] sm:pl-5';

/* A parent setting's finer options, folded until the reader opens them. */
export function SubSettings({ count, children }: { count: number; children: ReactNode }) {
  return (
    <div className={subSettingsClass}>
      <Reveal label={`${count} ${count === 1 ? 'option' : 'options'}`}>{children}</Reveal>
    </div>
  );
}
