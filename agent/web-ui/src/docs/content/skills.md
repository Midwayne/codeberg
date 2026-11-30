Use skills for repeatable tasks such as API reviews or architecture walkthroughs. For callable tools, use [MCP servers](/docs/mcps).

## Write a skill

1. Open **Settings → Skills**.
2. Choose the current project or **All projects**.
3. Enter a name, a description of when to use it, and the instructions, then **Add skill**.

Good instructions say what to check, what to produce, and what to avoid. Names use letters, numbers, `-`, or `_` and must be unique in their scope.

## Import Markdown

Choose **Choose skill files**, or drop files on **Import skill files**. Review the preview, then **Import**. Up to 20 UTF-8 `.md` files, 256 KB each; existing names are never overwritten.

A `SKILL.md` needs frontmatter:

```md
---
name: review-api-change
description: Use when reviewing changes to HTTP endpoints.
---

# Review an API change

Check request validation, status codes, compatibility, and tests.
Explain each issue's concrete impact and cite the source.
```

Other filenames get a derived name in the preview. Failed files stay listed so you can fix and retry them.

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
