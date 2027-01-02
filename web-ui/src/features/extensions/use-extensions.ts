import { useState } from 'react';

import type { Project } from '@/features/projects/project-api';
import { useExtensionToggles } from './use-extension-toggles';

type ExtensionsOptions = { project: Project; api: typeof fetch };

/** The skills panel: configured skills with their switches, and importing more. */
export function useExtensions({ project, api }: ExtensionsOptions) {
  const { catalog, overlay, ...toggles } = useExtensionToggles(api, 'skill');
  const [scope, setScope] = useState('project');
  const [importing, setImporting] = useState(false);

  return {
    project,
    api,
    skills: overlay(catalog?.skills),
    scope,
    setScope,
    importing,
    setImporting,
    ...toggles,
  };
}
