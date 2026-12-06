package update

import (
	"context"
	"fmt"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"time"
)

// A release must hold these before the command is pointed at it; the list
// matches the installer's own checks.
var (
	releaseExecutables = []string{
		"bin/codeberg",
		"libexec/core/build/bin/codeberg-d",
		"libexec/core/build/bin/cberg-index",
		"libexec/runtime/bin/node",
		"libexec/runtime/bin/rg",
	}
	releaseFiles = []string{"libexec/agent/dist/web.js", "libexec/agent/web-ui/dist/index.html"}
)

// Installer downloads a verified release into Releases and points Link at it,
// the same layout install.sh creates. The running release is left untouched.
type Installer struct {
	Base     string
	Platform string
	Releases string
	Link     string
	Client   *http.Client
}

// Prune removes every release no Codeberg needs, keeping the releases in
// keep and the ones the command, and any other codeberg link the installer
// may have made, point at. It stops early when ctx is done.
func (i *Installer) Prune(ctx context.Context, keep ...string) {
	links := append([]string{i.Link}, linkCandidates()...)

	pruneReleases(ctx, i.Releases, links, keep...)
}

// Install implements [Install].
func (i *Installer) Install(ctx context.Context, version string, progress func(float64)) (string, error) {
	// reuse also stops here when the installer pinned a rollback since this
	// launcher started.
	launcher, err := i.reuse(ctx, version)
	if err != nil || launcher != "" {
		return launcher, err
	}

	work, err := os.MkdirTemp(i.Releases, stagingPattern())
	if err != nil {
		return "", fmt.Errorf("cannot write to %s: %w", i.Releases, err)
	}
	defer os.RemoveAll(work)

	payload, err := i.fetchRelease(ctx, work, version, progress)
	if err != nil {
		return "", err
	}

	// Leased before it appears in releases, so other instances' pruning
	// keeps it while this launcher may restart into it.
	if err := renewLease(payload); err != nil {
		return "", err
	}

	name := filepath.Base(work)
	suffix := name[strings.LastIndex(name, ".")+1:]
	release := filepath.Join(i.Releases, fmt.Sprintf("%s-%s-%s", version, i.Platform, suffix))

	return i.place(ctx, payload, release)
}

// place moves a verified release into releases and points the command at it
// under the releases lock, so pruning never finds it unclaimed in between.
func (i *Installer) place(ctx context.Context, payload, release string) (string, error) {
	unlock, err := lockForInstall(ctx, i.Releases)
	if err != nil {
		return "", err
	}
	defer unlock()

	if err := checkPin(i.Releases); err != nil {
		return "", err
	}

	if err := os.Rename(payload, release); err != nil {
		return "", err
	}

	return i.activate(release)
}

// fetchRelease downloads, verifies, unpacks, and checks one release in work.
func (i *Installer) fetchRelease(ctx context.Context, work, version string, progress func(float64)) (string, error) {
	asset := fmt.Sprintf("codeberg-%s-%s.tar.gz", version, i.Platform)
	download := i.Base + "/download/" + version + "/"

	expected, err := expectedSum(ctx, i.Client, download+"SHA256SUMS", asset)
	if err != nil {
		return "", err
	}

	archive := filepath.Join(work, asset)
	actual, err := downloadFile(ctx, i.Client, download+asset, archive, progress)
	if err != nil {
		return "", err
	}

	if actual != expected {
		return "", fmt.Errorf("checksum mismatch for %s", asset)
	}

	payload := filepath.Join(work, "payload")
	if err := unpack(ctx, archive, payload); err != nil {
		return "", err
	}

	return payload, validateRelease(ctx, payload)
}

// activate swaps the command link atomically, as the installer does, and
// returns the release's launcher.
func (i *Installer) activate(release string) (string, error) {
	launcher := filepath.Join(release, "bin", "codeberg")
	temporary := filepath.Join(filepath.Dir(i.Link), fmt.Sprintf(".codeberg.update.%d", os.Getpid()))
	_ = os.Remove(temporary)

	if err := os.Symlink(launcher, temporary); err != nil {
		return "", fmt.Errorf("cannot update %s: %w", i.Link, err)
	}

	if err := os.Rename(temporary, i.Link); err != nil {
		_ = os.Remove(temporary)

		return "", fmt.Errorf("cannot update %s: %w", i.Link, err)
	}

	return launcher, nil
}

func unpack(ctx context.Context, archive, into string) error {
	if err := os.Mkdir(into, 0o755); err != nil {
		return err
	}

	output, err := exec.CommandContext(ctx, "tar", "-xzf", archive, "-C", into).CombinedOutput()
	if err != nil {
		return fmt.Errorf("cannot unpack release: %v %s", err, strings.TrimSpace(string(output)))
	}

	return nil
}

func validateRelease(ctx context.Context, release string) error {
	if missing := missingReleaseFile(release); missing != "" {
		return fmt.Errorf("incomplete release: missing %s", missing)
	}

	check, cancel := context.WithTimeout(ctx, 30*time.Second)
	defer cancel()

	if err := exec.CommandContext(check, filepath.Join(release, "bin", "codeberg"), "version").Run(); err != nil {
		return fmt.Errorf("the new release cannot run on this system: %w", err)
	}

	return nil
}

func missingReleaseFile(release string) string {
	for _, name := range releaseExecutables {
		info, err := os.Stat(filepath.Join(release, name))
		if err != nil || !info.Mode().IsRegular() || info.Mode()&0o111 == 0 {
			return name
		}
	}

	for _, name := range releaseFiles {
		if info, err := os.Stat(filepath.Join(release, name)); err != nil || !info.Mode().IsRegular() {
			return name
		}
	}

	return ""
}
