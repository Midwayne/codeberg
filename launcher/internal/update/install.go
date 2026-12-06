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

// Install implements [Install].
func (i *Installer) Install(ctx context.Context, version string, progress func(float64)) error {
	if release := i.installed(version); release != "" {
		return i.activate(release)
	}

	work, err := os.MkdirTemp(i.Releases, ".update.")
	if err != nil {
		return fmt.Errorf("cannot write to %s: %w", i.Releases, err)
	}
	defer os.RemoveAll(work)

	payload, err := i.fetchRelease(ctx, work, version, progress)
	if err != nil {
		return err
	}

	suffix := strings.TrimPrefix(filepath.Base(work), ".update.")
	release := filepath.Join(i.Releases, fmt.Sprintf("%s-%s-%s", version, i.Platform, suffix))
	if err := os.Rename(payload, release); err != nil {
		return err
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

// installed finds a complete earlier install of version, e.g. from another
// running instance or a re-run of the installer.
func (i *Installer) installed(version string) string {
	matches, _ := filepath.Glob(filepath.Join(i.Releases, version+"-"+i.Platform+"-*"))

	for _, release := range matches {
		if missingReleaseFile(release) == "" {
			return release
		}
	}

	return ""
}

// activate swaps the command link atomically, as the installer does.
func (i *Installer) activate(release string) error {
	temporary := filepath.Join(filepath.Dir(i.Link), fmt.Sprintf(".codeberg.update.%d", os.Getpid()))
	_ = os.Remove(temporary)

	if err := os.Symlink(filepath.Join(release, "bin", "codeberg"), temporary); err != nil {
		return fmt.Errorf("cannot update %s: %w", i.Link, err)
	}

	if err := os.Rename(temporary, i.Link); err != nil {
		_ = os.Remove(temporary)

		return fmt.Errorf("cannot update %s: %w", i.Link, err)
	}

	return nil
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
