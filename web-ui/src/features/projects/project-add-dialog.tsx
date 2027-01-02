import { requestProjectCatalog } from './project-catalog-request';
import { AddProject } from './project-add';
import { MotionPresence } from '@/shared/ui/motion-presence';
import type { AddProjectDialogProps } from './types';

export function AddProjectDialog({ adding, project, setAdding, setCatalog, select }: AddProjectDialogProps) {
  return (
    <MotionPresence visible={adding}>
      <AddProject
        initialPath={project?.roots[0]?.root}
        onClose={() => setAdding(false)}
        onAdded={async (project) => {
          setCatalog(await requestProjectCatalog());
          select(project.id);
          setAdding(false);
        }}
        onExisting={async (project) => {
          setCatalog(await requestProjectCatalog());
          select(project.id);
        }}
      />
    </MotionPresence>
  );
}
