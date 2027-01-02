import { useState } from 'react';

import { ensureOk, jsonInit } from '@/shared/api/http';
import { useExtensionCatalog, type ExtensionCatalog } from './extension-catalog';

type ToggleKind = 'mcp' | 'skill';

type Listed = { name: string; enabled?: boolean };

/** Configured MCP servers or skills, and turning each on or off for the project. */
export function useExtensionToggles(api: typeof fetch, kind: ToggleKind) {
  const { catalog, catalogError, setRevision, setCatalog } = useExtensionCatalog(api);

  // Choices still being saved, laid over the catalog so a late catalog load cannot undo them.
  const [pending, setPending] = useState<Record<string, boolean>>({});
  const [error, setError] = useState('');

  async function toggle(name: string, enabled: boolean): Promise<void> {
    setError('');
    setPending((current) => ({ ...current, [name]: enabled }));

    try {
      await ensureOk(await api('/api/extensions', jsonInit('PATCH', { kind, name, enabled })));

      setCatalog((current) => current && withEnabled(current, kind, name, enabled));
    } catch (reason) {
      setError(`Could not turn ${name} ${enabled ? 'on' : 'off'}. ${String(reason)}`);
    } finally {
      setPending((current) => withoutKey(current, name));
    }
  }

  function overlay<T extends Listed>(entries: T[] | undefined): T[] | undefined {
    return entries?.map((entry) => (entry.name in pending ? { ...entry, enabled: pending[entry.name] } : entry));
  }

  return {
    catalog,
    overlay,
    loading: !catalog && !catalogError,
    catalogError,
    retry: () => setRevision((value) => value + 1),
    pending: Object.keys(pending),
    error,
    toggle,
  };
}

function withEnabled(catalog: ExtensionCatalog, kind: ToggleKind, name: string, enabled: boolean): ExtensionCatalog {
  const flip = <T extends Listed>(entries: T[]) =>
    entries.map((entry) => (entry.name === name ? { ...entry, enabled } : entry));

  return kind === 'mcp' ? { ...catalog, mcps: flip(catalog.mcps) } : { ...catalog, skills: flip(catalog.skills) };
}

function withoutKey(record: Record<string, boolean>, key: string): Record<string, boolean> {
  const next = { ...record };
  delete next[key];

  return next;
}
