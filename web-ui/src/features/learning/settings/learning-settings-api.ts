import type { LearningSettings } from './preferences';
import { readJson, jsonInit } from '@/shared/api/http';
export type { LearningSettings } from './preferences';

export async function loadLearningSettings(fetcher: typeof fetch = fetch): Promise<LearningSettings | null> {
  const response = await fetcher('/api/learning/settings');
  if (response.status === 404) return null;
  return readJson<LearningSettings>(response);
}
export async function saveLearningSettings(
  settings: LearningSettings,
  fetcher: typeof fetch = fetch,
): Promise<LearningSettings> {
  const response = await fetcher('/api/learning/settings', jsonInit('PUT', settings));
  return readJson<LearningSettings>(response);
}
