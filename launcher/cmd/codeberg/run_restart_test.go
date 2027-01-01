package main

import (
	"errors"
	"io"
	"testing"

	"codeberg.org/codeberg/launcher/internal/console"
	"codeberg.org/codeberg/launcher/internal/control"
	"codeberg.org/codeberg/launcher/internal/update"
)

func TestRestartIntoReleasesHomeLockBeforeExec(t *testing.T) {
	home := t.TempDir()

	closeHome, err := lockHome(home)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(closeHome)

	if _, err := lockRuntimeHome(home); !errors.Is(err, errHomeLocked) {
		t.Fatalf("expected active home lock before restart, got %v", err)
	}

	updates := update.ForInstall("v1.0.0", false)
	bridge, err := control.Listen(updates.Handler())
	if err != nil {
		t.Fatal(err)
	}
	defer bridge.Close()

	term := console.New(io.Discard, false)
	execErr := errors.New("stubbed exec")

	origExec := restartExec
	t.Cleanup(func() { restartExec = origExec })

	execCalled := false
	restartExec = func(_ *update.Manager, gotArgs []string) error {
		execCalled = true

		if len(gotArgs) != 1 || gotArgs[0] != "--verbose" {
			t.Fatalf("unexpected restart args: %v", gotArgs)
		}

		// A replacement launcher process (especially on Windows) must be able
		// to acquire the home lock as soon as Exec begins.
		reacquired, lockErr := lockRuntimeHome(home)
		if lockErr != nil {
			t.Fatalf("home lock was still held during restart exec: %v", lockErr)
		}
		_ = reacquired.Close()

		return execErr
	}

	err = restartInto(updates, bridge, term, closeHome, []string{"--verbose"})
	if !execCalled {
		t.Fatal("expected restartExec to be invoked")
	}

	if !errors.Is(err, execErr) {
		t.Fatalf("restartInto error = %v; want wrapped %v", err, execErr)
	}

	// Deferred cleanup must remain safe after explicit release before restart.
	closeHome()
}
