import { join } from 'node:path';
import { writeJsonAtomic } from '../fs.js';
import {
  DEFAULT_LEARNING_SETTINGS,
  mergeLearningSettings,
  type LearningSettings,
} from './preferences.js';
import { readJsonFile, setAsideCorrupt, type JsonRead } from './json-file.js';

export class LearningSettingsStore {
  private loaded?: Promise<LearningSettings>;
  private writing: Promise<void> = Promise.resolve();

  constructor(private readonly root: string) {}

  /** True while settings shown are defaults because the saved file was unreadable. */
  recoveredFromCorrupt = false;

  private get path(): string {
    return join(this.root, 'settings.json');
  }

  current(): Promise<LearningSettings> {
    this.loaded ??= readJsonFile(this.path)
      .then((read) => {
        if (!read) return mergeLearningSettings(DEFAULT_LEARNING_SETTINGS, {});

        // Unreadable settings pause learning rather than re-enable what the user turned off.
        if (unusable(read)) {
          this.recoveredFromCorrupt = true;

          return { ...DEFAULT_LEARNING_SETTINGS, enabled: false };
        }

        // Keys this build does not know, e.g. after a downgrade, are dropped, not fatal.
        return mergeLearningSettings(
          DEFAULT_LEARNING_SETTINGS,
          knownSettings(DEFAULT_LEARNING_SETTINGS, read.value),
        );
      })
      .catch((error: unknown) => {
        this.loaded = undefined;
        throw error;
      });

    return this.loaded.then((settings) => structuredClone(settings));
  }

  update(patch: unknown): Promise<LearningSettings> {
    const update = this.writing.then(async () => {
      const next = mergeLearningSettings(await this.current(), patch);
      const saved = await readJsonFile(this.path);
      if (saved && unusable(saved)) await setAsideCorrupt(this.path);

      await writeJsonAtomic(this.path, next);
      // The user has now chosen their settings again.
      this.recoveredFromCorrupt = false;
      this.loaded = Promise.resolve(next);

      return structuredClone(next);
    });

    this.writing = update.then(
      () => undefined,
      () => undefined,
    );

    return update;
  }
}

/**
 * Not JSON, not an object, or a known setting with the wrong type. Guessing a
 * default for a broken switch could turn on something the user turned off.
 */
function unusable(read: JsonRead): boolean {
  return (
    read.corrupt || !isPlainObject(read.value) || wrongType(DEFAULT_LEARNING_SETTINGS, read.value)
  );
}

function wrongType(base: object, value: Record<string, unknown>): boolean {
  return Object.entries(base).some(([key, item]) => {
    if (!(key in value)) return false;

    const saved = value[key];
    if (typeof item === 'boolean') return typeof saved !== 'boolean';

    return !isPlainObject(saved) || wrongType(item as object, saved);
  });
}

/** Only the keys this build knows, with the right types; anything else is left out. */
function knownSettings(base: object, value: unknown): Record<string, unknown> {
  if (!isPlainObject(value)) return {};

  const known: Record<string, unknown> = {};

  for (const [key, item] of Object.entries(base)) {
    const saved = value[key];

    if (typeof item === 'boolean' && typeof saved === 'boolean') known[key] = saved;
    else if (typeof item === 'object' && isPlainObject(saved))
      known[key] = knownSettings(item, saved);
  }

  return known;
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value);
}
