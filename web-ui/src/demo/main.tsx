import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from '@/app/App';
import { applyTheme, loadTheme } from '@/features/themes/themes';
import { trackThemeOrigin } from '@/features/themes/theme-transition';
import { trackMotionInput } from '@/shared/ui/motion-input';
import { installDemoApi } from './api';
import { DEMO_UPDATE_STATES, setDemoUpdate } from './update';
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
import './style.css';

const params = new URL(location.href).searchParams;
const delay = Number(params.get('delay') ?? 1500);
const learning = params.get('learning') !== 'idle';
const update = DEMO_UPDATE_STATES.find((state) => state === params.get('update')) ?? 'current';
setDemoUpdate(update);
installDemoApi(Number.isFinite(delay) ? Math.max(0, Math.min(5000, delay)) : 1500, learning);
applyTheme(loadTheme());
const stopThemeOrigin = trackThemeOrigin();
import.meta.hot?.dispose(stopThemeOrigin);
import.meta.hot?.dispose(trackMotionInput());

function Demo() {
  return (
    <div className="flex h-dvh flex-col bg-background text-foreground">
      <div className="flex shrink-0 flex-wrap items-center gap-3 border-b border-border px-4 py-2 text-xs">
        <span className="font-medium">Motion demo · simulated requests</span>
        <label className="ml-auto flex items-center gap-2">
          Learning
          <select aria-label="Learning" defaultValue={learning ? 'working' : 'idle'}
            className="rounded-xs border border-border bg-background p-1"
            onChange={(event) => reloadWith('learning', event.currentTarget.value)}>
            <option value="idle">Idle</option>
            <option value="working">Working</option>
          </select>
        </label>
        <label className="flex items-center gap-2">
          Update
          <select aria-label="Update" defaultValue={update} className="rounded-xs border border-border bg-background p-1"
            onChange={(event) => reloadWith('update', event.currentTarget.value)}>
            {DEMO_UPDATE_STATES.map((state) => <option key={state} value={state}>{state}</option>)}
          </select>
        </label>
        <label className="flex items-center gap-2">
          Loading delay
          <select aria-label="Loading delay" defaultValue={delay} className="rounded-xs border border-border bg-background p-1"
            onChange={(event) => reloadWith('delay', event.currentTarget.value)}>
            <option value={0}>Instant</option>
            <option value={1500}>1.5 seconds</option>
            <option value={3000}>3 seconds</option>
          </select>
        </label>
        <button className="rounded-xs border border-border px-2 py-1 hover:bg-accent" onClick={() => location.reload()}>
          Replay loading
        </button>
      </div>
      <div className="demo-workspace min-h-0 flex-1"><App /></div>
    </div>
  );
}

function reloadWith(name: string, value: string) {
  const url = new URL(location.href);
  url.searchParams.set(name, value);
  location.assign(url);
}

createRoot(document.getElementById('root')!).render(<StrictMode><Demo /></StrictMode>);
