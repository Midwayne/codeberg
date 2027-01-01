//go:build windows

package run

import "os/exec"

func setDaemonProcessGroup(_ *exec.Cmd) {}

func terminateDaemon(cmd *exec.Cmd) {
	if cmd == nil || cmd.Process == nil {
		return
	}

	_ = cmd.Process.Kill()
}

func killDaemon(cmd *exec.Cmd) {
	if cmd == nil || cmd.Process == nil {
		return
	}

	_ = cmd.Process.Kill()
}
