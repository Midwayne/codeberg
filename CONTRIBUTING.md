# Contributing

Follow the [developer setup](docs/development.md) for build prerequisites.
Add a regression test first and confirm that it fails for the expected reason.
Keep the [HTTP contract](backend/docs/http.md) and user-facing documentation
in sync with behavior. Record user-visible changes in `CHANGELOG.md`.

Run `make check` for the Rust backend, `make launcher-check` for the Go CLI
and `make agent-check` for the TypeScript agent and browser UI. See the
[backend guide](backend/README.md) for live provider and model tests.

## Submitting changes

1. Branch off `main`.
2. Run `make check` (and embedding tests if you changed embeddings).
3. Use [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/):
   e.g. `feat(watch): coalesce rename events`, `fix(chunk): stable ids on delete`.
   Common types: `feat`, `fix`, `docs`, `test`, `refactor`, `chore`, `ci`. Mark
   breaking changes with `!` and note them in `CHANGELOG.md`.
4. Sign off every commit ([DCO](https://developercertificate.org/)): `git commit -s`.
5. Open a pull request describing the change and how you tested it. CI must be
   green before merge.

## Releases

See [docs/RELEASING.md](docs/RELEASING.md).

By contributing, you agree that your contributions are licensed under the
project's [MIT License](LICENSE).
