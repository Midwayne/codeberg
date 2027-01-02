//go:build unix

package run

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"os"
	"os/signal"
	"path/filepath"
	"slices"
	"strings"
	"syscall"
	"testing"
	"time"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/console"
	"codeberg.org/codeberg/launcher/internal/control"
)

func TestStartDaemonStandalonePassesArgsPairedStdinAndIsolatedEnv(t *testing.T) {
	dir := t.TempDir()
	root := filepath.Join(dir, "root")
	if err := os.MkdirAll(root, 0o755); err != nil {
		t.Fatal(err)
	}

	argsFile := filepath.Join(dir, "args.txt")
	stdinFile := filepath.Join(dir, "stdin.json")
	envFile := filepath.Join(dir, "env.txt")
	fakeDaemon := filepath.Join(dir, "codeberg-d")

	script := `#!/bin/sh
printf '%s\n' "$@" > "$TEST_ARGS_FILE"
cat > "$TEST_STDIN_FILE"
env > "$TEST_ENV_FILE"
`
	if err := os.WriteFile(fakeDaemon, []byte(script), 0o700); err != nil {
		t.Fatal(err)
	}

	t.Setenv("TEST_ARGS_FILE", argsFile)
	t.Setenv("TEST_STDIN_FILE", stdinFile)
	t.Setenv("TEST_ENV_FILE", envFile)
	t.Setenv("CODEBERG_WEB_ROOT", "")
	_ = os.Unsetenv("CODEBERG_WEB_ROOT")

	// Inject stale control env vars to confirm isolation strips them.
	t.Setenv(searchControlURL, "http://127.0.0.1:9991")
	t.Setenv(searchControlToken, "stale-search-token")
	t.Setenv(updateControlURL, "http://127.0.0.1:9992")
	t.Setenv(updateControlToken, "stale-update-token")

	searchToken := strings.Repeat("ab", 32)
	updateToken := strings.Repeat("cd", 32)
	webUIDir := filepath.Join(root, "web-ui", "dist")

	c := &config.Config{
		Home:        filepath.Join(dir, "home"),
		HTTPPort:    "48080",
		DaemonURL:   "http://127.0.0.1:48080",
		WebPort:     "48088",
		Model:       "anthropic:claude-haiku-4-5",
		WebUse:      true,
		LearningUse: true,
		McpUse:      true,
		Passthrough: map[string]string{"ANTHROPIC_API_KEY": "sk-test-123"},
	}

	artifacts := config.Artifacts{
		DaemonBin: fakeDaemon,
		WebUIDir:  webUIDir,
	}

	web := webRuntime{
		searchControl: control.Credentials{Address: "http://127.0.0.1:43105", Token: searchToken},
		updateControl: control.Credentials{Address: "http://127.0.0.1:43106", Token: updateToken},
	}

	cmd, err := startDaemon(artifacts, root, c, io.Discard, web)
	if err != nil {
		t.Fatalf("startDaemon failed: %v", err)
	}

	if err := cmd.Wait(); err != nil {
		t.Fatalf("fake daemon exited with error: %v", err)
	}

	rawArgs, err := os.ReadFile(argsFile)
	if err != nil {
		t.Fatal(err)
	}

	gotArgs := strings.Split(strings.TrimSpace(string(rawArgs)), "\n")
	wantArgs := []string{"--web-standalone-v1", "48088", "--paired-controls-v1"}
	if !slices.Equal(gotArgs, wantArgs) {
		t.Fatalf("daemon args = %q; want %q", gotArgs, wantArgs)
	}

	rawStdin, err := os.ReadFile(stdinFile)
	if err != nil {
		t.Fatal(err)
	}

	var pair map[string]struct {
		Version int    `json:"version"`
		Port    uint16 `json:"port"`
		Token   string `json:"token"`
	}
	if err := json.Unmarshal(rawStdin, &pair); err != nil {
		t.Fatalf("invalid paired control JSON: %v (%q)", err, string(rawStdin))
	}

	if pair["search"].Version != 1 || pair["search"].Port != 43105 || pair["search"].Token != searchToken {
		t.Fatalf("unexpected search handoff: %+v", pair["search"])
	}

	if pair["update"].Version != 1 || pair["update"].Port != 43106 || pair["update"].Token != updateToken {
		t.Fatalf("unexpected update handoff: %+v", pair["update"])
	}

	envMap := parseEnvFile(t, envFile)
	wantEnv := map[string]string{
		"CODEBERG_WEB_ROOT":   webUIDir,
		"CODEBERG_DAEMON_URL": "http://127.0.0.1:48080",
		"CODEBERG_MODEL":      "anthropic:claude-haiku-4-5",
		"ANTHROPIC_API_KEY":   "sk-test-123",
	}

	for key, want := range wantEnv {
		if got := envMap[key]; got != want {
			t.Fatalf("daemon env %s = %q; want %q", key, got, want)
		}
	}

	for _, forbidden := range []string{
		searchControlURL,
		searchControlToken,
		updateControlURL,
		updateControlToken,
		"CODEBERG_NODE_BIN",
		"CODEBERG_EXECUTION_SCRIPT",
		"CODEBERG_EXECUTION_IDLE_MS",
		"CODEBERG_AGENT_WORKER",
	} {
		if val, present := envMap[forbidden]; present {
			t.Fatalf("retired or control key %s leaked into standalone daemon env: %q", forbidden, val)
		}
	}
}

func TestStartDaemonStandaloneHonorsExplicitWebRootAndRejectsInvalidControlPair(t *testing.T) {
	dir := t.TempDir()
	envFile := filepath.Join(dir, "env.txt")
	fakeDaemon := filepath.Join(dir, "codeberg-d")
	if err := os.WriteFile(fakeDaemon, []byte("#!/bin/sh\nenv > \"$TEST_ENV_FILE\"\n"), 0o700); err != nil {
		t.Fatal(err)
	}

	t.Setenv("TEST_ENV_FILE", envFile)
	t.Setenv("CODEBERG_WEB_ROOT", "/custom/web/root")

	c := &config.Config{Home: dir, HTTPPort: "48080", WebPort: "48088"}
	artifacts := config.Artifacts{
		DaemonBin: fakeDaemon,
		WebUIDir:  filepath.Join(dir, "web-ui", "dist"),
	}

	cmd, err := startDaemon(artifacts, dir, c, io.Discard, webRuntime{})
	if err != nil {
		t.Fatalf("startDaemon failed: %v", err)
	}

	if err := cmd.Wait(); err != nil {
		t.Fatal(err)
	}

	envMap := parseEnvFile(t, envFile)
	if got := envMap["CODEBERG_WEB_ROOT"]; got != "/custom/web/root" {
		t.Fatalf("explicit CODEBERG_WEB_ROOT was overwritten: got %q", got)
	}

	secretToken := strings.Repeat("ef", 32)
	web := webRuntime{
		searchControl: control.Credentials{Address: "http://127.0.0.1:43105", Token: secretToken},
		updateControl: control.Credentials{Address: "http://127.0.0.1:43105", Token: strings.Repeat("12", 32)},
	}

	if _, err := startDaemon(artifacts, dir, c, io.Discard, web); err == nil {
		t.Fatal("invalid control pair should fail before spawning daemon")
	} else if strings.Contains(err.Error(), secretToken) {
		t.Fatal("control handoff error leaked secret token")
	}
}

func TestStandaloneWatchTerminationStopsOnSIGINT(t *testing.T) {
	t.Cleanup(func() { signal.Reset(syscall.SIGINT, syscall.SIGTERM, syscall.SIGHUP) })

	shutdown, stops := withTermination()
	end := watchTermination(shutdown)
	defer end(false)

	if err := syscall.Kill(os.Getpid(), syscall.SIGINT); err != nil {
		t.Fatal(err)
	}

	select {
	case <-stops.terminate:
	case <-time.After(2 * time.Second):
		t.Fatal("standalone mode did not trigger graceful shutdown on SIGINT")
	}
}

func TestServeUntilStoppedInStandaloneStopsDaemonOnRestart(t *testing.T) {
	t.Cleanup(func() { signal.Reset(syscall.SIGINT, syscall.SIGTERM, syscall.SIGHUP) })

	var out bytes.Buffer
	term := console.New(&out, false)
	c := &config.Config{WebPort: "48088"}

	daemonExited := make(chan struct{})
	stopped := false
	stop := func() {
		stopped = true
		close(daemonExited)
	}

	restart := make(chan struct{})
	done := make(chan error, 1)
	go func() {
		done <- serveUntilStopped(c, term, daemonExited, Updates{Restart: restart, Restarted: true}, stop)
	}()

	time.Sleep(50 * time.Millisecond)
	close(restart)

	select {
	case err := <-done:
		if !errors.Is(err, ErrRestart) {
			t.Fatalf("serveUntilStopped = %v; want ErrRestart", err)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("serveUntilStopped did not finish on restart")
	}

	// Clean up pendingRestart state held by serveUntilStopped.
	_ = ProceedWithRestart()

	if !stopped {
		t.Fatal("serveUntilStopped did not call daemon stop()")
	}
}

func TestServeUntilStoppedInStandaloneHandlesSIGINTReturningNil(t *testing.T) {
	t.Cleanup(func() { signal.Reset(syscall.SIGINT, syscall.SIGTERM, syscall.SIGHUP) })

	var out bytes.Buffer
	term := console.New(&out, false)
	c := &config.Config{WebPort: "48088"}

	daemonExited := make(chan struct{})
	stopped := false
	stop := func() {
		stopped = true
		close(daemonExited)
	}

	done := make(chan error, 1)
	go func() {
		done <- serveUntilStopped(c, term, daemonExited, Updates{Restarted: true}, stop)
	}()

	time.Sleep(50 * time.Millisecond)
	if err := syscall.Kill(os.Getpid(), syscall.SIGINT); err != nil {
		t.Fatal(err)
	}

	select {
	case err := <-done:
		if err != nil {
			t.Fatalf("serveUntilStopped on SIGINT = %v; want nil", err)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("serveUntilStopped did not exit on SIGINT")
	}

	if !stopped {
		t.Fatal("SIGINT in standalone mode did not trigger daemon stop()")
	}
}

func parseEnvFile(t *testing.T, path string) map[string]string {
	t.Helper()

	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}

	out := map[string]string{}
	for _, line := range strings.Split(string(data), "\n") {
		if k, v, ok := strings.Cut(line, "="); ok {
			out[k] = v
		}
	}

	return out
}
