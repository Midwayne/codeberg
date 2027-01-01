//go:build unix

package run

import (
	"os"
	"os/signal"
	"syscall"
)

// absorbBrokenPipes keeps the launcher alive when its own output is a pipe
// whose reader died, as `codeberg | tee log` after the terminal closes. Go
// otherwise exits on SIGPIPE from such a write, before stopping the daemon;
// with a handler the write just fails. Handlers do not survive exec, so the
// processes the launcher starts keep the default.
func absorbBrokenPipes() {
	signal.Notify(make(chan os.Signal, 1), syscall.SIGPIPE)
}

func interruptSignal() os.Signal {
	return syscall.SIGINT
}

// terminationSignals are the signals that shut Codeberg down. SIGHUP is left
// out when it is already ignored, as under nohup, so Codeberg keeps running
// after the terminal closes.
func terminationSignals() []os.Signal {
	if signal.Ignored(syscall.SIGHUP) {
		return []os.Signal{syscall.SIGTERM}
	}

	return []os.Signal{syscall.SIGTERM, syscall.SIGHUP}
}
