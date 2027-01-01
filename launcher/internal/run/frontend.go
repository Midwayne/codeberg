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

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/console"
	"codeberg.org/codeberg/launcher/internal/searxng"
)

// frontEnd names the Node process that serves the browser UI.
type frontEnd struct {
	node   string
	root   string
	script string
	worker string
	web    webRuntime
	flags  []string

	// Closed if the daemon serving the public web port exits. Nil in Node mode.
	listenerExited <-chan struct{}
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
func frontEndEnv(c *config.Config, search *searxng.ControlServer, updates Updates, worker string) map[string]string {
	env := c.AgentEnv()

	// Use the binary already selected by the launcher. Never take an
	// executable path from a project's environment overrides.
	if os.Getenv("CODEBERG_AGENT_WORKER") == "off" {
		worker = ""
	}
	env["CODEBERG_AGENT_WORKER"] = worker

	// Resource monitoring attributes this launcher's managed process tree only.
	env["CODEBERG_RESOURCE_ROOT_PID"] = strconv.Itoa(os.Getpid())
	env[searchControlURL] = search.URL
	env[searchControlToken] = search.Token
	env[updateControlURL] = updates.URL
	env[updateControlToken] = updates.Token

	// Under nohup the server must keep ignoring the terminal's hangup too.
	if signal.Ignored(syscall.SIGHUP) {
		env["CODEBERG_HANGUP_IGNORED"] = "1"
	}

	return env
}

// serveBrowser announces the URL (opening it unless a restart left the page
// open) and runs the browser UI until it exits or a restart is requested.
func serveBrowser(c *config.Config, term *console.Terminal, fe frontEnd, search *searxng.ControlServer,
	logs *sessionLogs, updates Updates, stops stopRequests) error {
	if fe.web.standalone {
		return serveStandalone(c, term, fe, updates, stops)
	}

	fe.flags = fe.web.localFlags(c)
	ready := func() { announceReady(term, c, !updates.Restarted) }
	if fe.web.socket == "" {
		ready()
	} else {
		done := make(chan struct{})
		defer close(done)

		go fe.web.whenReady(done, ready)
	}

	return runFrontEnd(fe, frontEndEnv(c, search, updates, fe.worker), logs, updates.Restart, stops)
}

// runFrontEnd runs the browser UI in the foreground on this terminal, copying
// its output to the web log. A restart request stops it gracefully and
// returns ErrRestart; a shutdown stops it the same way.
func runFrontEnd(fe frontEnd, env map[string]string, logs *sessionLogs, restart <-chan struct{}, stops stopRequests) error {
	cmd := exec.Command(fe.node, fe.script)
	if fe.web.socket != "" {
		cmd.Args = append(cmd.Args, socketFlag, fe.web.socket)
		cmd.Args = append(cmd.Args, fe.flags...)
	}

	cmd.Dir = fe.root
	cmd.Env = mergeEnv(os.Environ(), env)

	cmd.Stdin = os.Stdin
	cmd.Stdout = io.MultiWriter(bestEffort{os.Stdout}, logs.web)
	cmd.Stderr = io.MultiWriter(bestEffort{os.Stderr}, logs.web)

	// Output is copied through pipes, which a process the server left behind
	// can hold open. Wait returns this long after the server itself exits.
	cmd.WaitDelay = outputGrace

	if err := cmd.Start(); err != nil {
		return err
	}

	return superviseFrontEnd(cmd, restart, stops, fe.listenerExited)
}

// frontEndResult maps the browser UI's exit to the launcher's: being ended by
// a signal (Ctrl-C) is a normal exit; other failures are surfaced.
func frontEndResult(err error) error {
	if err == nil || errors.Is(err, ErrRestart) || errors.Is(err, errStandaloneExited) {
		return err
	}

	// A process the server left behind held its output open past WaitDelay;
	// the server itself exited cleanly.
	if errors.Is(err, exec.ErrWaitDelay) {
		return nil
	}

	// The server exits 129, 130, or 143 after handling SIGHUP, SIGINT, or
	// SIGTERM itself.
	if exit, ok := err.(*exec.ExitError); ok {
		if status, ok := exit.Sys().(syscall.WaitStatus); ok && status.Signaled() {
			return nil
		}

		if code := exit.ExitCode(); code == 129 || code == 130 || code == 143 {
			return nil
		}
	}

	return fmt.Errorf("browser chat UI exited: %w", err)
}
