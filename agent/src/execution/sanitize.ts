const MAX_ERROR_CHARS = 512;

const SECRET_PATTERNS: readonly RegExp[] = [
  /(Bearer\s+)[A-Za-z0-9._~+/=-]+/gi,
  /(Basic\s+)[A-Za-z0-9+/=]+/gi,
  /\bsk-(?:ant|proj|live|test)?-[A-Za-z0-9_-]{8,}\b/g,
  /\bsk-[A-Za-z0-9_-]{16,}\b/g,
  /\bAIza[0-9A-Za-z_-]{16,}\b/g,
  /\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{16,}\b/g,
  /\bxox[baprs]-[A-Za-z0-9-]{10,}\b/g,
  /((?:api[_-]?key|token|secret|password|authorization)\s*[=:]\s*)[^\s,;'"`]+/gi,
];

/** Redacts likely credentials and bounds error length before crossing the stdio boundary. */
export function sanitizeError(error: unknown, fallback = 'execution_failed'): string {
  const raw = rawMessage(error).trim();
  if (!raw) return fallback;

  let text = raw.replace(/[\r\n]+/g, ' ');

  for (const pattern of SECRET_PATTERNS) {
    text = text.replace(pattern, (...args: unknown[]) => {
      const prefix = typeof args[1] === 'string' ? args[1] : '';

      return `${prefix}[redacted]`;
    });
  }

  if (text.length > MAX_ERROR_CHARS) {
    return `${text.slice(0, MAX_ERROR_CHARS - 3)}...`;
  }

  return text;
}

function rawMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === 'string') return error;

  return '';
}
