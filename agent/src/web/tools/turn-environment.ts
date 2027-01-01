const switches = [
  'CODEBERG_WEB_SEARCH_USE',
  'CODEBERG_BROWSER_USE',
  'CODEBERG_BROWSER_VISION',
  'CODEBERG_PROACTIVE_USE',
] as const;

export function disabledEnvironment(path: string): NodeJS.ProcessEnv {
  return {
    CODEBERG_WEB_SEARCH_USE: 'false',
    CODEBERG_SEARXNG_URL: '',
    CODEBERG_BROWSER_USE: 'false',
    CODEBERG_BROWSER_VISION: 'false',
    CODEBERG_BROWSER_SETTINGS_PATH: path,
    CODEBERG_PROACTIVE_USE: 'false',
  };
}

/** A turn must never inherit arbitrary process variables from a control reply. */
export function turnEnvironment(value: unknown, path: string): NodeJS.ProcessEnv {
  const safe = disabledEnvironment(path);
  if (!value || typeof value !== 'object' || Array.isArray(value)) return safe;

  const input = value as Record<string, unknown>;
  if (Object.keys(input).some((key) => !Object.hasOwn(safe, key))) return safe;
  if (input.CODEBERG_BROWSER_SETTINGS_PATH !== path) return safe;

  const url = input.CODEBERG_SEARXNG_URL;
  if (typeof url !== 'string' || Boolean(url) !== (input.CODEBERG_WEB_SEARCH_USE === 'true')) return safe;

  const result: NodeJS.ProcessEnv = { ...safe, CODEBERG_SEARXNG_URL: url };
  for (const key of switches) {
    const flag = input[key];
    if (flag !== 'true' && flag !== 'false') return safe;

    result[key] = flag;
  }

  return result;
}
