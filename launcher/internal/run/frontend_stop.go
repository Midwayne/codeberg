package run

import (
	"errors"
	"os/exec"
	"sync"
	"syscall"
	"time"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/console"
	"codeberg.org/codeberg/launcher/internal/searxng"
)

// frontEndGrace is how long the browser server may take to save and exit.
const frontEndGrace = 15 * time.Second

// outputGrace is how long its remaining output may take once it has exited.
const outputGrace = 2 * time.Second

// serveUntilStopped runs the browser UI, then stops the daemon. The browser
// UI shares this terminal's process group: SIGINT (Ctrl-C) reaches it and
// exits it. SIGTERM or SIGHUP means "shut down": the browser UI is stopped
// gracefully first, while the daemon still serves its last requests.
func serveUntilStopped(c *config.Config, term *console.Terminal, fe frontEnd, search *searxng.ControlServer,
	logs *sessionLogs, updates Updates, stop func()) error {
	shutdown, stops := withTermination()
	end := stopOnTermination(shutdown)

	err := serveBrowser(c, term, fe, search, logs, updates, stops)

	stop()

	// A restart keeps listening until the new release starts; a shutdown
	// ignores further requests while its teardown finishes.
	err, restarting := settle(err, stops)
	if restarting {
		holdForRestart(end, stops)
	} else {
		end(true)
	}

	return frontEndResult(err)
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

// stopRequests ask the browser server to stop: terminate gracefully, force
// at once when shutdown is asked for again.
type stopRequests struct {
	terminate <-chan struct{}
	force     <-chan struct{}
}

// withTermination returns shutdown and the requests it makes: the first call
// asks the browser server to stop gracefully, the next to stop now.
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

// superviseFrontEnd waits for the browser server to exit, a restart, or a
// shutdown. The server closes its own browser sessions and MCP servers when
// it stops.
func superviseFrontEnd(cmd *exec.Cmd, restart <-chan struct{}, stops stopRequests, listenerExited <-chan struct{}) error {
	exited := make(chan error, 1)
	go func() { exited <- cmd.Wait() }()

	select {
	case err := <-exited:
		return err
	case <-listenerExited:
		// The private agent is unreachable. Let it save before releasing the home lock.
		_ = stopFrontEnd(cmd, exited, stops.force)
		return errors.New("the Rust web listener stopped unexpectedly. Restart Codeberg or set CODEBERG_WEB_RUNTIME=node")
	case <-restart:
		err := stopFrontEnd(cmd, exited, stops.force)

		// Asked to quit while the restart stopped the server: stay stopped.
		if requested(stops.terminate) {
			return err
		}

		return ErrRestart
	case <-stops.terminate:
		return stopFrontEnd(cmd, exited, stops.force)
	}
}

// stopFrontEnd lets the browser server finish saving, then kills it if it
// overstays or force closes, and returns how it exited. The server ignores a
// repeated SIGTERM, so one that also reached it from elsewhere is harmless.
func stopFrontEnd(cmd *exec.Cmd, exited <-chan error, force <-chan struct{}) error {
	_ = cmd.Process.Signal(syscall.SIGTERM)

	select {
	case err := <-exited:
		return err
	case <-time.After(frontEndGrace):
	case <-force:
	}

	_ = cmd.Process.Kill()

	return <-exited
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
