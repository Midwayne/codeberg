package update

import (
	"context"
	"path/filepath"
)

// reuse activates a complete earlier install of version and returns its
// launcher, or "" when there is none. The releases lock keeps pruning from
// claiming it until the command points at it, which pruning always keeps.
// The lease also covers a later link change; a release this user cannot
// write to, such as one unpacked with sudo, is reused without one.
func (i *Installer) reuse(ctx context.Context, version string) (string, error) {
	unlock, err := lockForInstall(ctx, i.Releases)
	if err != nil {
		return "", err
	}
	defer unlock()

	if err := checkPin(i.Releases); err != nil {
		return "", err
	}

	release := i.installed(version)
	if release == "" {
		return "", nil
	}

	_ = renewLease(release)

	return i.activate(release)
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
