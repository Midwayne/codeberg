package update

import (
	"errors"
	"os"
	"strings"
	"syscall"
)

// RestartedEnv marks a launcher started by an in-app restart, so it does not
// open a second browser tab: the open page reloads itself.
const RestartedEnv = "CODEBERG_RESTARTED"

// ErrNotReady refuses a restart before an update is installed.
var ErrNotReady = errors.New("no update is ready to apply")

// ErrChanged refuses a restart into a release the page has not shown yet.
var ErrChanged = errors.New("a different update is ready")

// RequestRestart asks the launcher to restart into the installed update.
// A non-empty version must match it: a newer release that finished since the
// page last looked is refused, so the restart never starts a version the
// page did not announce.
func (m *Manager) RequestRestart(version string) error {
	m.mu.Lock()
	ready := m.ready
	accepted := ready != "" && (version == "" || version == ready)
	m.restarting = m.restarting || accepted
	m.mu.Unlock()

	switch {
	case ready == "":
		return ErrNotReady
	case !accepted:
		return ErrChanged
	}

	m.once.Do(func() { close(m.restart) })

	return nil
}

// Restarts closes once a restart has been requested.
func (m *Manager) Restarts() <-chan struct{} { return m.restart }

// Exec replaces this launcher with the release it installed, keeping its
// arguments, terminal, and environment. It runs that release directly rather
// than through the shared command link, which another install may have moved
// since. It returns only on failure.
func (m *Manager) Exec(args []string) error {
	m.mu.Lock()
	target := m.target
	m.mu.Unlock()

	if target == "" {
		return ErrNotReady
	}

	target, name := execPaths(target, m.link)

	env := []string{RestartedEnv + "=1"}
	for _, entry := range os.Environ() {
		if !strings.HasPrefix(entry, RestartedEnv+"=") {
			env = append(env, entry)
		}
	}

	return syscall.Exec(target, append([]string{name}, args...), env)
}

// execPaths is what a restart runs and the argv[0] it gives it. The command
// link stays argv[0] so the new launcher finds it again. A rollback pinned
// since the restart was asked for wins: the restart runs the version the
// command now points at.
func execPaths(target, link string) (path, name string) {
	if link == "" {
		return target, target
	}

	if pinnedVersion(releaseRoot(target)) != "" {
		return link, link
	}

	return target, link
}
