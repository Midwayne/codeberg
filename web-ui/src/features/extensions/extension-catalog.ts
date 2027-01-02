import { useEffect, useState } from 'react';

import { ensureOk } from '@/shared/api/http';

export interface McpEntry {
  name: string;
  kind: string;
  scope?: string;
  /** False when this project turned the server off; its configuration stays. */
  enabled?: boolean;
}

export interface SkillEntry {
  name: string;
  description: string;
  scope: string;
  /** False when this project turned the skill off; its files stay. */
  enabled?: boolean;
}

export interface ExtensionCatalog {
  /** False when MCP servers are turned off for every project with `CODEBERG_MCP_USE=false`. */
  mcpEnabled?: boolean;
  mcps: McpEntry[];
  skills: SkillEntry[];
  warnings: string[];
}

/** The configured extensions; bumping the revision reads them again. */
export function useExtensionCatalog(api: typeof fetch) {
  const [catalog, setCatalog] = useState<ExtensionCatalog>();
  const [revision, setRevision] = useState(0);
  const [catalogError, setCatalogError] = useState('');

  useEffect(() => {
    const controller = new AbortController();
    setCatalogError('');

    void api('/api/extensions', { signal: controller.signal })
      .then(async (response) => {
        await ensureOk(response);

        const next = (await response.json()) as ExtensionCatalog;
        if (!controller.signal.aborted) setCatalog(next);
      })
      .catch((reason: unknown) => {
        if (!controller.signal.aborted) setCatalogError(String(reason));
      });

    return () => controller.abort();
  }, [api, revision]);

  return { catalog, catalogError, setRevision, setCatalog };
}
