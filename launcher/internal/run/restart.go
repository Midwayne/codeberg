package run

import "sync"

// pendingRestart keeps the shutdown-signal subscription through a restart's
// remaining teardown, which the caller finishes before starting the new
// release. A SIGTERM or SIGHUP then neither kills the launcher partway
// through nor goes unheard.
var pendingRestart struct {
	mu    sync.Mutex
	end   func(ignore bool)
	stops stopRequests
}

func holdForRestart(end func(ignore bool), stops stopRequests) {
	pendingRestart.mu.Lock()
	defer pendingRestart.mu.Unlock()

	pendingRestart.end = end
	pendingRestart.stops = stops
}

// ProceedWithRestart ends that subscription just before the new release
// starts and reports whether to start it: not when the user asked to quit
// during the teardown. The new release gets the default dispositions, or
// SIGHUP still ignored under nohup.
func ProceedWithRestart() bool {
	pendingRestart.mu.Lock()
	end, stops := pendingRestart.end, pendingRestart.stops
	pendingRestart.end = nil
	pendingRestart.mu.Unlock()

	if end == nil {
		return true
	}

	end(false)

	return !requested(stops.terminate)
}
