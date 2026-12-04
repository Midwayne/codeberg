import { profileContext } from '../profile/extract.js';
import { profileActive } from '../preferences.js';
import type { LearningServiceState } from './state.js';

/** Work-style notes for a chat, or '' while the user has them off. */
export async function activeProfileContext(state: LearningServiceState): Promise<string> {
  if (!profileActive(state.preferences)) return '';

  return profileContext(await state.profile.list());
}
