package deps

import (
	"os"
	"path/filepath"
	"runtime"
	"testing"
)

// fakeInterpreter writes a script masquerading as python3: `-m pip --version`
// exits 0 when pipWorks, nonzero otherwise. Uses .cmd on Windows so the test
// passes without a POSIX shell.
func fakeInterpreter(t *testing.T, dir string, pipWorks bool) string {
	t.Helper()

	if runtime.GOOS == "windows" {
		exit := "0"
		if !pipWorks {
			exit = "1"
		}

		path := filepath.Join(dir, "python3.cmd")
		script := "@echo off\r\nif \"%1\"==\"-m\" if \"%2\"==\"pip\" exit /b " + exit + "\r\nexit /b 0\r\n"
		if err := os.WriteFile(path, []byte(script), 0o755); err != nil {
			t.Fatal(err)
		}

		return path
	}

	path := filepath.Join(dir, "python3")
	exit := "0"
	if !pipWorks {
		exit = "1"
	}

	script := "#!/bin/sh\n" +
		"if [ \"$1\" = \"-m\" ] && [ \"$2\" = \"pip\" ]; then exit " + exit + "; fi\n" +
		"exit 0\n"
	if err := os.WriteFile(path, []byte(script), 0o755); err != nil {
		t.Fatal(err)
	}

	return path
}

func TestHasPip(t *testing.T) {
	if !hasPip(fakeInterpreter(t, t.TempDir(), true)) {
		t.Fatal("expected hasPip to detect a working pip")
	}

	if hasPip(fakeInterpreter(t, t.TempDir(), false)) {
		t.Fatal("expected hasPip to detect a broken/missing pip")
	}
}

func TestPythonBinFindsOnPath(t *testing.T) {
	dir := t.TempDir()
	path := fakeInterpreter(t, dir, true)
	t.Setenv("PATH", dir)

	got, ok := pythonBin()
	if !ok || got != path {
		t.Fatalf("pythonBin() = %q, %v; want %q, true", got, ok, path)
	}
}

func TestPythonBinMissing(t *testing.T) {
	t.Setenv("PATH", t.TempDir())

	if _, ok := pythonBin(); ok {
		t.Fatal("expected no python found on an empty PATH")
	}
}
