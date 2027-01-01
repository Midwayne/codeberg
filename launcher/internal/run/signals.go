package run

import (
	"os"
	"os/signal"
	"syscall"
)

// stopOnTermination runs stop on SIGTERM/SIGHUP while leaving SIGINT to the
// foreground Node browser server.
func stopOnTermination(stop func()) (end func(ignore bool)) {
	return watchTermination(stop, false)
}

// watchTermination runs stop on termination signals (and on SIGINT when
// stopOnInt is true, as in standalone mode where there is no foreground Node
// child). With ignore, the rest of teardown ignores those signals; a restart
// passes false so the new release inherits default dispositions.
func watchTermination(stop func(), stopOnInt bool) (end func(ignore bool)) {
	handled := terminationSignals()
	if stopOnInt {
		handled = append([]os.Signal{syscall.SIGINT}, handled...)
	}

	notify := handled
	if !stopOnInt {
		notify = append([]os.Signal{syscall.SIGINT}, handled...)
	}

	signals := make(chan os.Signal, 1)
	signal.Notify(signals, notify...)

	done := make(chan struct{})
	go func() {
		for {
			select {
			case s := <-signals:
				if stopOnInt || s != syscall.SIGINT {
					stop()
				}
			case <-done:
				return
			}
		}
	}()

	return func(ignore bool) {
		// Ignoring first leaves no moment with the default action.
		if ignore {
			signal.Ignore(handled...)
		}

		signal.Stop(signals)
		close(done)
	}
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
