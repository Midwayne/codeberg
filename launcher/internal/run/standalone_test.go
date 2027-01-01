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
	nodePath := filepath.Join(dir, "node")
	execScript := filepath.Join(root, "agent", "dist", "execution.js")

	c := &config.Config{
		Home:            filepath.Join(dir, "home"),
		HTTPPort:        "48080",
		DaemonURL:       "http://127.0.0.1:48080",
		WebPort:         "48088",
		Model:           "anthropic:claude-haiku-4-5",
		ExecutionIdleMS: "1500",
		WebUse:          true,
		LearningUse:     true,
		McpUse:          true,
		Passthrough:     map[string]string{"ANTHROPIC_API_KEY": "sk-test-123"},
	}

	web := webRuntime{
		standalone:      true,
		nodeBin:         nodePath,
		executionScript: execScript,
		searchControl:   control.Credentials{Address: "http://127.0.0.1:43105", Token: searchToken},
		updateControl:   control.Credentials{Address: "http://127.0.0.1:43106", Token: updateToken},
	}

	cmd, err := startDaemon(fakeDaemon, root, c, io.Discard, web)
	if err != nil {
		t.Fatalf("startDaemon failed: %v", err)
	}

	if err := cmd.Wait(); err != nil {
		t.Fatalf("fake daemon exited with error: %v", err)
	}

	// Verify exact standalone args.
	rawArgs, err := os.ReadFile(argsFile)
	if err != nil {
		t.Fatal(err)
	}

	gotArgs := strings.Split(strings.TrimSpace(string(rawArgs)), "\n")
	wantArgs := []string{"--web-standalone-v1", "48088", "--paired-controls-v1"}
	if !slices.Equal(gotArgs, wantArgs) {
		t.Fatalf("daemon args = %q; want %q", gotArgs, wantArgs)
	}

	// Verify paired control JSON over stdin matches backend/src/control_input.rs contract.
	rawStdin, err := os.ReadFile(stdinFile)
	if err != nil {
		t.Fatal(err)
	}

	if len(rawStdin) == 0 || len(rawStdin) > 256 {
		t.Fatalf("unexpected stdin handoff size: %d bytes", len(rawStdin))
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

	// Verify standalone env keys and isolation of control URLs/tokens.
	envMap := parseEnvFile(t, envFile)
	wantEnv := map[string]string{
		"CODEBERG_NODE_BIN":          nodePath,
		"CODEBERG_EXECUTION_SCRIPT":  execScript,
		"CODEBERG_WEB_ROOT":          filepath.Join(root, "agent", "web-ui", "dist"),
		"CODEBERG_EXECUTION_IDLE_MS": "1500",
		"CODEBERG_DAEMON_URL":        "http://127.0.0.1:48080",
		"CODEBERG_MODEL":             "anthropic:claude-haiku-4-5",
		"ANTHROPIC_API_KEY":          "sk-test-123",
	}

	for key, want := range wantEnv {
		if got := envMap[key]; got != want {
			t.Fatalf("daemon env %s = %q; want %q", key, got, want)
		}
	}

	for _, forbidden := range []string{searchControlURL, searchControlToken, updateControlURL, updateControlToken} {
		if val, present := envMap[forbidden]; present {
			t.Fatalf("control key %s leaked into standalone daemon env: %q", forbidden, val)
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
	web := webRuntime{
		standalone:      true,
		nodeBin:         "/usr/bin/node",
		executionScript: filepath.Join(dir, "execution.js"),
	}

	cmd, err := startDaemon(fakeDaemon, dir, c, io.Discard, web)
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

	// Shared port between search and update controls must fail before spawning.
	secretToken := strings.Repeat("ef", 32)
	web.searchControl = control.Credentials{Address: "http://127.0.0.1:43105", Token: secretToken}
	web.updateControl = control.Credentials{Address: "http://127.0.0.1:43105", Token: strings.Repeat("12", 32)}

	if _, err := startDaemon(fakeDaemon, dir, c, io.Discard, web); err == nil {
		t.Fatal("invalid control pair should fail before spawning daemon")
	} else if strings.Contains(err.Error(), secretToken) {
		t.Fatal("control handoff error leaked secret token")
	}
}

func TestStandaloneSupervisionSpawnsZeroNodeAndHandlesStopsAndRestart(t *testing.T) {
	dir := t.TempDir()
	nodeCalled := filepath.Join(dir, "node-was-called")
	trapNode := filepath.Join(dir, "node")
	if err := os.WriteFile(trapNode, []byte("#!/bin/sh\ntouch "+nodeCalled+"\nexit 99\n"), 0o700); err != nil {
		t.Fatal(err)
	}

	var out bytes.Buffer
	term := console.New(&out, false)
	c := &config.Config{WebPort: "48088"}

	t.Run("clean termination via stops.terminate", func(t *testing.T) {
		daemonExited := make(chan struct{})
		shutdown, stops := withTermination()
		fe := frontEnd{
			node:           trapNode,
			script:         filepath.Join(dir, "web.js"),
			web:            webRuntime{standalone: true},
			listenerExited: daemonExited,
		}

		done := make(chan error, 1)
		go func() {
			done <- serveBrowser(c, term, fe, nil, nil, Updates{Restarted: true}, stops)
		}()

		time.Sleep(50 * time.Millisecond)
		shutdown()

		select {
		case err := <-done:
			if err != nil {
				t.Fatalf("serveBrowser standalone stop = %v; want nil", err)
			}
		case <-time.After(3 * time.Second):
			t.Fatal("standalone supervision did not stop on terminate")
		}

		if _, err := os.Stat(nodeCalled); !os.IsNotExist(err) {
			t.Fatal("standalone mode must never spawn node web.js")
		}

		if !strings.Contains(out.String(), "http://127.0.0.1:48088") {
			t.Fatalf("expected ready URL in terminal output, got %q", out.String())
		}
	})

	t.Run("restart returns ErrRestart unless termination raced", func(t *testing.T) {
		daemonExited := make(chan struct{})
		restart := make(chan struct{})
		_, stops := withTermination()

		done := make(chan error, 1)
		go func() {
			done <- superviseStandalone(daemonExited, restart, stops)
		}()

		close(restart)
		select {
		case err := <-done:
			if !errors.Is(err, ErrRestart) || !errors.Is(frontEndResult(err), ErrRestart) {
				t.Fatalf("superviseStandalone restart = %v; want ErrRestart", err)
			}
		case <-time.After(3 * time.Second):
			t.Fatal("standalone supervision did not return on restart")
		}

		// When termination already raced with restart, stay stopped (nil).
		shutdown, racedStops := withTermination()
		shutdown()
		if err := superviseStandalone(daemonExited, restart, racedStops); err != nil {
			t.Fatalf("raced restart returned %v; want nil", err)
		}
	})

	t.Run("unexpected daemon exit returns actionable error", func(t *testing.T) {
		daemonExited := make(chan struct{})
		_, stops := withTermination()
		close(daemonExited)

		err := superviseStandalone(daemonExited, nil, stops)
		if err == nil {
			t.Fatal("expected error when standalone daemon exits unexpectedly")
		}

		finalErr := frontEndResult(err)
		if finalErr == nil || !strings.Contains(finalErr.Error(), "CODEBERG_WEB_RUNTIME=node") {
			t.Fatalf("unexpected daemon exit error = %v; want rollback hint", finalErr)
		}
	})
}

func TestStandaloneWatchTerminationStopsOnSIGINT(t *testing.T) {
	t.Cleanup(func() { signal.Reset(syscall.SIGINT, syscall.SIGTERM, syscall.SIGHUP) })

	shutdown, stops := withTermination()
	end := watchTermination(shutdown, true)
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

func TestServeUntilStoppedInStandaloneStopsDaemonCleanlyWithoutNode(t *testing.T) {
	dir := t.TempDir()
	nodeCalled := filepath.Join(dir, "node-was-called")
	trapNode := filepath.Join(dir, "node")
	if err := os.WriteFile(trapNode, []byte("#!/bin/sh\ntouch "+nodeCalled+"\nexit 99\n"), 0o700); err != nil {
		t.Fatal(err)
	}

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
	fe := frontEnd{
		node:           trapNode,
		script:         filepath.Join(dir, "web.js"),
		web:            webRuntime{standalone: true},
		listenerExited: daemonExited,
	}

	done := make(chan error, 1)
	go func() {
		done <- serveUntilStopped(c, term, fe, nil, nil, Updates{Restart: restart, Restarted: true}, stop)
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

	if _, err := os.Stat(nodeCalled); !os.IsNotExist(err) {
		t.Fatal("standalone serveUntilStopped must not spawn Node")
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

	fe := frontEnd{
		web:            webRuntime{standalone: true},
		listenerExited: daemonExited,
	}

	done := make(chan error, 1)
	go func() {
		done <- serveUntilStopped(c, term, fe, nil, nil, Updates{Restarted: true}, stop)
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

func TestProbeWebRuntimeAndCheckAgentScript(t *testing.T) {
	dir := t.TempDir()
	artifacts := config.Artifacts{
		DaemonBin:       filepath.Join(dir, "codeberg-d"),
		WebScript:       filepath.Join(dir, "web.js"),
		ExecutionScript: filepath.Join(dir, "execution.js"),
	}

	status := ProbeWebRuntime(artifacts)
	if status.DaemonPresent || status.DaemonStandalone || status.ExecutionPresent || status.ExecutionValid {
		t.Fatalf("empty dir status = %+v; want all false", status)
	}

	if err := checkAgentScript("standalone", artifacts); err == nil {
		t.Fatal("standalone mode must fail when execution.js is missing")
	}

	if err := os.WriteFile(artifacts.ExecutionScript, []byte("exec"), 0o700); err != nil {
		t.Fatal(err)
	}

	// Standalone mode does not require web.js when execution.js exists.
	if err := checkAgentScript("standalone", artifacts); err != nil {
		t.Fatalf("standalone checkAgentScript failed with execution.js present: %v", err)
	}

	if err := checkAgentScript("node", artifacts); err == nil {
		t.Fatal("node mode must require web.js")
	}

	if err := os.WriteFile(artifacts.DaemonBin, []byte("#!/bin/sh\necho '{\"web_standalone\":1}'"), 0o700); err != nil {
		t.Fatal(err)
	}

	status = ProbeWebRuntime(artifacts)
	if !status.DaemonPresent || !status.DaemonStandalone || !status.ExecutionPresent || status.ExecutionValid {
		t.Fatalf("partial status = %+v; want daemon standalone + execution present/invalid", status)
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
