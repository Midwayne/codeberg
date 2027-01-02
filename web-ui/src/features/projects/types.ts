import type { Dispatch, SetStateAction } from 'react';

import type { Project, ProjectCatalog } from './project-api';
import type { useAddProject } from './use-add-project';

export type AddProjectViewProps = ReturnType<typeof useAddProject>;

export type AddProjectDialogProps = {
  adding: boolean;
  project?: Project;
  setAdding: Dispatch<SetStateAction<boolean>>;
  setCatalog: Dispatch<SetStateAction<ProjectCatalog | undefined>>;
  select: (id: string) => void;
};

export type ProjectListProps = {
  catalog: ProjectCatalog | undefined;
  selectedProject: Project | undefined;
  setCatalog: Dispatch<SetStateAction<ProjectCatalog | undefined>>;
  onProjectDeleted: ((catalog: ProjectCatalog) => void) | undefined;
  onProjectRenamed: ((project: Project) => void) | undefined;
};

export type ProjectDetailsProps = {
  project: Project;
  current?: boolean;
  onRenamed: (project: Project) => void;
  onDeleted?: (catalog: ProjectCatalog) => void;
};

export type ProjectRenameProps = Pick<ProjectDetailsProps, 'project' | 'onRenamed'> & {
  editing: boolean;
  setEditing: Dispatch<SetStateAction<boolean>>;
  setSaved: Dispatch<SetStateAction<boolean>>;
};
