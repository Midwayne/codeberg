// Mark both ends of a controlled wait inside a disposable launch.
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

export const home = process.env.CODEBERG_HOME ?? process.env.HOME;

export async function pendingRead(signal) {
  writeFileSync(join(home, 'reading'), '');

  try {
    await sleep(20_000, undefined, { signal });
  } catch (error) {
    if (signal?.aborted) writeFileSync(join(home, 'cancelled'), '');
    throw error;
  }
}
