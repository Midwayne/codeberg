import { NoProjects } from './no-projects';
import { useProjectDeletionFocus } from './use-project-deletion-focus';
import { AddProjectDialog } from './project-add-dialog';

import { useProjectShell, type ProjectShellOptions } from './use-project-shell';

import { useContext } from 'react';
import { ProjectChatsContext } from '@/features/sessions/project-chats';

import { ErrorNotice } from '@/shared/ui/ui';
import { ProjectApiContext, type ProjectCatalog } from './project-api';

type ProjectShellProps = ProjectShellOptions;

export function ProjectShell(props: ProjectShellProps) {
  const state = useProjectShell(props);

  return <ProjectShellView {...state} />;
}

type ProjectShellViewProps = ReturnType<typeof useProjectShell>;

export function ProjectShellView(state: ProjectShellViewProps) {
  // The add dialog stays outside the per-project subtree so switching projects keeps it open.
  return (
    <>
      <ProjectScope state={state} />

      <AddProjectDialog
        adding={state.adding}
        project={state.project}
        setAdding={state.setAdding}
        setCatalog={state.setCatalog}
        select={state.select}
      />
    </>
  );
}

/** Everything that belongs to the selected project; remounts when the selection changes. */
function ProjectScope({ state }: { state: ProjectShellViewProps }) {
  const onProjectDeleted = useProjectDeletion(state);

  return (
    <ProjectApiContext.Provider
      key={state.project?.id ?? 'loading'}
      value={{
        project: state.project,
        fetch: state.api,
        ready: state.ready,
        onProjectDeleted,
        onProjectRenamed: (updated) => {
          state.setCatalog(
            (current) =>
              current && {
                ...current,
                projects: current.projects.map((project) =>
                  project.id === updated.id ? updated : project,
                ),
              },
          );
        },
      }}
    >
      {state.catalog?.projects.length === 0 ? (
        <NoProjects onAdd={() => state.setAdding(true)} />
      ) : (
        state.children(state.toolbar, !state.project, state.notice)
      )}
      {state.error && (
        <div className="fixed inset-x-4 bottom-4 z-40">
          <ErrorNotice
            title="Could not load projects"
            detail={state.error}
            onRetry={() => state.setRetry((value) => value + 1)}
          />
        </div>
      )}
    </ProjectApiContext.Provider>
  );
}

export { ProjectDetails } from './project-details';

export { RenameProjectForm } from './project-rename';

export { AddProject } from './project-add';

function useProjectDeletion(state: ProjectShellViewProps) {
  const focusAfterDeletion = useProjectDeletionFocus();
  const chats = useContext(ProjectChatsContext);

  return (catalog: ProjectCatalog) => {
    chats?.retain(catalog.projects.map((project) => project.id));
    state.setCatalog(catalog);
    focusAfterDeletion();
    if (!catalog.projects.some((project) => project.id === state.project?.id))
      state.select(catalog.defaultId);
  };
}
