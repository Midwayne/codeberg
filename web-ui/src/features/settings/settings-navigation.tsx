import { CanvasSettings } from '@/features/canvas/settings';
import { ToolsSettings } from './tools-settings';
import { sectionGroups, sections } from './settings-styles';

import { ProjectExtensions } from '@/features/extensions/extensions';
import { LearningSettingsPanel } from '@/features/learning/settings/learning-settings';
import { AppearancePanel } from '@/features/themes/appearance';
import { ProjectsPanel } from '@/features/projects/project-list';
import { Fragment } from 'react';

import type { Settings } from './settings';
import { ResourceUsagePanel } from './resource-usage';
import { CleanupPanel } from './cleanup';
import { ModelUsagePanel } from '@/features/usage/model-usage';
import { ScheduledRunsPanel } from '@/features/schedules/scheduled-runs';
import { UpdatesPanel } from '@/features/update/updates-panel';

type SettingsSection = (typeof sections)[number]['id'];

type SettingsNavigationProps = {
  section: SettingsSection;
  setSection: React.Dispatch<React.SetStateAction<SettingsSection>>;
};

export function SettingsNavigation({ section, setSection }: SettingsNavigationProps) {
  return (
    <nav role="tablist" aria-label="Settings sections" aria-orientation="vertical" className="settings-nav">
      {sectionGroups.map((group) => (
        <Fragment key={group}>
          <div role="presentation" aria-hidden="true" data-settings-group={group} className="settings-nav-caption">
            {group}
          </div>
          {sections
            .filter((item) => item.group === group)
            .map(({ id, label, shortLabel }) => (
              <SettingsTab
                key={id}
                id={id}
                label={label}
                section={section}
                setSection={setSection}
                shortLabel={shortLabel}
              />
            ))}
        </Fragment>
      ))}
    </nav>
  );
}

type SettingsPanelsProps = Pick<Parameters<typeof Settings>[0], 'onLearningSaved'> & {
  section: SettingsSection;
};

export function SettingsPanels({ section, onLearningSaved }: SettingsPanelsProps) {
  return (
    <div className="min-w-0">
      {sections.map(({ id }) => (
        <div
          key={id}
          role="tabpanel"
          id={`settings-panel-${id}`}
          aria-labelledby={`settings-tab-${id}`}
          hidden={section !== id}
          tabIndex={0}
          className="settings-panel focus-visible:outline-2 focus-visible:outline-ring"
        >
          {section === id && (
            <>
              {id === 'appearance' && <AppearancePanel />}
              {id === 'projects' && <ProjectsPanel />}
              {id === 'tools' && <ToolsSettings />}
              {id === 'schedules' && <ScheduledRunsPanel />}
              {id === 'mcps' && <ProjectExtensions kind="mcp" />}
              {id === 'skills' && <ProjectExtensions kind="skill" />}
              {id === 'canvas' && <CanvasSettings />}
              {id === 'learning' && <LearningSettingsPanel onSaved={onLearningSaved} />}
              {id === 'usage' && <ModelUsagePanel />}
              {id === 'resources' && <ResourceUsagePanel />}
              {id === 'cleanup' && <CleanupPanel />}
              {id === 'updates' && <UpdatesPanel />}
            </>
          )}
        </div>
      ))}
    </div>
  );
}

type SettingsTabProps = Pick<Parameters<typeof SettingsNavigation>[0], 'section' | 'setSection'> & {
  id: SettingsSection;
  label: (typeof sections)[number]['label'];
  shortLabel: (typeof sections)[number]['shortLabel'];
};

function SettingsTab({ id, label, section, setSection, shortLabel }: SettingsTabProps) {
  function onKeyDown(event: React.KeyboardEvent<HTMLButtonElement>) {
    const index = sections.findIndex((item) => item.id === id);
    const next = nextTabIndex(event.key, index);
    if (next === undefined) return;

    event.preventDefault();
    setSection(sections[next]!.id);

    const tabs = event.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>('[role="tab"]');
    tabs?.[next]?.focus();
  }

  return (
    <button
      type="button"
      role="tab"
      id={`settings-tab-${id}`}
      aria-label={label}
      aria-selected={section === id}
      aria-controls={`settings-panel-${id}`}
      tabIndex={section === id ? 0 : -1}
      onClick={() => setSection(id)}
      onKeyDown={onKeyDown}
      className="settings-nav-tab"
    >
      <span className="md:hidden">{shortLabel}</span>
      <span className="hidden md:inline">{label}</span>
    </button>
  );
}

/* Arrow keys wrap around; Home and End jump to the first and last section. */
function nextTabIndex(key: string, index: number) {
  const last = sections.length - 1;

  if (key === 'Home') return 0;
  if (key === 'End') return last;
  if (key === 'ArrowRight' || key === 'ArrowDown') return index === last ? 0 : index + 1;
  if (key === 'ArrowLeft' || key === 'ArrowUp') return index === 0 ? last : index - 1;

  return undefined;
}
