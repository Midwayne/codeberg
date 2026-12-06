package run

import (
	"errors"
	"io"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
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
	go func() {
		result <- runFrontEnd(frontEnd{node: "sh", script: script}, nil, logs, restart, stopRequests{})
	}()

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

func TestRestartDoesNotWaitForAProcessHoldingTheServerOutput(t *testing.T) {
	logs, err := openLogs(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer logs.Close()

	// The stand-in server starts a worker that inherits its output and
	// outlives it.
	pidFile := filepath.Join(t.TempDir(), "worker.pid")
	script := filepath.Join(t.TempDir(), "server.sh")
	body := "sleep 60 &\necho $! > " + pidFile + "\ntrap 'exit 143' TERM\nwhile :; do sleep 0.05; done\n"
	if err := os.WriteFile(script, []byte(body), 0o755); err != nil {
		t.Fatal(err)
	}

	restart := make(chan struct{})
	result := make(chan error, 1)
	go func() {
		result <- runFrontEnd(frontEnd{node: "sh", script: script}, nil, logs, restart, stopRequests{})
	}()

	worker := waitForPid(t, pidFile)
	t.Cleanup(func() { _ = syscall.Kill(worker, syscall.SIGKILL) })
	close(restart)

	select {
	case err := <-result:
		if !errors.Is(err, ErrRestart) {
			t.Fatalf("runFrontEnd = %v, want ErrRestart", err)
		}
	case <-time.After(10 * time.Second):
		t.Fatal("restart waited for the worker holding the output open")
	}
}

func TestShutdownStopsTheBrowserServerGracefully(t *testing.T) {
	logs, err := openLogs(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer logs.Close()

	marker := filepath.Join(t.TempDir(), "stopped")
	script := filepath.Join(t.TempDir(), "server.sh")
	body := "trap 'touch " + marker + "; exit 143' TERM\nwhile :; do sleep 0.05; done\n"
	if err := os.WriteFile(script, []byte(body), 0o755); err != nil {
		t.Fatal(err)
	}

	shutdown, stops := withTermination()
	result := make(chan error, 1)
	go func() { result <- runFrontEnd(frontEnd{node: "sh", script: script}, nil, logs, nil, stops) }()

	time.Sleep(100 * time.Millisecond)
	shutdown()

	select {
	case err := <-result:
		if frontEndResult(err) != nil {
			t.Fatalf("graceful shutdown reported %v", frontEndResult(err))
		}
	case <-time.After(5 * time.Second):
		t.Fatal("browser server kept running after shutdown")
	}

	if _, err := os.Stat(marker); err != nil {
		t.Fatal("shutdown did not stop the browser server gracefully")
	}
}

func TestFrontEndResultTreatsItsOwnSignalExitsAsNormal(t *testing.T) {
	for _, code := range []string{"129", "130", "143"} {
		err := exec.Command("sh", "-c", "exit "+code).Run()
		if frontEndResult(err) != nil {
			t.Fatalf("exit %s reported as a failure", code)
		}
	}

	if frontEndResult(exec.ErrWaitDelay) != nil {
		t.Fatal("output held open after a clean exit reported as a failure")
	}

	if frontEndResult(exec.Command("sh", "-c", "exit 1").Run()) == nil {
		t.Fatal("a real failure was hidden")
	}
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

	t.Fatal("worker did not start")

	return 0
}

func TestTerminationSignalsLeaveOutAnIgnoredSIGHUP(t *testing.T) {
	signal.Ignore(syscall.SIGHUP)
	t.Cleanup(func() { signal.Reset(syscall.SIGHUP) })

	for _, s := range terminationSignals() {
		if s == syscall.SIGHUP {
			t.Fatal("an ignored SIGHUP would shut Codeberg down")
		}
	}
}

func TestRepeatedShutdownStopsAStuckBrowserServerAtOnce(t *testing.T) {
	logs, err := openLogs(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer logs.Close()

	// The stand-in server ignores SIGTERM, as a server stuck saving would.
	script := filepath.Join(t.TempDir(), "server.sh")
	if err := os.WriteFile(script, []byte("trap '' TERM\nwhile :; do sleep 0.05; done\n"), 0o755); err != nil {
		t.Fatal(err)
	}

	shutdown, stops := withTermination()
	result := make(chan error, 1)
	go func() { result <- runFrontEnd(frontEnd{node: "sh", script: script}, nil, logs, nil, stops) }()

	time.Sleep(100 * time.Millisecond)
	shutdown()
	time.Sleep(100 * time.Millisecond)
	shutdown()

	select {
	case <-result:
	case <-time.After(5 * time.Second):
		t.Fatal("a second shutdown request did not stop the browser server")
	}
}

func TestQuittingDuringARestartStopsInsteadOfRestarting(t *testing.T) {
	logs, err := openLogs(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer logs.Close()

	// The stand-in server ignores SIGTERM, so the restart waits on it.
	script := filepath.Join(t.TempDir(), "server.sh")
	if err := os.WriteFile(script, []byte("trap '' TERM\nwhile :; do sleep 0.05; done\n"), 0o755); err != nil {
		t.Fatal(err)
	}

	restart := make(chan struct{})
	shutdown, stops := withTermination()
	result := make(chan error, 1)
	go func() { result <- runFrontEnd(frontEnd{node: "sh", script: script}, nil, logs, restart, stops) }()

	time.Sleep(100 * time.Millisecond)
	close(restart)
	time.Sleep(100 * time.Millisecond)
	shutdown()
	shutdown()

	select {
	case err := <-result:
		if errors.Is(err, ErrRestart) {
			t.Fatal("the launcher would start the new release after being asked to quit")
		}
	case <-time.After(5 * time.Second):
		t.Fatal("quitting did not cut the restart's wait short")
	}
}

func TestTeardownAfterAShutdownIgnoresFurtherShutdownSignals(t *testing.T) {
	t.Cleanup(func() { signal.Reset(syscall.SIGTERM, syscall.SIGHUP) })

	stopOnTermination(func() {})(false)
	if signal.Ignored(syscall.SIGTERM) {
		t.Fatal("a restart would hand an ignored SIGTERM to the new release")
	}

	stopOnTermination(func() {})(true)
	if !signal.Ignored(syscall.SIGHUP) || !signal.Ignored(syscall.SIGTERM) {
		t.Fatal("a second SIGHUP could kill the launcher before its cleanup ends")
	}
}

func TestQuittingWhileTheDaemonStopsCancelsTheRestart(t *testing.T) {
	shutdown, stops := withTermination()

	if _, restarting := settle(ErrRestart, stops); !restarting {
		t.Fatal("a requested restart was dropped")
	}

	shutdown()

	err, restarting := settle(ErrRestart, stops)
	if restarting || err != nil {
		t.Fatalf("settle = %v, %v; want a plain stop after the quit", err, restarting)
	}
}

func TestBrokenOutputPipeDoesNotKillTheLauncher(t *testing.T) {
	if os.Getenv("CODEBERG_BROKEN_PIPE_HELPER") == "1" {
		absorbBrokenPipes()

		// The reader is gone; writes fail instead of killing the process.
		for range 100 {
			if _, err := os.Stdout.Write([]byte("output\n")); err != nil {
				os.Exit(0)
			}
			time.Sleep(10 * time.Millisecond)
		}
		os.Exit(3)
	}

	reader, writer, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	_ = reader.Close()

	helper := exec.Command(os.Args[0], "-test.run=^TestBrokenOutputPipeDoesNotKillTheLauncher$")
	helper.Env = append(os.Environ(), "CODEBERG_BROKEN_PIPE_HELPER=1")
	helper.Stdout = writer
	if err := helper.Start(); err != nil {
		t.Fatal(err)
	}
	_ = writer.Close()

	if err := helper.Wait(); err != nil {
		t.Fatalf("the launcher died on a broken output pipe: %v", err)
	}
}

func TestServerOutputReachesTheLogAfterTheTerminalCloses(t *testing.T) {
	closed, _, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	_ = closed.Close()

	var log strings.Builder
	out := io.MultiWriter(bestEffort{closed}, &log)

	if _, err := out.Write([]byte("saving\n")); err != nil || log.String() != "saving\n" {
		t.Fatalf("write = %v, log = %q", err, log.String())
	}
}

func TestQuittingWhileARestartFinishesStopsInsteadOfStarting(t *testing.T) {
	var ignored []bool
	end := func(ignore bool) { ignored = append(ignored, ignore) }

	_, stops := withTermination()
	holdForRestart(end, stops)
	if !ProceedWithRestart() {
		t.Fatal("a restart nobody interrupted did not go ahead")
	}

	shutdown, stops := withTermination()
	holdForRestart(end, stops)
	shutdown()
	if ProceedWithRestart() {
		t.Fatal("the new release would start after the user asked to quit")
	}

	// The release that starts must not inherit ignored signals.
	if len(ignored) != 2 || ignored[0] || ignored[1] {
		t.Fatalf("restart ended the subscription with ignore = %v", ignored)
	}
}
