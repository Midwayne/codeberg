import type { WorkspaceChat } from './workspace-chat';

/*
 * The server names a chat in its own save a few seconds after the reply, so
 * the sidebar re-lists once more after the last save settles.
 */
export const TITLE_REFRESH_MS = 4_000;

/** A project owns its live chats independently of any mounted workspace view. */
export class ProjectChats {
  readonly chats = new Map<string, WorkspaceChat>();
  active?: WorkspaceChat;
  private listeners = new Set<() => void>();
  private followUp?: ReturnType<typeof setTimeout>;

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);

    return () => {
      this.listeners.delete(listener);
    };
  };

  persisted = () => {
    this.notify();

    clearTimeout(this.followUp);
    this.followUp = setTimeout(this.notify, TITLE_REFRESH_MS);
  };

  dispose() {
    clearTimeout(this.followUp);
    this.chats.forEach((chat) => chat.dispose());
    this.chats.clear();
    this.active = undefined;
    this.listeners.clear();
  }

  private notify = () => {
    this.listeners.forEach((listener) => listener());
  };
}

/** Retained above the project-keyed React tree, including while another project is open. */
export class ProjectChatRegistry {
  private projects = new Map<string, ProjectChats>();

  forProject(id: string): ProjectChats {
    let project = this.projects.get(id);
    if (!project) {
      project = new ProjectChats();
      this.projects.set(id, project);
    }

    return project;
  }

  retain(ids: string[]) {
    for (const [id, project] of this.projects) {
      if (ids.includes(id)) continue;

      project.dispose();
      this.projects.delete(id);
    }
  }
}
