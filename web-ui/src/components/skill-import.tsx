import type { ReactNode } from 'react';

import { SkillDropZone } from './skill-drop-zone';
import { SkillPreviewList } from './skill-preview';
import { useSkillImport, type SkillImportOptions } from '../lib/use-skill-import';
import { SuccessNotice } from './success-notice';

import type { SkillFile } from '../lib/skill-files';

/** scopeControl picks where skills land; it sits in the import card's header. */
type SkillImportProps = SkillImportOptions & { scopeControl?: ReactNode };

export function SkillImport({ scopeControl, ...options }: SkillImportProps) {
  const state = useSkillImport(options);

  return <SkillImportView {...state} scopeControl={scopeControl} />;
}

type SkillImportViewProps = ReturnType<typeof useSkillImport> & { scopeControl?: ReactNode };

export function SkillImportView(state: SkillImportViewProps) {
  return (
    <section aria-label="Import skill files" className="space-y-3">
      <div className="rounded-lg border border-border">
        <div className="flex flex-wrap items-center justify-between gap-x-3 border-b border-border px-4 py-1">
          <h3 className="py-2">Import skills</h3>
          {state.scopeControl}
        </div>
        <SkillDropZone
          busy={state.busy}
          depth={state.depth}
          setDragging={state.setDragging}
          preview={state.preview}
          dragging={state.dragging}
          input={state.input}
        />
      </div>

      <SkillPreviewList
        files={state.files}
        scopeLabel={state.scopeLabel}
        busy={state.busy}
        setFiles={state.setFiles}
        ready={state.ready}
        importFiles={state.importFiles}
      />
      {state.busy && (
        <p role="status" className="text-sm text-muted-foreground">
          {state.busy === 'preview'
            ? 'Preparing a preview. Files have not been imported.'
            : 'Importing selected skills…'}
        </p>
      )}
      {state.error && (
        <p role="alert" className="break-words text-sm text-destructive">
          {state.error}
        </p>
      )}
      <SuccessNotice
        message={state.saved}
        sizingText={`20 skills imported into ${state.scopeLabel}. Available on the next chat turn.`}
      />
    </section>
  );
}

export type SkillPreviewRowProps = Pick<Parameters<typeof SkillPreviewList>[0], 'busy' | 'setFiles'> & {
  index: number;
  file: SkillFile;
};
