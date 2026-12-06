import { isUpdateStatus, type UpdateStatus } from '@agent/core/update/types.js';
import { jsonInit, readJson } from '../lib/http';

const UPDATE_PATH = '/api/update';

export async function loadUpdate(signal?: AbortSignal): Promise<UpdateStatus> {
  return validStatus(await readJson<unknown>(await fetch(UPDATE_PATH, { signal }), 'Update status unavailable.'));
}

/** Looks for a release now; a newer one starts downloading in the background. */
export async function checkForUpdate(): Promise<UpdateStatus> {
  const response = await fetch(`${UPDATE_PATH}/check`, jsonInit('POST', {}));

  return validStatus(await readJson<unknown>(response, 'Could not check for updates.'));
}

/** Asks the launcher to restart into `version`, the downloaded release this page shows. */
export async function requestRestart(version?: string): Promise<UpdateStatus> {
  const response = await fetch(`${UPDATE_PATH}/restart`, jsonInit('POST', { version }));

  return validStatus(await readJson<unknown>(response, 'Could not restart Codeberg.'));
}

function validStatus(value: unknown): UpdateStatus {
  if (!isUpdateStatus(value)) throw new Error('Invalid update status.');

  return value;
}
