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
	node     string
	root     string
	script   string
	worker   string
	web      webRuntime
	projects bool
	catalog  bool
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
	env["CODEBERG_SEARCH_CONTROL_URL"] = search.URL
	env["CODEBERG_SEARCH_CONTROL_TOKEN"] = search.Token
	env["CODEBERG_UPDATE_CONTROL_URL"] = updates.URL
	env["CODEBERG_UPDATE_CONTROL_TOKEN"] = updates.Token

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
	fe.projects = fe.web.localProjects(c)
	fe.catalog = fe.web.localCatalog(c)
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
		if fe.projects {
			cmd.Args = append(cmd.Args, projectsFlag)
		}
		if fe.catalog {
			cmd.Args = append(cmd.Args, catalogFlag)
		}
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

	return superviseFrontEnd(cmd, restart, stops)
}

// stopOnTermination runs stop each time the launcher receives SIGTERM, or
// SIGHUP because its terminal closed, so deferred cleanup still runs. SIGINT is
// consumed and left to the foreground child. The returned end stops listening;
// with ignore, the rest of a shutdown's teardown ignores those signals, such as
// the second SIGHUP a closing terminal often sends. A restart passes false, so
// the release it starts inherits the default dispositions.
func stopOnTermination(stop func()) (end func(ignore bool)) {
	handled := terminationSignals()
	signals := make(chan os.Signal, 1)
	signal.Notify(signals, append([]os.Signal{syscall.SIGINT}, handled...)...)

	done := make(chan struct{})
	go func() {
		for {
			select {
			case s := <-signals:
				// Ctrl-C stays with the browser server. A repeated SIGTERM
				// or SIGHUP stops the browser server at once, but the
				// launcher still tears down the daemon.
				if s != syscall.SIGINT {
					stop()
				}
			case <-done:
				return
			}
		}
	}()

	return func(ignore bool) {
		// Ignoring first leaves no moment with the default action.
		if ignore {
			signal.Ignore(handled...)
		}

		signal.Stop(signals)
		close(done)
	}
}

// terminationSignals are the signals that shut Codeberg down. SIGHUP is left
// out when it is already ignored, as under nohup, so Codeberg keeps running
// after the terminal closes.
func terminationSignals() []os.Signal {
	if signal.Ignored(syscall.SIGHUP) {
		return []os.Signal{syscall.SIGTERM}
	}

	return []os.Signal{syscall.SIGTERM, syscall.SIGHUP}
}

// frontEndResult maps the browser UI's exit to the launcher's: being ended by
// a signal (Ctrl-C) is a normal exit; other failures are surfaced.
func frontEndResult(err error) error {
	if err == nil || errors.Is(err, ErrRestart) {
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
