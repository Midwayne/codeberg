import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';

import { Root } from '@/features/setup/root';
import { applyTheme, loadTheme } from '@/features/themes/themes';
import { trackThemeOrigin } from '@/features/themes/theme-transition';
import { trackMotionInput } from '@/shared/ui/motion-input';
import { reloadOnStaleBuild } from '@/shared/api/stale-build';
import '@/styles/index.css';
import '@/styles/motion.css';
import '@/styles/loading.css';
import '@/styles/markdown.css';
import '@/styles/parts.css';
import '@/features/themes/backdrop/backdrop.css';
import '@/features/themes/backdrop/backdrop-scenes.css';
import '@/features/themes/backdrop/backdrop-layers.css';
import '@/features/themes/backdrop/backdrop-art.css';
import '@/styles/theme-transition.css';

applyTheme(loadTheme());
const stopThemeOrigin = trackThemeOrigin();
import.meta.hot?.dispose(stopThemeOrigin);

const stopMotionInput = trackMotionInput();
import.meta.hot?.dispose(stopMotionInput);

const stopStaleBuild = reloadOnStaleBuild({ target: window, reload: () => location.reload(), storage: sessionStorage });
import.meta.hot?.dispose(stopStaleBuild);

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Root />
  </StrictMode>,
);
