import { join } from 'node:path';
import { codebergDataHome } from '../paths.js';
import { CanvasStore } from './store.js';

export function canvasFromEnv(env: NodeJS.ProcessEnv): CanvasStore {
  const url = new URL('/canvas', `http://127.0.0.1:${env.CODEBERG_WEB_PORT ?? env.PORT ?? '48088'}`);
  if (env.CODEBERG_PROJECT_ID) url.searchParams.set('project', env.CODEBERG_PROJECT_ID);

  // Off until it is turned on in Settings → Canvas.
  return new CanvasStore(join(codebergDataHome(env), 'canvas'), url.href);
}
