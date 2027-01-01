package run

import (
	"errors"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"
)

func TestBrowserOpenerIsReapedAfterExit(t *testing.T) {
	bin := t.TempDir()
	record := filepath.Join(bin, "pid")
	script := "#!/bin/sh\nprintf '%s' \"$$\" > \"$OPENER_PID\"\nexit 1\n"

	if err := os.WriteFile(filepath.Join(bin, "xdg-open"), []byte(script), 0700); err != nil {
		t.Fatal(err)
	}

	t.Setenv("PATH", bin)
	t.Setenv("OPENER_PID", record)
	openBrowser("http://127.0.0.1:48088")

	pid := waitForPid(t, record)
	deadline := time.Now().Add(2 * time.Second)

	for time.Now().Before(deadline) {
		if errors.Is(syscall.Kill(pid, 0), syscall.ESRCH) {
			return
		}

		time.Sleep(10 * time.Millisecond)
	}

	t.Fatalf("exited browser opener %d was not reaped", pid)
}

func waitForPid(t *testing.T, path string) int {
	t.Helper()

	deadline := time.Now().Add(2 * time.Second)
	for time.Now().Before(deadline) {
		data, _ := os.ReadFile(path)
		if pid, err := strconv.Atoi(strings.TrimSpace(string(data))); err == nil {
			return pid
		}

		time.Sleep(10 * time.Millisecond)
	}

	t.Fatal("browser opener did not start")

	return 0
}
