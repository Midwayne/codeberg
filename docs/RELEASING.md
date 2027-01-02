# Releasing

The `VERSION` file at the repository root is the single source of truth for the
release version. Rebuild the binaries after editing it.

1. Update the changelog: move `[Unreleased]` notes under a new version heading
   with the release date.
2. Bump the version:

   ```sh
   make set-version v=v0.2.0
   ```

   This rewrites `VERSION`. Run `make build` to rebuild the backend.

3. Run the full gate: `make check`, `make launcher-check`, and `make web-ui-check` (and embedding tests if the embed path changed).
4. Commit (`chore(release): v0.2.0`) and tag:

   ```sh
   git tag v0.2.0
   git push origin master --tags
   ```

Pre-v1 releases use `v0.MINOR.PATCH` tags matching the `VERSION` file (including
the leading `v`).
