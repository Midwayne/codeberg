package run

import (
	"errors"
	"sync"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/console"
)

// ErrRestart reports that the browser UI asked to restart into an update.
var ErrRestart = errors.New("restart requested")

// Updates is the launcher's in-app update service: the control bridge the
// daemon talks to, and a channel that closes when a restart is asked.
// Restarted marks a run started by such a restart; its page is already open.
type Updates struct {
	URL       string
	Token     string
	Restart   <-chan struct{}
	Restarted bool
}

// stopRequests ask the run loop to terminate gracefully, or force stop when
// shutdown is requested again.
type stopRequests struct {
	terminate <-chan struct{}
	force     <-chan struct{}
}

// withTermination returns shutdown and the channels it closes: the first call
// requests graceful shutdown, the second escalates to force.
func withTermination() (shutdown func(), requests stopRequests) {
	terminate := make(chan struct{})
	force := make(chan struct{})
	var mu sync.Mutex
	calls := 0

	shutdown = func() {
		mu.Lock()
		defer mu.Unlock()

		calls++
		switch calls {
		case 1:
			close(terminate)
		case 2:
			close(force)
		}
	}

	return shutdown, stopRequests{terminate: terminate, force: force}
}

// serveUntilStopped announces the browser URL and supervises codeberg-d until
// termination, restart, or unexpected exit, then stops the daemon.
func serveUntilStopped(c *config.Config, term *console.Terminal, daemonExited <-chan struct{}, updates Updates, stop func()) error {
	shutdown, stops := withTermination()
	end := watchTermination(shutdown)

	err := serveStandalone(c, term, daemonExited, updates, stops)

	stop()

	// A restart keeps listening until the new release starts; a shutdown
	// ignores further requests while its teardown finishes.
	err, restarting := settle(err, stops)
	if restarting {
		holdForRestart(end, stops)
	} else {
		end(true)
	}

	return err
}

// settle decides how the run ends once the daemon has stopped. A quit asked
// for after a restart began, even while the daemon stopped, wins: Codeberg
// stays stopped rather than starting the new release.
func settle(err error, stops stopRequests) (error, bool) {
	if !errors.Is(err, ErrRestart) {
		return err, false
	}

	if requested(stops.terminate) {
		return nil, false
	}

	return err, true
}

// requested reports whether ch has closed.
func requested(ch <-chan struct{}) bool {
	select {
	case <-ch:
		return true
	default:
		return false
	}
}
