package run

import (
	"os"
	"path/filepath"
	"testing"
)

func TestOpenLogAppendsWithoutTruncating(t *testing.T) {
	home := t.TempDir()
	for _, text := range []string{"first\n", "second\n"} {
		f, err := openLog(home, "daemon.log")
		if err != nil {
			t.Fatal(err)
		}
		if _, err := f.WriteString(text); err != nil {
			t.Fatal(err)
		}
		if err := f.Close(); err != nil {
			t.Fatal(err)
		}
	}
	data, err := os.ReadFile(filepath.Join(home, "logs", "daemon.log"))
	if err != nil || string(data) != "first\nsecond\n" {
		t.Fatalf("log = %q, err = %v", data, err)
	}
}

func TestOpenLogsOmitsUnusedWebLog(t *testing.T) {
	home := t.TempDir()

	logs, err := openLogs(home)
	if err != nil {
		t.Fatal(err)
	}
	logs.Close()

	for _, name := range []string{"daemon.log", "searxng.log"} {
		if _, err := os.Stat(filepath.Join(home, "logs", name)); err != nil {
			t.Fatalf("expected %s to exist: %v", name, err)
		}
	}

	if _, err := os.Stat(filepath.Join(home, "logs", "web.log")); !os.IsNotExist(err) {
		t.Fatalf("web.log should not be created, stat err = %v", err)
	}
}
