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

// RequestRestart asks the launcher to restart into the installed update.
func (m *Manager) RequestRestart() error {
	if m.Status().State != StateReady {
		return ErrNotReady
	}

	m.once.Do(func() { close(m.restart) })

	return nil
}

// Restarts closes once a restart has been requested.
func (m *Manager) Restarts() <-chan struct{} { return m.restart }

// Exec replaces this launcher with the updated command, keeping its
// arguments, terminal, and environment. It returns only on failure.
func (m *Manager) Exec(args []string) error {
	if m.link == "" {
		return ErrNotReady
	}

	env := []string{RestartedEnv + "=1"}
	for _, entry := range os.Environ() {
		if !strings.HasPrefix(entry, RestartedEnv+"=") {
			env = append(env, entry)
		}
	}

	return syscall.Exec(m.link, append([]string{m.link}, args...), env)
}
