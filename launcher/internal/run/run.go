// Package run owns process lifecycle: it starts codeberg-d in standalone web
// mode, waits for /health to come up, announces the browser URL, and stops the
// daemon cleanly when the session ends.
package run

import (
	"fmt"
	"os"
	"os/exec"
	"path/filepath"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/console"
	"codeberg.org/codeberg/launcher/internal/control"
)

// Run boots the standalone daemon, waits for health, announces the browser UI,
// and cleans up. It returns ErrRestart, with everything stopped, when the UI
// asks to restart.
func Run(c *config.Config, term *console.Terminal, updates Updates) error {
	absorbBrokenPipes()

	// root is where the built artifacts live (a prebuilt dist or the source
	// checkout); it is also the working directory for codeberg-d.
	root, _ := c.ResolveRoot()
	artifacts := c.BackendArtifacts(root)

	if err := checkRunnable(c, artifacts); err != nil {
		return err
	}

	web, err := prepareStandalone(artifacts)
	if err != nil {
		return err
	}

	return runStack(c, term, updates, root, artifacts, web)
}

func runStack(c *config.Config, term *console.Terminal, updates Updates, root string, artifacts config.Artifacts, web webRuntime) error {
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

	web.searchControl = control.Credentials{Address: search.URL, Token: search.Token}
	web.updateControl = control.Credentials{Address: updates.URL, Token: updates.Token}

	// Daemon output goes to its log; verbose runs mirror it during startup.
	progress := newStartupTee(logs.daemon, term, c.Verbose)
	daemon, err := startDaemon(artifacts, root, c, progress, web)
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

	return serveUntilStopped(c, term, daemonExited, updates, stop)
}

// checkRunnable verifies the daemon binary exists and creates the index directory.
func checkRunnable(c *config.Config, artifacts config.Artifacts) error {
	if _, err := os.Stat(artifacts.DaemonBin); err != nil {
		return fmt.Errorf("daemon binary missing (%s); run `codeberg build`", artifacts.DaemonBin)
	}

	// The index directory must exist before the daemon opens it.
	return os.MkdirAll(filepath.Dir(c.IndexPath), 0o755)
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
// accepts connections.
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
