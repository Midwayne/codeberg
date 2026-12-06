package update

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"
)

func latestIs(version string) func(context.Context) string {
	return func(context.Context) string { return version }
}

func waitForState(t *testing.T, m *Manager, want string) Status {
	t.Helper()

	deadline := time.Now().Add(2 * time.Second)
	for time.Now().Before(deadline) {
		if status := m.Status(); status.State == want {
			return status
		}

		time.Sleep(5 * time.Millisecond)
	}

	t.Fatalf("state = %q, want %q", m.Status().State, want)

	return Status{}
}

func TestManagerDownloadsNewerReleaseThenAllowsRestart(t *testing.T) {
	var installed string
	install := func(_ context.Context, version string, progress func(float64)) error {
		installed = version
		progress(0.5)

		return nil
	}
	m := NewManager("v1.2.3", latestIs("v1.3.0"), install, "")
	defer m.Close()

	if err := m.RequestRestart(); !errors.Is(err, ErrNotReady) {
		t.Fatalf("restart before download: err = %v, want ErrNotReady", err)
	}

	m.Check()
	status := waitForState(t, m, StateReady)

	if installed != "v1.3.0" || status.Latest != "v1.3.0" || !status.Automatic || status.NotesURL != notesURL("v1.3.0") {
		t.Fatalf("unexpected ready status %+v (installed %q)", status, installed)
	}

	if err := m.RequestRestart(); err != nil {
		t.Fatal(err)
	}

	select {
	case <-m.Restarts():
	default:
		t.Fatal("restart request did not reach the launcher")
	}
}

func TestManagerReportsManualUpdateWithoutDownloading(t *testing.T) {
	m := NewManager("v1.2.3", latestIs("v1.3.0"), nil, sourceCommand)
	defer m.Close()

	m.Check()
	status := waitForState(t, m, StateAvailable)

	if status.Automatic || status.Command != sourceCommand || status.Latest != "v1.3.0" {
		t.Fatalf("unexpected manual status %+v", status)
	}

	if err := m.RequestRestart(); !errors.Is(err, ErrNotReady) {
		t.Fatalf("manual install allowed a restart: %v", err)
	}
}

func TestManagerOutcomes(t *testing.T) {
	failing := func(context.Context, string, func(float64)) error { return errors.New("disk full") }

	for _, tc := range []struct {
		name, latest, want string
		install            Install
	}{
		{"up to date", "v1.2.3", StateCurrent, failing},
		{"older release", "v1.2.0", StateCurrent, failing},
		{"unreachable", "", StateError, failing},
		{"download failure", "v1.2.4", StateError, failing},
	} {
		t.Run(tc.name, func(t *testing.T) {
			m := NewManager("v1.2.3", latestIs(tc.latest), tc.install, "")
			defer m.Close()

			m.Check()
			status := waitForState(t, m, tc.want)

			if tc.want == StateError && status.Message == "" {
				t.Fatal("error state has no message")
			}
		})
	}
}

func TestDevelopmentBuildNeverChecks(t *testing.T) {
	latest := func(context.Context) string {
		t.Error("development build contacted the release server")

		return ""
	}
	m := NewManager("dev", latest, nil, "")
	defer m.Close()

	if status := m.Check(); status.State != StateUnsupported {
		t.Fatalf("state = %q, want unsupported", status.State)
	}

	time.Sleep(20 * time.Millisecond)
}

func TestCloseCancelsDownloadWithoutReportingFailure(t *testing.T) {
	started := make(chan struct{})
	stopped := make(chan struct{})
	install := func(ctx context.Context, _ string, _ func(float64)) error {
		close(started)
		<-ctx.Done()
		close(stopped)

		return ctx.Err()
	}
	m := NewManager("v1.2.3", latestIs("v1.2.4"), install, "")

	m.Check()
	<-started
	m.Close()

	select {
	case <-stopped:
	case <-time.After(time.Second):
		t.Fatal("download was not cancelled")
	}

	time.Sleep(20 * time.Millisecond)
	if state := m.Status().State; state != StateDownloading {
		t.Fatalf("cancelled download reported %q", state)
	}
}

func TestHandlerServesStatusChecksAndRestarts(t *testing.T) {
	m := NewManager("v1.2.3", latestIs("v1.2.4"), func(context.Context, string, func(float64)) error { return nil }, "")
	defer m.Close()

	server := httptest.NewServer(m.Handler())
	defer server.Close()

	expect := func(method, path string, want int) {
		t.Helper()

		req, _ := http.NewRequest(method, server.URL+path, nil)
		response, err := http.DefaultClient.Do(req)
		if err != nil {
			t.Fatal(err)
		}
		response.Body.Close()

		if response.StatusCode != want {
			t.Fatalf("%s %s = %d, want %d", method, path, response.StatusCode, want)
		}
	}

	expect(http.MethodGet, "/", http.StatusOK)
	expect(http.MethodPost, "/restart", http.StatusConflict)
	expect(http.MethodGet, "/restart", http.StatusMethodNotAllowed)
	expect(http.MethodPost, "/check", http.StatusOK)

	waitForState(t, m, StateReady)
	expect(http.MethodPost, "/restart", http.StatusAccepted)
}
