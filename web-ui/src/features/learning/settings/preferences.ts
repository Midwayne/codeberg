import { HttpError } from '@/shared/api/http-error';

/** Shared wire format; defaults retain the existing learning behavior. */
export const KNOWLEDGE_CATEGORIES = [
  'services',
  'flows',
  'concepts',
  'debugging',
  'procedures',
] as const;
/** Categories extracted from quoted source; procedures are learned from tool calls instead. */
export const SOURCE_CATEGORIES = KNOWLEDGE_CATEGORIES.filter(
  (category) => category !== 'procedures',
);
export const DATASET_KINDS = [
  'retrieval',
  'sft',
  'preferences',
  'rlvr',
  'hard_negatives',
  'hard_negative_candidates',
] as const;

export interface LearningSettings {
  enabled: boolean;
  history: boolean;
  historyCapture: boolean;
  historyRecall: boolean;
  knowledge: boolean;
  knowledgeCapture: boolean;
  knowledgeRecall: boolean;
  knowledgeRefresh: boolean;
  /** Generate daily consolidation proposals without automatically applying them. */
  dreaming: boolean;
  /** Learn how the user works from their messages and feedback, and use it in chats. */
  profile: boolean;
  /** Allow a self-contained memory pack for agents that cannot read the codebase; off by default. */
  portable: boolean;
  /** Include work-style notes in the portable memory pack; off by default. */
  portableNotes: boolean;
  /** Study the codebase in the background and give chats the notes; off by default. */
  codebaseLearnings: boolean;
  datasets: boolean;
  training: boolean;
  evals: boolean;
  categories: Record<(typeof KNOWLEDGE_CATEGORIES)[number], boolean>;
  kinds: Record<(typeof DATASET_KINDS)[number], boolean>;
}
export const DEFAULT_LEARNING_SETTINGS: LearningSettings = {
  enabled: true,
  history: true,
  historyCapture: true,
  historyRecall: true,
  knowledge: true,
  knowledgeCapture: true,
  knowledgeRecall: true,
  knowledgeRefresh: true,
  dreaming: false,
  profile: true,
  portable: false,
  portableNotes: false,
  codebaseLearnings: false,
  datasets: true,
  training: true,
  evals: true,
  categories: { services: true, flows: true, concepts: true, debugging: true, procedures: true },
  kinds: {
    retrieval: true,
    sft: true,
    preferences: true,
    rlvr: true,
    hard_negatives: true,
    hard_negative_candidates: true,
  },
};

export class LearningSettingsError extends HttpError {
  constructor(message: string) {
    super(400, message);
  }
}

/** Accept a partial patch, rejecting typos and non-boolean values before writing. */
export function mergeLearningSettings(current: LearningSettings, patch: unknown): LearningSettings {
  function merge(base: Record<string, unknown>, input: unknown): Record<string, unknown> {
    if (!input || typeof input !== 'object' || Array.isArray(input))
      throw new LearningSettingsError('settings must be an object');

    const result = { ...base };
    for (const [key, value] of Object.entries(input)) {
      if (!Object.hasOwn(base, key))
        throw new LearningSettingsError(`unknown learning setting: ${key}`);

      if (typeof base[key] === 'object')
        result[key] = merge(base[key] as Record<string, unknown>, value);
      else {
        if (typeof value !== 'boolean') throw new LearningSettingsError(`${key} must be a boolean`);

        result[key] = value;
      }
    }

    return result;
  }

  return merge(current as unknown as Record<string, unknown>, patch) as unknown as LearningSettings;
}

/** Work-style notes are learned, remembered and recalled only while this holds. */
export function profileActive(settings: LearningSettings): boolean {
  return settings.enabled && settings.profile;
}

/** Codebase studies run, and reach chats, only after the user opts in. */
export function codebaseLearningsActive(settings: LearningSettings): boolean {
  return settings.enabled && settings.codebaseLearnings;
}

/** A portable memory pack can be built only after the user opts in. */
export function portableActive(settings: LearningSettings): boolean {
  return settings.enabled && settings.portable;
}

export function learningRecall(settings: LearningSettings) {
  return {
    history: settings.enabled && settings.history && settings.historyRecall,
    knowledge:
      settings.enabled &&
      settings.knowledge &&
      settings.knowledgeRecall &&
      Object.values(settings.categories).some(Boolean),
  };
}
