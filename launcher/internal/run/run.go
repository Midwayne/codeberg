// Package run owns process lifecycle: it starts codeberg-d (which itself spawns
// and supervises the C cberg-index), waits for the daemon's /health to come up,
// then runs the browser-UI server (codeberg-web) in the foreground. When it
// exits — or the launcher is told to stop — it SIGTERMs the daemon, whose own
// shutdown tears the core down with it.
package run

import (
	"fmt"
	"os"
	"os/exec"
	"path/filepath"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/console"
	"codeberg.org/codeberg/launcher/internal/control"
	"codeberg.org/codeberg/launcher/internal/deps"
)

// Run boots the daemon, waits for health, runs the browser UI, and cleans up.
// Launcher status goes to term; the browser UI keeps writing to the terminal.
// It returns ErrRestart, with everything stopped, when the UI asks to restart.
func Run(c *config.Config, term *console.Terminal, updates Updates) error {
	absorbBrokenPipes()

	// root is where the binaries and agent live (a prebuilt dist or the source
	// checkout's build tree); it is also the working directory for both children.
	root, _ := c.ResolveRoot()
	artifacts := c.BackendArtifacts(root)

	node, err := checkRunnable(c, artifacts)
	if err != nil {
		return err
	}

	web, err := prepareWeb(c.WebRuntime, artifacts)
	if err != nil {
		return err
	}
	defer web.close()

	web.nodeBin = node
	fe := frontEnd{node: node, root: root, script: artifacts.WebScript, web: web}

	return runStack(c, term, updates, fe, artifacts.DaemonBin)
}

func runStack(c *config.Config, term *console.Terminal, updates Updates, fe frontEnd, daemonBin string) error {
	logs, err := openLogs(c.Home)
	if err != nil {
		return err
	}
	defer logs.Close()

	search, err := searchControl(c, logs.searxng)
	if err != nil {
		return fmt.Errorf("starting web search control: %w", err)
	}
	defer search.Close()

	if fe.web.standalone {
		fe.web.searchControl = control.Credentials{Address: search.URL, Token: search.Token}
		fe.web.updateControl = control.Credentials{Address: updates.URL, Token: updates.Token}
	}

	// Daemon output goes to its log; verbose runs mirror it during startup.
	progress := newStartupTee(logs.daemon, term, c.Verbose)
	daemon, err := startDaemon(daemonBin, fe.root, c, progress, fe.web)
	if err != nil {
		return err
	}

	daemonExited := watchExit(daemon)
	stop := stopper(daemon, search, daemonExited)
	defer stop()

	// Indexing and embedding happen while we wait.
	if err := awaitDaemon(c, term, progress, daemonExited); err != nil {
		return err
	}

	if fe.web.socket != "" || fe.web.standalone {
		fe.listenerExited = daemonExited
	}

	fe.worker, err = filepath.Abs(daemonBin)
	if err != nil {
		return err
	}

	return serveUntilStopped(c, term, fe, search, logs, updates, stop)
}

// checkRunnable verifies the built components exist, creates the index
// directory, and returns the Node binary that runs the agent.
func checkRunnable(c *config.Config, artifacts config.Artifacts) (node string, err error) {
	if _, err := os.Stat(artifacts.DaemonBin); err != nil {
		return "", fmt.Errorf("daemon binary missing (%s); run `codeberg build`", artifacts.DaemonBin)
	}

	if err := checkAgentScript(c.WebRuntime, artifacts); err != nil {
		return "", err
	}

	node, err = c.NodeBinary()
	if err != nil {
		return "", fmt.Errorf("node not found on PATH (the agent needs Node >=22)")
	}

	if err := deps.CheckNode(node); err != nil {
		return "", err
	}

	// The index directory must exist before the daemon opens it.
	return node, os.MkdirAll(filepath.Dir(c.IndexPath), 0o755)
}

func checkAgentScript(mode string, artifacts config.Artifacts) error {
	if canonical, _ := config.NormalizeWebRuntime(mode); canonical == "standalone" {
		if _, err := os.Stat(artifacts.ExecutionScript); err != nil {
			return fmt.Errorf("execution worker missing (%s); run `codeberg build` or set %s=node",
				artifacts.ExecutionScript, config.KeyWebRuntime)
		}

		return nil
	}

	if _, err := os.Stat(artifacts.WebScript); err != nil {
		return fmt.Errorf("web UI server missing (%s); run `codeberg build`", artifacts.WebScript)
	}

	return nil
}

// watchExit returns a channel that closes once the process has exited.
func watchExit(cmd *exec.Cmd) <-chan struct{} {
	exited := make(chan struct{})

	go func() {
		_ = cmd.Wait()
		close(exited)
	}()

	return exited
}

// announceReady prints the browser URL and opens it once the web server
// accepts connections — best effort, since it binds a moment after node starts.
func announceReady(term *console.Terminal, c *config.Config, open bool) {
	if c.Verbose {
		fmt.Fprintln(term)
	}

	fmt.Fprint(term, readyMessage(fmt.Sprintf("http://127.0.0.1:%s", c.WebPort)))

	// After an in-app restart the open page reconnects by itself.
	if open {
		go openBrowserWhenReady(c.WebPort)
	}
}
