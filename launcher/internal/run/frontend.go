package run

import (
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"os/signal"
	"strconv"
	"syscall"
	"time"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/console"
	"codeberg.org/codeberg/launcher/internal/searxng"
)

// frontEnd names the Node process that serves the browser UI.
type frontEnd struct {
	node   string
	root   string
	script string
}

// ErrRestart reports that the browser UI asked to restart into an update.
var ErrRestart = errors.New("restart requested")

// Updates is the launcher's in-app update service: the control bridge the
// browser server talks to, and a channel that closes when a restart is asked.
// Restarted marks a run started by such a restart; its page is already open.
type Updates struct {
	URL       string
	Token     string
	Restart   <-chan struct{}
	Restarted bool
}

// frontEndEnv is the agent environment plus the launcher-owned settings the
// browser UI needs to reach this run's search and update controls and its
// process tree.
func frontEndEnv(c *config.Config, search *searxng.ControlServer, updates Updates) map[string]string {
	env := c.AgentEnv()

	// Resource monitoring attributes this launcher's managed process tree only.
	env["CODEBERG_RESOURCE_ROOT_PID"] = strconv.Itoa(os.Getpid())
	env["CODEBERG_SEARCH_CONTROL_URL"] = search.URL
	env["CODEBERG_SEARCH_CONTROL_TOKEN"] = search.Token
	env["CODEBERG_UPDATE_CONTROL_URL"] = updates.URL
	env["CODEBERG_UPDATE_CONTROL_TOKEN"] = updates.Token

	return env
}

// serveBrowser announces the URL (opening it unless a restart left the page
// open) and runs the browser UI until it exits or a restart is requested.
func serveBrowser(c *config.Config, term *console.Terminal, fe frontEnd, search *searxng.ControlServer,
	logs *sessionLogs, updates Updates) error {
	announceReady(term, c, !updates.Restarted)

	return runFrontEnd(fe, frontEndEnv(c, search, updates), logs, updates.Restart)
}

// runFrontEnd runs the browser UI in the foreground on this terminal, copying
// its output to the web log. A restart request stops it gracefully and
// returns ErrRestart.
func runFrontEnd(fe frontEnd, env map[string]string, logs *sessionLogs, restart <-chan struct{}) error {
	cmd := exec.Command(fe.node, fe.script)
	cmd.Dir = fe.root
	cmd.Env = mergeEnv(os.Environ(), env)

	cmd.Stdin = os.Stdin
	cmd.Stdout = io.MultiWriter(os.Stdout, logs.web)
	cmd.Stderr = io.MultiWriter(os.Stderr, logs.web)

	if err := cmd.Start(); err != nil {
		return err
	}

	exited := make(chan error, 1)
	go func() { exited <- cmd.Wait() }()

	select {
	case err := <-exited:
		return err
	case <-restart:
		stopFrontEnd(cmd, exited)

		return ErrRestart
	}
}

// stopFrontEnd lets the browser server finish saving, then kills it if it
// overstays.
func stopFrontEnd(cmd *exec.Cmd, exited <-chan error) {
	_ = cmd.Process.Signal(syscall.SIGTERM)

	select {
	case <-exited:
	case <-time.After(15 * time.Second):
		_ = cmd.Process.Kill()
		<-exited
	}
}

// stopOnSIGTERM runs stop when the launcher receives SIGTERM. SIGINT is
// consumed and left to the foreground child. The returned function ends the
// subscription.
func stopOnSIGTERM(stop func()) (cancel func()) {
	signals := make(chan os.Signal, 1)
	signal.Notify(signals, syscall.SIGINT, syscall.SIGTERM)

	go func() {
		for s := range signals {
			if s == syscall.SIGTERM {
				stop()
				return
			}
		}
	}()

	return func() { signal.Stop(signals) }
}

// frontEndResult maps the browser UI's exit to the launcher's: being ended by
// a signal (Ctrl-C) is a normal exit; other failures are surfaced.
func frontEndResult(err error) error {
	if err == nil || errors.Is(err, ErrRestart) {
		return err
	}

	if exit, ok := err.(*exec.ExitError); ok {
		if status, ok := exit.Sys().(syscall.WaitStatus); ok && status.Signaled() {
			return nil
		}
	}

	return fmt.Errorf("browser chat UI exited: %w", err)
}
