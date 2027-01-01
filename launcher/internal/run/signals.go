package run

import (
	"os"
	"os/signal"
)

// watchTermination runs stop on interrupt and platform termination signals.
// With ignore, the rest of teardown ignores those signals; a restart passes
// false so the new release inherits default dispositions.
func watchTermination(stop func()) (end func(ignore bool)) {
	handled := append([]os.Signal{interruptSignal()}, terminationSignals()...)

	signals := make(chan os.Signal, 1)
	signal.Notify(signals, handled...)

	done := make(chan struct{})
	go func() {
		for {
			select {
			case <-signals:
				stop()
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
