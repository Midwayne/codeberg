import { useExtensionToggles } from './use-extension-toggles';

/** The MCP servers panel: configured servers and turning each on or off for the project. */
export function useMcpServers(api: typeof fetch) {
  const { catalog, overlay, ...toggles } = useExtensionToggles(api, 'mcp');

  return {
    servers: overlay(catalog?.mcps),
    mcpEnabled: catalog?.mcpEnabled !== false,
    warnings: catalog?.warnings ?? [],
    ...toggles,
  };
}
