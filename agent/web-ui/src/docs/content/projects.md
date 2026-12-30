A project is a directory, such as one team's folder, holding one or more repositories.

## Add a project

1. Choose **Add project**.
2. Pick a directory with **Choose folder**, or type an absolute path.
3. Choose **Add project**. Codeberg finds the repositories inside and indexes each one; nothing to configure.

```text
team-a/            project directory: README, docs, loose files
├── api/           repository (.git)
├── storage/       repository (go.mod)
└── docs/          part of team-a
```

On Linux, the folder picker needs `zenity` or `kdialog` and a desktop; typing a path always works.

## Repositories in a project

A folder up to three levels deep becomes a repository when it has `.git` or a build manifest (`go.mod`, `package.json`, `Cargo.toml`, `pyproject.toml`, `setup.py`, `pom.xml`, `build.gradle`, `Gemfile`, `CMakeLists.txt`). Files outside any repository are still searchable.

Repositories in one project share a graph, so traces can follow calls from one into another. See [Cross-repo graph](/docs/indexing#follow-dependencies-across-repositories).

::: details How discovery works
- Each file is indexed once, under its innermost repository. A found repository is never split, so monorepo packages stay together.
- Hidden folders and dependency folders such as `node_modules` are skipped.
- Discovery reruns at each start: new clones appear and removed ones drop after a restart.
- **Settings → Projects** lists the repositories found.
- Each repository's MCP servers load with the project's. Repository skill folders are not read; see [Skills](/docs/skills).
- The agent learns the repository keys when it starts; ones added later it finds with the `repos` tool.
:::

::: details Startup projects and overlaps
Name a startup project from the terminal:

```sh
codeberg /absolute/project-dir
```

It indexes exactly what you name, without looking for repositories inside. Each directory belongs to one project; adding it again opens the existing one. A directory inside another project can be its own project. Codeberg's own directory is never added automatically.
:::

## Switch projects

Use the project selector in the sidebar. Each tab keeps its own project (`?project=` in the URL). Running responses keep going in their chats while you switch. See [Chats](/docs/chats).

## Scope and identity

| Per project | Shared |
| --- | --- |
| Source roots, index, watcher | Provider keys and model choices |
| Chats, branches, feedback | Global MCP servers and skills |
| Knowledge, learning, datasets | Usage |
| Project MCP servers, skills, database spec | Appearance (per browser) |

A project's ID follows its real path: symlinks share a project, renaming the label keeps history, moving the directory makes a new project. Older multi-repository setups stay as one **Existing workspace**.

## Inspect or rename

**Settings → Projects** shows each project's directory, repositories, IDs, and config folders, with copy buttons. Choose **Rename**, edit, then **Save name**.

## Delete a project

**Settings → Projects → Delete project**, then pick:

| Option | If you add the directory again |
| --- | --- |
| **Delete indexed files only** | Chats, knowledge, and config return; search is rebuilt. |
| **Delete entire history, including knowledge** | Starts fresh; saved data is gone for good. |

Both leave source files untouched. Deleting the current project selects another; deleting the last one returns to **Add project**.

If the project is busy, wait for running chats, learning and file reads to finish, then retry. A file read can still be finishing after you close its tab. See [Data and maintenance](/docs/storage).
