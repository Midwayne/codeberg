package update

import (
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"time"
)

// trashPrefix names a release that pruning has claimed: renamed aside so no
// launcher can choose it, then deleted. A deletion cut short is finished by a
// later start.
const trashPrefix = ".removing."

// pruneReleases removes every installed release no Codeberg needs. It keeps
// keep, the releases the command links point at, releases a launcher leased within
// leaseTerm, and releases a running process uses. Nothing is removed on a network
// filesystem, where other machines' processes cannot be seen, or when running
// processes cannot be listed. It stops early when ctx is done.
func pruneReleases(ctx context.Context, releases string, links []string, keep ...string) {
	if networkFilesystem(releases) {
		return
	}

	for _, trash := range claimUnused(ctx, releases, links, keep) {
		removeTree(ctx, trash)
	}
}

// claimUnused renames each unneeded release aside under the releases lock,
// which Install holds while it places or reuses a release and points the
// command at it, and returns the renamed directories.
func claimUnused(ctx context.Context, releases string, links []string, keep []string) []string {
	inUse, listed := commandLines(ctx)
	if !listed {
		return nil
	}

	unlock, err := lockReleases(ctx, releases)
	if err != nil {
		return nil
	}
	defer unlock()

	for _, link := range links {
		if target, err := filepath.EvalSymlinks(link); err == nil {
			keep = append(keep, releaseOf(target))
		}
	}

	entries, _ := os.ReadDir(releases)
	now := time.Now()

	var claimed []string
	for _, entry := range entries {
		release := filepath.Join(releases, entry.Name())
		if !entry.IsDir() || strings.HasPrefix(entry.Name(), ".") || !isRelease(release) {
			continue
		}

		// A release from before leases existed gets one when first seen, so
		// an older launcher still starting from it has an hour.
		if _, err := os.Stat(filepath.Join(release, leaseName)); os.IsNotExist(err) {
			_ = renewLease(release)

			continue
		}

		if leased(release, now) || kept(release, keep) || strings.Contains(inUse, release+string(filepath.Separator)) {
			continue
		}

		trash := filepath.Join(releases, trashPrefix+entry.Name())
		if os.Rename(release, trash) == nil {
			claimed = append(claimed, trash)
		}
	}

	return claimed
}

// commandLines is every running process's command line, one per line, never
// cut to the terminal width (-ww).
func commandLines(ctx context.Context) (string, bool) {
	output, err := exec.CommandContext(ctx, "ps", "-A", "-ww", "-o", "args=").Output()

	return string(output), err == nil
}

func kept(release string, keep []string) bool {
	for _, path := range keep {
		if path != "" && filepath.Clean(path) == release {
			return true
		}
	}

	return false
}

// isRelease reports whether dir holds a release's launcher, so nothing else
// that happens to sit in the releases directory is removed.
func isRelease(dir string) bool {
	info, err := os.Lstat(filepath.Join(dir, "bin", "codeberg"))

	return err == nil && info.Mode().IsRegular()
}

// releaseOf is the release directory of <release>/bin/codeberg.
func releaseOf(launcher string) string {
	return filepath.Dir(filepath.Dir(launcher))
}
