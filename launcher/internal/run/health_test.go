package run

import (
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"
	"time"
)

// The launcher waits on the daemon before starting the browser UI, so it
// must notice a daemon that turns healthy quickly instead of on a coarse tick.
func TestWaitHealthyNoticesAQuicklyHealthyDaemon(t *testing.T) {
	var healthyAt atomic.Int64
	healthyAt.Store(time.Now().Add(100 * time.Millisecond).UnixNano())

	daemon := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if time.Now().UnixNano() < healthyAt.Load() {
			w.WriteHeader(http.StatusServiceUnavailable)
			return
		}
		w.WriteHeader(http.StatusOK)
	}))
	defer daemon.Close()

	start := time.Now()
	if err := waitHealthy(daemon.URL, make(chan struct{}), 10*time.Second); err != nil {
		t.Fatalf("waitHealthy: %v", err)
	}

	if waited := time.Since(start); waited > 350*time.Millisecond {
		t.Fatalf("noticed a daemon healthy at 100ms only after %s", waited)
	}
}
