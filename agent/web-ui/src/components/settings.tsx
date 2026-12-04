import type { CleanupPanelView } from './cleanup';
import { OpenConfigDirectory } from './config-directory';
import { SettingsNavigation, SettingsPanels } from './settings-navigation';
import { sections } from './settings-styles';

import { ArrowLeft, ChevronRight } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

import './settings.css';

type SettingsProps = { onClose: () => void; onLearningSaved?: () => void; backLabel?: string };

type SectionId = (typeof sections)[number]['id'];

export function Settings({ onClose, onLearningSaved, backLabel = 'Back to chats' }: SettingsProps) {
  const [section, setSection] = useState<SectionId>('appearance');
  const heading = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    heading.current?.focus();
  }, []);

  return (
    <main className="settings-page min-h-0 flex-1 overflow-y-auto">
      <div className="settings-shell">
        <aside className="settings-aside">
          <button type="button" onClick={onClose} aria-label={backLabel} className="settings-back">
            <ArrowLeft aria-hidden="true" className="size-4" />
            <span>{backLabel}</span>
          </button>
          <SettingsNavigation section={section} setSection={setSection} />
        </aside>

        <div className="settings-content">
          <header className="settings-header">
            <SettingsTitle ref={heading} section={section} />
            <OpenConfigDirectory />
          </header>
          <SettingsPanels section={section} onLearningSaved={onLearningSaved} />
        </div>
      </div>
    </main>
  );
}

type SettingsTitleProps = { section: SectionId; ref: React.Ref<HTMLHeadingElement> };

/* A breadcrumb title: the muted parent, then the open section. */
function SettingsTitle({ section, ref }: SettingsTitleProps) {
  const current = sections.find((item) => item.id === section);

  return (
    <h1 ref={ref} tabIndex={-1} className="settings-title">
      <span className="settings-title-parent">Settings</span>{' '}
      <ChevronRight aria-hidden="true" className="settings-title-chevron" />{' '}
      <span>{current?.label}</span>
    </h1>
  );
}

export type CleanupPreviewErrorProps = { state: Parameters<typeof CleanupPanelView>[0] };

export { ResourceUsageView } from './resource-usage';

export { CleanupOptions } from './cleanup-options';
