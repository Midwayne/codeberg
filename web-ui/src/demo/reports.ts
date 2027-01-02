import { USAGE_KINDS, type UsageRecord, type UsageReport } from '@/features/usage/types';
import { summarizeUsage } from '@/features/usage/summary';
import type { ResourceSample, ResourceUsage } from '@/features/settings/resources';

const demoTokens = {
  chat: { inputTokens: 12000, outputTokens: 2400 },
  learning: { inputTokens: 6000, outputTokens: 800 },
  decisions: { inputTokens: 1500, outputTokens: 0 },
  browser: { inputTokens: 9000, outputTokens: 1100 },
};

export function usageReport(url: URL): UsageReport {
  const start = url.searchParams.get('start') ?? '2026-10-01';
  const end = url.searchParams.get('end') ?? '2026-10-08';
  const kind = url.searchParams.get('kind') ?? 'all';
  const page = Number(url.searchParams.get('page') ?? 1);
  const records: UsageRecord[] = USAGE_KINDS.map((activity, index) => ({
    id: `demo-${activity}`, timestamp: Date.parse(start) + index * 60_000,
    model: activity === 'decisions' ? 'Demo decisions' : 'Demo model', key: `demo:${activity === 'decisions' ? 'decisions' : 'model'}`,
    kind: activity, projectName: 'Codeberg demo',
    ...demoTokens[activity],
    cacheReadTokens: 0, cacheWriteTokens: 0, costUsd: null,
  }));
  const rows = records.filter((row) => kind === 'all' || row.kind === kind);

  return {
    ...summarizeUsage(rows), start, end, page, pageSize: 25,
    records: rows.slice((page - 1) * 25, page * 25),
  };
}

export function resourceReport(): ResourceUsage {
  const current: ResourceSample = {
    timestamp: Date.now(), cpu: { usedPercent: 2.5, corePercent: 20, cores: 8 },
    memory: { usedBytes: 256 * 1024 ** 2, totalBytes: 16 * 1024 ** 3 },
    disk: { totalBytes: 512 * 1024 ** 3, availableBytes: 320 * 1024 ** 3, codebergBytes: 120 * 1024 ** 2 },
    processes: [{ pid: 100, name: 'Demo web server', cpuPercent: 2.5, memoryBytes: 256 * 1024 ** 2 }],
    scope: 'web-process',
  };
  const history = Array.from({ length: 30 }, (_, i) => ({ ...current,
    timestamp: current.timestamp - (29 - i) * 10_000,
    cpu: { ...current.cpu, usedPercent: 2 + Math.sin(i / 3), corePercent: 16 + Math.sin(i / 3) * 8 },
  }));

  return { current, history, retentionMs: 3600_000, sampleIntervalMs: 10_000 };
}
