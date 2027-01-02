import { LoadingBoundary } from '@/shared/ui/loading';
import { Toggle } from '@/features/learning/settings/learning-controls';
import { useCanvasSettings } from './use-settings';

export function CanvasSettings() {
  const state = useCanvasSettings();

  return (
    <section className="space-y-6" aria-labelledby="canvas-settings-heading">
      <div className="space-y-2">
        <h2 id="canvas-settings-heading" className="settings-panel-heading text-lg font-semibold">Canvas</h2>
        <p className="max-w-prose text-sm leading-6 text-muted-foreground">
          Sketch architecture and flows with your agent on a shared Excalidraw canvas.
        </p>
      </div>
      {state.error && <div role="alert" className="text-sm">{state.error}{' '}
        <button className="underline underline-offset-4" onClick={() => void state.refresh()}>Retry</button>
      </div>}
      <LoadingBoundary loading={state.enabled === undefined && !state.error} label="Loading canvas settings…" kind="control">
        {state.enabled !== undefined && (
          <Toggle label="Enable local canvas" description="Let the agent draw in new chat turns. Drawings are kept when off."
            details={<p>Each chat gets one canvas when the agent first draws; expand it to edit alongside the agent. The canvas and fonts run locally. Canvas tools share diagram content with your chat model.</p>}
            checked={state.enabled} disabled={state.busy} onChange={(enabled) => void state.change(enabled)} />
        )}
      </LoadingBoundary>
      <p role="status" className="text-xs text-muted-foreground">{state.busy ? 'Saving…' : 'Saves automatically for this project.'}</p>
    </section>
  );
}
