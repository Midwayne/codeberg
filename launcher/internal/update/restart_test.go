//go:build unix

package update

import (
	"os"
	"os/exec"
	"testing"
)

func TestExecKeepsArgumentsAndMarksTheRestart(t *testing.T) {
	if os.Getenv("CODEBERG_EXEC_HELPER") == "1" {
		m := &Manager{target: "/bin/sh"}
		err := m.Exec([]string{"-c", `printf '%s|%s' "$` + RestartedEnv + `" "$1"`, "sh", "--root"})

		// Exec returns only when it fails.
		t.Fatal(err)
	}

	cmd := exec.Command(os.Args[0], "-test.run=^TestExecKeepsArgumentsAndMarksTheRestart$")
	cmd.Env = append(os.Environ(), "CODEBERG_EXEC_HELPER=1", RestartedEnv+"=stale")

	output, err := cmd.Output()
	if err != nil {
		t.Fatalf("helper failed: %v %s", err, output)
	}

	if string(output) != "1|--root" {
		t.Fatalf("restarted launcher saw %q, want the marker and the original arguments", output)
	}
}

func TestExecRefusesWithoutAnInstalledUpdate(t *testing.T) {
	if err := (&Manager{}).Exec(nil); err != ErrNotReady {
		t.Fatalf("Exec without an installed release = %v, want ErrNotReady", err)
	}
}
