import type { ChatView } from '@/features/chat/chat';
import { ChatModelPicker } from '@/features/chat/chat-model-picker';
import { ContextMeter } from '@/features/chat/activity/context-meter';
import { PromptInput } from './prompt-input';
import { QueuedFollowUps } from './queued-follow-ups';
import { useCanvasSettings } from '@/features/canvas/use-settings';

type ChatComposerProps = { state: Parameters<typeof ChatView>[0] };

export function ChatComposer({ state }: ChatComposerProps) {
  const { enabled: canvasEnabled } = useCanvasSettings();

  return (
    <section aria-label="Message composer" className="chat-composer shrink-0 bg-background">
      <div className="mx-auto max-w-4xl px-3 pt-3 pb-[max(0.75rem,env(safe-area-inset-bottom))] sm:px-8">
        <QueuedFollowUps queue={state.queue} busy={state.busy} failed={state.status === 'error'} />
        <PromptInput
          key={state.sessionId}
          value={state.draft}
          onValueChange={state.setDraft}
          inputRef={state.promptRef}
          busy={state.busy}
          disabled={!state.ready}
          inputs={state.chatInputs}
          diagrams={canvasEnabled === true}
          onSend={state.queue.send}
          onSteer={state.queue.steer}
          onStop={state.queue.stop}
          accessory={(
            <>
              {state.onModelChange && (
                <ChatModelPicker models={state.chatModels} value={state.ownModel} saveError={state.modelError} required={state.fileInputs}
                  onChange={state.onModelChange} disabled={!state.ready} />
              )}
              <ContextMeter sessionId={state.sessionId} busy={state.busy} />
            </>
          )}
        />
      </div>
    </section>
  );
}
