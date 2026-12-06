package update

import (
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"time"
)

// Manual update steps, shown when this installation cannot update itself.
const (
	sourceCommand    = "git pull && ./launcher/update.sh"
	installerCommand = "curl -fsSL " + releasesURL + "/latest/download/install.sh | sh"
)

// downloadTimeout bounds one release download on a slow connection.
const downloadTimeout = 30 * time.Minute

// ForInstall builds the update manager for the running launcher. Only an
// installer-managed prebuilt release (a symlinked command pointing into
// <prefix>/releases/<release>/bin) downloads and applies updates itself;
// source checkouts and other layouts get the manual command instead.
func ForInstall(current string, prebuilt bool) *Manager {
	command := sourceCommand
	if prebuilt {
		command = installerCommand
	}

	platform, supported := releasePlatform(runtime.GOOS, runtime.GOARCH)
	releases, link, located := locate(executable(), linkCandidates())
	if !prebuilt || !supported || !located {
		return NewManager(current, Latest(), nil, command)
	}

	installer := &Installer{Base: releasesURL, Platform: platform, Releases: releases, Link: link,
		Client: &http.Client{Timeout: downloadTimeout}}
	manager := NewManager(current, Latest(), installer.Install, command)
	manager.link = link

	return manager
}

// releasePlatform names the release asset for this system, like install.sh.
func releasePlatform(goos, goarch string) (string, bool) {
	switch goos + "/" + goarch {
	case "darwin/arm64":
		return "darwin-arm64", true
	case "darwin/amd64":
		return "darwin-x64", true
	case "linux/amd64":
		return "linux-x64", true
	default:
		return "", false
	}
}

// locate returns the releases directory holding exe and the command symlink
// that points at it. exe must be <releases>/<release>/bin/codeberg.
func locate(exe string, candidates []string) (releases, link string, ok bool) {
	bin := filepath.Dir(exe)
	releases = filepath.Dir(filepath.Dir(bin))
	if exe == "" || filepath.Base(bin) != "bin" || filepath.Base(releases) != "releases" {
		return "", "", false
	}

	for _, candidate := range candidates {
		info, err := os.Lstat(candidate)
		if err != nil || info.Mode()&os.ModeSymlink == 0 {
			continue
		}

		if target, err := filepath.EvalSymlinks(candidate); err == nil && target == exe {
			return releases, candidate, true
		}
	}

	return "", "", false
}

// executable is the running launcher with symlinks resolved, or "".
func executable() string {
	exe, err := os.Executable()
	if err != nil {
		return ""
	}

	resolved, err := filepath.EvalSymlinks(exe)
	if err != nil {
		return ""
	}

	return resolved
}

// linkCandidates are the places the installer may have put the command: the
// one this launcher was started through, then the installer's defaults.
func linkCandidates() []string {
	var candidates []string

	if path, err := exec.LookPath(os.Args[0]); err == nil {
		if absolute, err := filepath.Abs(path); err == nil {
			candidates = append(candidates, absolute)
		}
	}

	if dir := os.Getenv("CODEBERG_BIN_DIR"); filepath.IsAbs(dir) {
		candidates = append(candidates, filepath.Join(dir, "codeberg"))
	}

	if home, err := os.UserHomeDir(); err == nil {
		candidates = append(candidates, filepath.Join(home, ".local", "bin", "codeberg"))
	}

	return candidates
}
