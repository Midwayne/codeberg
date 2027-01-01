//go:build windows

package run

import "os/exec"

func setDaemonProcessGroup(_ *exec.Cmd) {}

func terminateDaemon(cmd *exec.Cmd) {
	_ = cmd.Process.Kill()
}

func killDaemon(cmd *exec.Cmd) {
	_ = cmd.Process.Kill()
}
