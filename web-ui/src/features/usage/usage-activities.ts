import { USAGE_KINDS, type UsageKind } from './types';

export const usageActivityLabels: Record<UsageKind, string> = {
  chat: 'Chat',
  learning: 'Learning',
  decisions: 'Decisions',
  browser: 'Browser Use',
};

export const usageActivities = USAGE_KINDS.map((kind) => [kind, usageActivityLabels[kind]] as const);
