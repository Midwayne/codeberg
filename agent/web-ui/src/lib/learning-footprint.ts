import { learningRecall } from '@agent/core/learning/preferences';

import type { LearningSettings } from './learning-settings';

/* How a learning feature spends: model calls on its own, a call each time it is
   used, extra context in chats, or nothing at all. */
export type FeatureCost = 'background' | 'per-use' | 'context' | 'free';

export type FootprintFeature = { id: string; label: string; cost: FeatureCost; on: boolean };

export type LearningFootprint = {
  features: FootprintFeature[];
  score: number;
  level: 'Paused' | 'Light' | 'Moderate' | 'Heavy';
};

const WEIGHTS: Record<FeatureCost, number> = { background: 3, 'per-use': 2, context: 1, free: 0 };

type FeatureSpec = Omit<FootprintFeature, 'on'> & { active: (settings: LearningSettings) => boolean };

/** The core captures answers and dataset records only while learning history is recorded. */
const recorded = (s: LearningSettings) => s.history && s.historyCapture;

const FEATURES: FeatureSpec[] = [
  { id: 'codebaseLearnings', label: 'Codebase study', cost: 'background', active: (s) => s.codebaseLearnings },
  { id: 'knowledgeRefresh', label: 'Source refresh', cost: 'background', active: (s) => s.knowledge && s.knowledgeRefresh },
  { id: 'dreaming', label: 'Daily report', cost: 'background', active: (s) => s.knowledge && s.dreaming },
  { id: 'portable', label: 'Memory pack', cost: 'background', active: (s) => s.portable },
  { id: 'knowledgeCapture', label: 'Learn from answers', cost: 'per-use', active: (s) => s.knowledge && s.knowledgeCapture && recorded(s) },
  { id: 'profile', label: 'How you work', cost: 'per-use', active: (s) => s.profile },
  { id: 'evals', label: 'Evaluations', cost: 'per-use', active: (s) => s.datasets && s.evals },
  { id: 'knowledgeRecall', label: 'Knowledge in chats', cost: 'context', active: (s) => learningRecall(s).knowledge },
  { id: 'historyRecall', label: 'History in chats', cost: 'context', active: (s) => learningRecall(s).history },
  { id: 'historyCapture', label: 'Recording', cost: 'free', active: recorded },
  { id: 'datasets', label: 'Datasets', cost: 'free', active: (s) => s.datasets && recorded(s) },
];

const MAX_WEIGHT = FEATURES.reduce((total, feature) => total + WEIGHTS[feature.cost], 0);

/** Which learning features run with these settings, and a 0–1 share of the most they could spend. */
export function learningFootprint(settings: LearningSettings): LearningFootprint {
  const features = FEATURES.map(({ active, ...feature }) => ({
    ...feature,
    on: settings.enabled && active(settings),
  }));

  const weight = features.reduce((total, feature) => total + (feature.on ? WEIGHTS[feature.cost] : 0), 0);
  const score = weight / MAX_WEIGHT;

  return { features, score, level: footprintLevel(settings.enabled, score) };
}

function footprintLevel(enabled: boolean, score: number): LearningFootprint['level'] {
  if (!enabled) return 'Paused';
  if (score < 0.34) return 'Light';
  if (score < 0.67) return 'Moderate';

  return 'Heavy';
}
