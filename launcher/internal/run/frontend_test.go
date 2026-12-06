package run

import (
	"errors"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestRestartRequestStopsTheBrowserServer(t *testing.T) {
	logs, err := openLogs(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer logs.Close()

	// The stand-in server records SIGTERM, as the real one saves and exits on it.
	marker := filepath.Join(t.TempDir(), "stopped")
	script := filepath.Join(t.TempDir(), "server.sh")
	body := "trap 'touch " + marker + "; exit 143' TERM\nwhile :; do sleep 0.05; done\n"
	if err := os.WriteFile(script, []byte(body), 0o755); err != nil {
		t.Fatal(err)
	}

	restart := make(chan struct{})
	result := make(chan error, 1)
	go func() { result <- runFrontEnd(frontEnd{node: "sh", script: script}, nil, logs, restart) }()

	time.Sleep(100 * time.Millisecond)
	close(restart)

	select {
	case err := <-result:
		if !errors.Is(err, ErrRestart) || !errors.Is(frontEndResult(err), ErrRestart) {
			t.Fatalf("runFrontEnd = %v, want ErrRestart", err)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("browser server did not stop")
	}

	if _, err := os.Stat(marker); err != nil {
		t.Fatal("browser server was not asked to stop gracefully")
	}
}
