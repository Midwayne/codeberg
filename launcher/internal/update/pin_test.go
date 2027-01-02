package update

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"testing"
)

func TestARolledBackVersionIsUpdatedByHand(t *testing.T) {
	installer := &Installer{Releases: t.TempDir()}
	pin := filepath.Join(installer.Releases, pinName)

	if install, note := updatesFor(installer); install == nil || note != "" {
		t.Fatal("an unpinned installation does not update itself")
	}

	if err := os.WriteFile(pin, []byte("v2.0.1\n"), 0o644); err != nil {
		t.Fatal(err)
	}

	install, note := updatesFor(installer)
	if install != nil || note != pinnedNote("v2.0.1") {
		t.Fatalf("a pinned v2.0.1 would update itself (note %q)", note)
	}

	m := NewManager("v2.0.1", latestIs("v2.1.0"), install, installerCommand)
	m.note = note
	defer m.Close()

	m.Check()
	if status := waitForState(t, m, StateAvailable); status.Message != note {
		t.Fatalf("a newer release does not say why it is not installed: %+v", status)
	}
}

func TestAPinWithdrawsTheUpdateWaitingForARestart(t *testing.T) {
	// The user rolls back to v1.2.3 after v1.3.0 is ready.
	install := func(_ context.Context, version string, _ func(float64)) (string, error) {
		if version == "v1.4.0" {
			return "", pinnedError{"v1.2.3"}
		}

		return "/releases/" + version + "/bin/codeberg", nil
	}

	latest := "v1.3.0"
	m := NewManager("v1.2.3", func(context.Context) string { return latest }, install, installerCommand)
	defer m.Close()

	m.Check()
	waitForState(t, m, StateReady)
	waitIdle(t, m)

	latest = "v1.4.0"
	m.Check()
	status := waitForState(t, m, StateAvailable)

	if status.Automatic || status.Message != pinnedNote("v1.2.3") {
		t.Fatalf("a pin does not explain why the update waits: %+v", status)
	}
	if err := m.RequestRestart(""); !errors.Is(err, ErrNotReady) {
		t.Fatalf("Restart would undo the rollback: %v", err)
	}
}
