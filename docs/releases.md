# Prebuilt releases

Codeberg's release workflow builds macOS arm64, macOS x64, and Linux x64
archives. Supported systems are macOS 14+ and glibc Linux (Ubuntu 22.04+).
Each archive contains the Rust backend, Go launcher, agent production
modules, browser UI, database MCP server, Node 26, ripgrep, ONNX Runtime, and
non-system native dependencies. Models and Python are not bundled.
Python embedding adapters need Python 3.10+ with venv/pip. Jina ONNX and
`--no-vector` work without Python for embeddings.
Optional SearXNG needs Python and git; git
features need git. External MCP servers may have their own runtime requirements.

## Publish a release

The web UI bundles `CHANGELOG.md` at build time. The section matching `VERSION`
is shown in the in-app **What's new** window and on `/docs/whats-new`. Move
entries out of `[Unreleased]` before tagging, and keep the
`## [X.Y.Z] - YYYY-MM-DD` heading form.

Keep entries simple: one short line per user-visible change under Added,
Changed, Fixed, or Removed. No intros, marketing, or implementation detail.

1. Update `VERSION` using `make set-version v=vX.Y.Z` and commit the change.
2. Push a matching `vX.Y.Z` tag. `.github/workflows/release.yml` checks the version,
   builds three platform bundles, runs backend, launcher and installer tests, and starts
   each relocated bundle with no system Node, project, chat model, or API key.
3. Review the generated **draft** GitHub release, then publish it. Until published,
   it is not selected by the public installer's `latest` URL.

The workflow uploads `codeberg-vX.Y.Z-{darwin-arm64,darwin-x64,linux-x64}.tar.gz`,
`SHA256SUMS`, and `install.sh`. A manual workflow dispatch builds and tests
artifacts without creating a release. Linux archives rely on the host glibc and
loader; they are not Alpine/musl or Windows packages. macOS binaries are ad-hoc
signed after library relocation, not Developer ID signed or notarized; manual
browser downloads may require approval in macOS Privacy & Security.

The installer requires `sh`, curl, tar, and sha256sum or shasum. It resolves the
latest published version once, verifies the matching archive's SHA-256, validates
its payload, and switches the command only after the launcher can execute.
The checksum protects against corrupted downloads; its trust is the same HTTPS
release source as the archive. It does not replace a separate signing system.

## Install and upgrade

```sh
curl -fsSL https://github.com/Midwayne/codeberg/releases/latest/download/install.sh | sh
```

Set `CODEBERG_VERSION=vX.Y.Z` on `sh` to pin a release. Use absolute
`CODEBERG_INSTALL_DIR` and `CODEBERG_BIN_DIR` values to override defaults:

```sh
curl -fsSL https://github.com/Midwayne/codeberg/releases/latest/download/install.sh |
  CODEBERG_VERSION=v0.1.2 CODEBERG_INSTALL_DIR="$HOME/apps/codeberg" sh
```

Stop the running app before upgrading, then repeat the installer. It leaves old
release directories in place so running processes can finish; the next `codeberg`
start removes those no Codeberg has used for an hour, keeping the one it runs
and the one the command points at. Nothing is removed when the install
directory is on a network file system. The in-app updater does the same once an update is
installed. Restart Codeberg after the installer finishes and reload existing
Codeberg browser tabs so they load the updated UI code.
To roll back, run the installer with the previous `CODEBERG_VERSION`; it downloads
that release again. A version chosen this way is pinned (`releases/.pinned`): the
app shows newer releases with the installer command but does not install them.
Running the installer without `CODEBERG_VERSION` removes the pin.
Configuration, projects, chats, indexes, and model downloads stay in
`CODEBERG_HOME` (default `~/.codeberg`). The installer does not change that data.

The launcher checks the same `releases/latest` URL in the background at startup
and every six hours. It never blocks startup. For an installer-managed release it
downloads the matching asset and `SHA256SUMS`, verifies the checksum, unpacks into
a new `releases/` directory, runs its `codeberg version`, and swaps the command
link, the same steps as `install.sh`. The app then offers **Restart to update**;
otherwise the next launch uses the new release. Checks continue while an update
waits, and a newer release replaces it. Failed checks and downloads keep the
current version and appear in **Settings → Updates**; a download fails only after
a minute without data, never on total time. Source checkouts and
other layouts are only told the update command. Version comparisons use numeric
major, minor, and patch components.
Prerelease tags and unstamped development builds skip checks. Source
installs through `launcher/install.sh` stamp the launcher from `VERSION`; direct
`go build` commands produce `dev` unless `-ldflags "-X main.version=vX.Y.Z"` is set.

For manual installation, download an archive and `SHA256SUMS` from the same
release, verify with `sha256sum --check` (or `shasum -a 256 --check` on macOS),
and extract it into a new directory. Keep `bin/` beside `libexec/`, then run
`bin/codeberg`. You may symlink that executable onto PATH; do not copy it alone.

`codeberg uninstall` removes the command and offers to remove managed data.
Release payload directories under `~/.local/share/codeberg` are retained. Once
Codeberg is stopped, remove that directory separately if you no longer need any
installed release. For a custom install prefix, use that prefix instead.

## Build an archive locally

Build machines need all developer prerequisites, ripgrep, Python 3, and
`patchelf` on Linux. Install the ONNX Runtime 1.22.1 Python wheel in a temporary
directory for packaging. Native library bundling fails on unresolved dependencies.

```sh
make dist
python3 -m pip install --no-deps --target build/ort onnxruntime==1.22.1
CODEBERG_ORT_DIR="$PWD/build/ort/onnxruntime" scripts/package-release.sh
python3 scripts/smoke-release.py build/release/codeberg-$(cat VERSION)-darwin-arm64.tar.gz
```

Adjust the smoke-test filename for your platform. The packager downloads a pinned
Node distribution and verifies its upstream checksum. It bundles dependency
libraries, rewrites loader paths, and ad-hoc signs modified macOS binaries.
Set `CODEBERG_ORT_DIR` to the extracted ONNX Runtime directory to include its license and third-party notices; the GitHub workflow sets this automatically.
