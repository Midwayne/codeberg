import { join } from 'node:path';
import { writeJsonAtomic } from '../fs.js';
import {
  DEFAULT_LEARNING_SETTINGS,
  mergeLearningSettings,
  type LearningSettings,
} from './preferences.js';
import { readJsonFile, setAsideCorrupt } from './json-file.js';

export class LearningSettingsStore {
  private loaded?: Promise<LearningSettings>;
  private writing: Promise<void> = Promise.resolve();

  constructor(private readonly root: string) {}

  private get path(): string {
    return join(this.root, 'settings.json');
  }

  current(): Promise<LearningSettings> {
    this.loaded ??= readJsonFile(this.path)
      .then((read) => {
        if (!read) return mergeLearningSettings(DEFAULT_LEARNING_SETTINGS, {});

        // Unreadable settings pause learning rather than re-enable what the user turned off.
        if (read.corrupt) return { ...DEFAULT_LEARNING_SETTINGS, enabled: false };

        return mergeLearningSettings(DEFAULT_LEARNING_SETTINGS, read.value);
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
      if ((await readJsonFile(this.path))?.corrupt) await setAsideCorrupt(this.path);

      await writeJsonAtomic(this.path, next);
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
