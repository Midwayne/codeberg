package run

import (
	"bytes"
	"errors"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/console"
)

func TestStandaloneSupervisionHandlesStopsAndRestart(t *testing.T) {
	var out bytes.Buffer
	term := console.New(&out, false)
	c := &config.Config{WebPort: "48088"}

	t.Run("clean termination via stops.terminate", func(t *testing.T) {
		daemonExited := make(chan struct{})
		shutdown, stops := withTermination()

		done := make(chan error, 1)
		go func() {
			done <- serveStandalone(c, term, daemonExited, Updates{Restarted: true}, stops)
		}()

		time.Sleep(50 * time.Millisecond)
		shutdown()

		select {
		case err := <-done:
			if err != nil {
				t.Fatalf("serveStandalone stop = %v; want nil", err)
			}
		case <-time.After(3 * time.Second):
			t.Fatal("standalone supervision did not stop on terminate")
		}

		if !strings.Contains(out.String(), "http://127.0.0.1:48088") {
			t.Fatalf("expected ready URL in terminal output, got %q", out.String())
		}
	})

	t.Run("restart returns ErrRestart unless termination raced", func(t *testing.T) {
		daemonExited := make(chan struct{})
		restart := make(chan struct{})
		_, stops := withTermination()

		done := make(chan error, 1)
		go func() {
			done <- superviseStandalone(daemonExited, restart, stops)
		}()

		close(restart)
		select {
		case err := <-done:
			if !errors.Is(err, ErrRestart) {
				t.Fatalf("superviseStandalone restart = %v; want ErrRestart", err)
			}
		case <-time.After(3 * time.Second):
			t.Fatal("standalone supervision did not return on restart")
		}

		// When termination already raced with restart, stay stopped (nil).
		shutdown, racedStops := withTermination()
		shutdown()
		if err := superviseStandalone(daemonExited, restart, racedStops); err != nil {
			t.Fatalf("raced restart returned %v; want nil", err)
		}
	})

	t.Run("unexpected daemon exit returns actionable error", func(t *testing.T) {
		daemonExited := make(chan struct{})
		_, stops := withTermination()
		close(daemonExited)

		err := superviseStandalone(daemonExited, nil, stops)
		if err == nil {
			t.Fatal("expected error when standalone daemon exits unexpectedly")
		}

		if !errors.Is(err, errStandaloneExited) {
			t.Fatalf("unexpected daemon exit error = %v; want %v", err, errStandaloneExited)
		}
	})
}

func TestProbeWebRuntimeEmptyArtifacts(t *testing.T) {
	dir := t.TempDir()
	artifacts := config.Artifacts{
		DaemonBin: filepath.Join(dir, "codeberg-d"),
		WebUIDir:  filepath.Join(dir, "web-ui", "dist"),
	}

	status := ProbeWebRuntime(artifacts)
	if status.DaemonPresent || status.DaemonStandalone {
		t.Fatalf("empty dir status = %+v; want all false", status)
	}
}
