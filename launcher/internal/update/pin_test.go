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

func TestAPinWrittenWhileRunningStopsUpdatesAndRestarts(t *testing.T) {
	installer := installFixture(t, "v1.1.0", releaseArchive(t, ""), "")
	before := linkTarget(t, installer.Link)

	pin := filepath.Join(installer.Releases, pinName)
	if err := os.WriteFile(pin, []byte("v1.0.0\n"), 0o644); err != nil {
		t.Fatal(err)
	}

	// Nothing is downloaded while pinned (a download would panic), and
	// neither a download nor a reused release moves the command.
	client := installer.Client
	installer.Client = nil
	if _, err := installer.Install(context.Background(), "v1.1.0", func(float64) {}); asPinned(err) != "v1.0.0" {
		t.Fatalf("Install while pinned = %v", err)
	}
	installer.Client = client
	payload := filepath.Join(t.TempDir(), "payload")
	if err := unpackForTest(payload, releaseArchive(t, "")); err != nil {
		t.Fatal(err)
	}
	if _, err := installer.place(context.Background(), payload, filepath.Join(installer.Releases, "v1.1.0-x")); asPinned(err) == "" {
		t.Fatalf("placing a release while pinned = %v", err)
	}
	if after := linkTarget(t, installer.Link); after != before {
		t.Fatalf("the command moved to %s despite the pin", after)
	}

	// A restart asked for before the pin starts the pinned version instead.
	ready := filepath.Join(installer.Releases, "v1.1.0-ready", "bin", "codeberg")
	if path, name := execPaths(ready, installer.Link); path != installer.Link || name != installer.Link {
		t.Fatalf("restart would run %s", path)
	}
	if err := os.Remove(pin); err != nil {
		t.Fatal(err)
	}
	if path, _ := execPaths(ready, installer.Link); path != ready {
		t.Fatalf("an unpinned restart would run %s", path)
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
