//go:build windows

package update

import (
	"errors"
	"os"
	"os/exec"
)

// execReplace spawns the updated executable on Windows (which lacks POSIX exec)
// and exits with its status code.
func execReplace(target, _ string, args, env []string) error {
	cmd := exec.Command(target, args...)
	cmd.Stdin = os.Stdin
	cmd.Stdout = os.Stdout
	cmd.Stderr = os.Stderr
	cmd.Env = env

	err := cmd.Run()
	if err == nil {
		os.Exit(0)
	}

	var exitErr *exec.ExitError
	if errors.As(err, &exitErr) {
		os.Exit(exitErr.ExitCode())
	}

	return err
}
