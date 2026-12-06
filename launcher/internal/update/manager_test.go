package update

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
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
	install := func(_ context.Context, version string, progress func(float64)) (string, error) {
		installed = version
		progress(0.5)

		return "/releases/" + version + "/bin/codeberg", nil
	}
	m := NewManager("v1.2.3", latestIs("v1.3.0"), install, "")
	defer m.Close()

	if err := m.RequestRestart(""); !errors.Is(err, ErrNotReady) {
		t.Fatalf("restart before download: err = %v, want ErrNotReady", err)
	}

	m.Check()
	status := waitForState(t, m, StateReady)

	if installed != "v1.3.0" || status.Latest != "v1.3.0" || !status.Automatic || status.NotesURL != notesURL("v1.3.0") {
		t.Fatalf("unexpected ready status %+v (installed %q)", status, installed)
	}

	if err := m.RequestRestart("v1.3.0"); err != nil {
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

	if err := m.RequestRestart(""); !errors.Is(err, ErrNotReady) {
		t.Fatalf("manual install allowed a restart: %v", err)
	}
}

func TestManagerOutcomes(t *testing.T) {
	failing := func(context.Context, string, func(float64)) (string, error) { return "", errors.New("disk full") }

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

func TestCloseWaitsForCancelledDownloadWithoutReportingFailure(t *testing.T) {
	started := make(chan struct{})
	var cleaned atomic.Bool
	install := func(ctx context.Context, _ string, _ func(float64)) (string, error) {
		close(started)
		<-ctx.Done()

		// Removing the staging directory takes a moment after cancellation.
		time.Sleep(50 * time.Millisecond)
		cleaned.Store(true)

		return "", ctx.Err()
	}
	m := NewManager("v1.2.3", latestIs("v1.2.4"), install, "")

	m.Check()
	<-started
	m.Close()

	if !cleaned.Load() {
		t.Fatal("Close returned before the download finished cleaning up")
	}

	if state := m.Status().State; state != StateDownloading {
		t.Fatalf("cancelled download reported %q", state)
	}
}

func TestHandlerServesStatusChecksAndRestarts(t *testing.T) {
	succeed := func(context.Context, string, func(float64)) (string, error) { return "/bin/codeberg", nil }
	m := NewManager("v1.2.3", latestIs("v1.2.4"), succeed, "")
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

func TestReadyUpdateKeepsCheckingForNewerReleases(t *testing.T) {
	var latest atomic.Value
	latest.Store("v1.3.0")
	var failNext atomic.Bool
	install := func(_ context.Context, version string, _ func(float64)) (string, error) {
		if failNext.Load() {
			return "", errors.New("disk full")
		}

		return "/releases/" + version + "/bin/codeberg", nil
	}
	m := NewManager("v1.2.3", func(context.Context) string { return latest.Load().(string) }, install, "")
	defer m.Close()

	expectReady := func(version string) Status {
		t.Helper()

		waitForState(t, m, StateReady)
		waitIdle(t, m)

		status := m.Status()
		if status.State != StateReady || status.Latest != version || m.Installed() != version || status.Checking || status.Next != "" {
			t.Fatalf("status %+v, installed %q, want %s ready", status, m.Installed(), version)
		}

		return status
	}

	m.Check()
	expectReady("v1.3.0")

	// Nothing newer: the downloaded release stays on offer while the check runs.
	if status := m.Check(); status.State != StateReady || !status.Checking {
		t.Fatalf("check while ready reported %+v", status)
	}
	expectReady("v1.3.0")

	// A newer download that fails keeps the earlier one ready and says why.
	latest.Store("v1.3.1")
	failNext.Store(true)
	m.Check()
	if status := expectReady("v1.3.0"); !strings.Contains(status.Message, "v1.3.1") {
		t.Fatalf("failed newer download reported as %q, want it to name v1.3.1", status.Message)
	}

	// Offline: the update stays ready and the check says it failed.
	latest.Store("")
	m.Check()
	if status := expectReady("v1.3.0"); status.Message == "" {
		t.Fatal("unreachable release server was not reported")
	}

	latest.Store("v1.3.1")
	failNext.Store(false)
	m.Check()
	expectReady("v1.3.1")

	if m.target != "/releases/v1.3.1/bin/codeberg" {
		t.Fatalf("restart would start %s", m.target)
	}
}

func TestRestartStaysAvailableWhileANewerReleaseDownloads(t *testing.T) {
	var latest atomic.Value
	latest.Store("v1.3.0")
	started := make(chan struct{})
	install := func(ctx context.Context, version string, _ func(float64)) (string, error) {
		if version == "v1.3.1" {
			close(started)
			<-ctx.Done()

			return "", ctx.Err()
		}

		return "/releases/" + version + "/bin/codeberg", nil
	}
	m := NewManager("v1.2.3", func(context.Context) string { return latest.Load().(string) }, install, "")

	m.Check()
	waitForState(t, m, StateReady)
	waitIdle(t, m)

	latest.Store("v1.3.1")
	m.Check()
	<-started

	if status := m.Status(); status.State != StateReady || status.Next != "v1.3.1" {
		t.Fatalf("status during newer download = %+v", status)
	}
	if err := m.RequestRestart(""); err != nil {
		t.Fatalf("restart refused during newer download: %v", err)
	}

	m.Close()
}

func waitIdle(t *testing.T, m *Manager) {
	t.Helper()

	deadline := time.Now().Add(2 * time.Second)
	for time.Now().Before(deadline) {
		m.mu.Lock()
		busy := m.busy
		m.mu.Unlock()

		if !busy {
			return
		}

		time.Sleep(5 * time.Millisecond)
	}

	t.Fatal("check did not finish")
}

func TestRestartStartsTheReleaseReadyWhenItWasRequested(t *testing.T) {
	var latest atomic.Value
	latest.Store("v1.3.0")
	started := make(chan struct{})
	finish := make(chan struct{})
	install := func(_ context.Context, version string, _ func(float64)) (string, error) {
		if version == "v1.3.1" {
			close(started)
			<-finish
		}

		return "/releases/" + version + "/bin/codeberg", nil
	}
	m := NewManager("v1.2.3", func(context.Context) string { return latest.Load().(string) }, install, "")
	defer m.Close()

	pruned := make(chan string, 4)
	m.prune = func(target string) {
		// Pruning can be slow; the update is shown as ready before it runs.
		if m.Status().State != StateReady {
			t.Error("pruning ran before the update was shown as ready")
		}

		pruned <- target
	}

	m.Check()
	waitForState(t, m, StateReady)
	waitIdle(t, m)

	select {
	case target := <-pruned:
		if target != "/releases/v1.3.0/bin/codeberg" {
			t.Fatalf("pruned for %s", target)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("the adopted release did not prune the others")
	}

	latest.Store("v1.3.1")
	m.Check()
	<-started

	if err := m.RequestRestart(""); err != nil {
		t.Fatal(err)
	}

	// The newer download finishes while the browser server is still stopping.
	close(finish)
	waitIdle(t, m)

	if m.Installed() != "v1.3.0" || m.target != "/releases/v1.3.0/bin/codeberg" {
		t.Fatalf("restart would start %s (%s), not the v1.3.0 the page announced", m.Installed(), m.target)
	}

	// The frozen-out release did not prune, so the release the restart
	// starts is still there.
	select {
	case target := <-pruned:
		t.Fatalf("the frozen-out release pruned for %s", target)
	default:
	}

	if status := m.Status(); status.Next != "" {
		t.Fatalf("status still says %s is downloading", status.Next)
	}
}

func TestRestartRefusesAVersionThePageDidNotShow(t *testing.T) {
	m := NewManager("v1.2.3", latestIs("v1.3.0"), func(_ context.Context, version string, _ func(float64)) (string, error) {
		return "/releases/" + version + "/bin/codeberg", nil
	}, "")
	defer m.Close()

	m.Check()
	waitForState(t, m, StateReady)

	if err := m.RequestRestart("v1.2.9"); !errors.Is(err, ErrChanged) {
		t.Fatalf("restart for a stale version = %v, want ErrChanged", err)
	}

	select {
	case <-m.Restarts():
		t.Fatal("a refused restart reached the launcher")
	default:
	}

	if err := m.RequestRestart("v1.3.0"); err != nil {
		t.Fatal(err)
	}
}

func TestSlowPruningDoesNotHoldUpChecks(t *testing.T) {
	install := func(_ context.Context, version string, _ func(float64)) (string, error) {
		return "/releases/" + version + "/bin/codeberg", nil
	}
	m := NewManager("v1.2.3", latestIs("v1.3.0"), install, "")

	removing := make(chan struct{})
	done := make(chan struct{})
	m.prune = func(string) {
		close(removing)
		<-done
	}

	m.Check()
	<-removing

	// The check has finished while old releases are still being removed.
	waitIdle(t, m)
	if m.Status().Checking {
		t.Fatal("a ready update still shows a check while pruning runs")
	}

	close(done)
	m.Close()
}
