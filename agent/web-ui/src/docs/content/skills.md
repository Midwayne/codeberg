Use skills for repeatable tasks such as API reviews or architecture walkthroughs. For callable tools, use [MCP servers](/docs/mcps).

## Write a skill

A skill is a Markdown file with a name and a description of when to use it:

```md
---
name: review-api-change
description: Use when reviewing changes to HTTP endpoints.
---

# Review an API change

Check request validation, status codes, compatibility, and tests.
Explain each issue's concrete impact and cite the source.
```

Good instructions say what to check, what to produce, and what to avoid. Names use letters, numbers, `-`, or `_` and must be unique in their scope.

To add it, either:

- Save it as `SKILL.md` in a folder named after the skill: `~/.codeberg/skills/review-api-change/SKILL.md` for all projects, or under `skills/` in the project's config directory (**Settings → Projects → Config files**) for one project.
- Import the file from **Settings → Skills**, as described below.

The skill is listed in **Settings → Skills** and available on the next chat turn. If you close the browser tab during discovery, Codeberg cancels the pending skill read. Reopen Settings to load the list again.

## Import Markdown

1. Open **Settings → Skills**.
2. Under **Import into**, choose the current project or **All projects**.
3. Choose **Choose skill files**, or drop files on **Import skill files**.
4. Review the preview, then **Import**.

Up to 20 UTF-8 `.md` files, 256 KB each; existing names are never overwritten. Other filenames get a derived name in the preview. Failed files stay listed so you can fix and retry them.

## Discovery and scope

Read in this order; a later folder overrides the same name:

1. `~/.agents/skills`
2. `~/.codeberg/skills` (**All projects**)
3. The project's `projects/<id>/skills/` in Codeberg home

No other folder is read: not `~/.cursor/skills`, and not `.agents`, `.cursor`, or `.codeberg` folders inside repositories. Each folder takes Markdown files or directories with a `SKILL.md`. Changes apply on the next turn.

## Use a skill

Name it, or describe a task that matches its description:

```text
Use review-api-change to review this endpoint.
```

Skills only add instructions; they do not install programs or connect services.

## Turn a skill off

Use the switch beside a skill in **Settings → Skills** to hide it from the selected project. Its file stays where it is, so turning it back on needs no setup. The change applies on the next chat turn and does not affect other projects.

The switch works by name: it hides every skill with that name in this project, including one that a project skill overrides. It stays off if you replace the file with another skill of the same name.

To remove a skill, delete its file or folder. If another folder holds a skill with the same name, that one is listed instead.
