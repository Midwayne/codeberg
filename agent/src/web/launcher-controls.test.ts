import { expect, it } from 'vitest';

import { takeLauncherControls } from './launcher-controls.js';

it('moves control tokens out of the environment children inherit', () => {
  const env: NodeJS.ProcessEnv = {
    CODEBERG_UPDATE_CONTROL_URL: 'http://127.0.0.1:1',
    CODEBERG_UPDATE_CONTROL_TOKEN: 'secret',
    CODEBERG_SEARCH_CONTROL_TOKEN: 'other',
    PATH: '/bin',
  };

  const controls = takeLauncherControls(env);

  expect(controls).toMatchObject({ CODEBERG_UPDATE_CONTROL_TOKEN: 'secret', CODEBERG_SEARCH_CONTROL_TOKEN: 'other' });
  expect(env).toEqual({ PATH: '/bin' });
});
