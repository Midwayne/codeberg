import type { UsageFilter, UsageReport } from './types';
import { ensureOk, readJson } from '@/shared/api/http';

export type UsageRange = { start: string; end: string };
export const usagePresets = [['1d', '1d'], ['7d', '7d'], ['30d', '30d'], ['mtd', 'MTD'], ['last-month', 'Last month']] as const;
const date = (timestamp: number) => new Date(timestamp).toISOString().slice(0, 10);

export function usageRange(preset: string, now = new Date()): UsageRange {
  const today = Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate());
  const month = Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), 1);

  if (preset === 'last-month') return { start: date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth() - 1, 1)), end: date(month) };

  return { start: date(preset === 'mtd' ? month : today - (Number.parseInt(preset) - 1) * 86_400_000),
    end: date(today + 86_400_000) };
}

export const inclusiveEnd = (end: string) => date(Date.parse(end) - 86_400_000);
export const exclusiveEnd = (end: string) => end ? date(Date.parse(end) + 86_400_000) : '';
export const usageQuery = (range: UsageRange, page = 1, kind: UsageFilter = 'all') => new URLSearchParams({ ...range, page: String(page), kind }).toString();

export async function loadUsage(range: UsageRange, page: number, api: typeof fetch, signal: AbortSignal, kind: UsageFilter = 'all'): Promise<UsageReport> {
  const response = await api(`/api/settings/usage?${usageQuery(range, page, kind)}`, { cache: 'no-store', signal });
  return readJson<UsageReport>(response);
}

export async function exportUsage(range: UsageRange, api: typeof fetch, kind: UsageFilter = 'all') {
  const response = await api(`/api/settings/usage?${usageQuery(range, 1, kind)}&format=csv`, { cache: 'no-store' });
  await ensureOk(response);

  const url = URL.createObjectURL(await response.blob());
  const link = document.createElement('a');
  link.href = url;
  link.download = `codeberg-usage-${kind}-${range.start}.csv`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

let tokenFormatter: Intl.NumberFormat | undefined;

export function formatTokens(value: number) {
  tokenFormatter ??= new Intl.NumberFormat(undefined, { notation: 'compact', maximumFractionDigits: 1 });

  return tokenFormatter.format(value);
}
