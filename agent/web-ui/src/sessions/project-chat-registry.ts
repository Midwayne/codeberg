import type { UIMessage } from 'ai';

import { isTitleTurn } from '@agent/core/title.js';
import type { WorkspaceChat } from './workspace-chat';

/*
 * The server names a chat in its own save up to 20 seconds after it starts
 * asking, plus reading settings and saving, so after a save on a turn that
 * names the chat the sidebar re-lists a few more times. Each save already
 * re-lists at once, so restarting the schedule on every save loses nothing.
 */
export const TITLE_REFRESH_MS = [2_000, 6_000, 12_000, 30_000];

/** A project owns its live chats independently of any mounted workspace view. */
export class ProjectChats {
  readonly chats = new Map<string, WorkspaceChat>();
  active?: WorkspaceChat;
  private listeners = new Set<() => void>();
  private followUps: ReturnType<typeof setTimeout>[] = [];

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);

    return () => {
      this.listeners.delete(listener);
    };
  };

  persisted = (messages: readonly UIMessage[]) => {
    this.notify();

    // Other turns are never titled, so one re-list is enough.
    this.cancelFollowUps();
    if (!isTitleTurn(messages)) return;

    this.followUps = TITLE_REFRESH_MS.map((delay) => setTimeout(this.notify, delay));
  };

  dispose() {
    this.cancelFollowUps();
    this.chats.forEach((chat) => chat.dispose());
    this.chats.clear();
    this.active = undefined;
    this.listeners.clear();
  }

  private notify = () => {
    this.listeners.forEach((listener) => listener());
  };

  private cancelFollowUps() {
    this.followUps.forEach((timer) => clearTimeout(timer));
    this.followUps = [];
  }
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
