package run

import (
	"io"
	"os"
	"os/signal"
	"syscall"
)

// bestEffort writes to a terminal that may have closed. A failed write is
// dropped, so the output keeps reaching the log and the server's pipe stays
// open while it shuts down.
type bestEffort struct{ w io.Writer }

func (b bestEffort) Write(p []byte) (int, error) {
	_, _ = b.w.Write(p)

	return len(p), nil
}

// absorbBrokenPipes keeps the launcher alive when its own output is a pipe
// whose reader died, as `codeberg | tee log` after the terminal closes. Go
// otherwise exits on SIGPIPE from such a write, before stopping the daemon;
// with a handler the write just fails. Handlers do not survive exec, so the
// processes the launcher starts keep the default.
func absorbBrokenPipes() {
	signal.Notify(make(chan os.Signal, 1), syscall.SIGPIPE)
}
