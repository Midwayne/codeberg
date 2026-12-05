import { useState } from 'react';

import { ensureOk, jsonInit } from './http';
import { useExtensionCatalog, type ExtensionCatalog } from './use-extensions';

/** The MCP servers panel: configured servers and turning each on or off for the project. */
export function useMcpServers(api: typeof fetch) {
  const { catalog, catalogError, setRevision, setCatalog } = useExtensionCatalog(api);

  // Choices still being saved, laid over the catalog so a late catalog load cannot undo them.
  const [pending, setPending] = useState<Record<string, boolean>>({});
  const [error, setError] = useState('');

  async function toggle(name: string, enabled: boolean): Promise<void> {
    setError('');
    setPending((current) => ({ ...current, [name]: enabled }));

    try {
      await ensureOk(await api('/api/extensions', jsonInit('PATCH', { name, enabled })));

      setCatalog((current) => current && withEnabled(current, name, enabled));
    } catch (reason) {
      setError(`Could not turn ${name} ${enabled ? 'on' : 'off'}. ${String(reason)}`);
    } finally {
      setPending((current) => withoutKey(current, name));
    }
  }

  return {
    servers: catalog?.mcps.map((server) =>
      server.name in pending ? { ...server, enabled: pending[server.name] } : server,
    ),
    mcpEnabled: catalog?.mcpEnabled !== false,
    warnings: catalog?.warnings ?? [],
    loading: !catalog && !catalogError,
    catalogError,
    retry: () => setRevision((value) => value + 1),
    pending: Object.keys(pending),
    error,
    toggle,
  };
}

function withEnabled(catalog: ExtensionCatalog, name: string, enabled: boolean): ExtensionCatalog {
  return {
    ...catalog,
    mcps: catalog.mcps.map((server) => (server.name === name ? { ...server, enabled } : server)),
  };
}

function withoutKey(record: Record<string, boolean>, key: string): Record<string, boolean> {
  const next = { ...record };
  delete next[key];

  return next;
}
