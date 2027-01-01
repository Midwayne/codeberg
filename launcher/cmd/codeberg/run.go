package main

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sync"
	"time"

	"codeberg.org/codeberg/launcher/internal/bootstrap"
	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/console"
	"codeberg.org/codeberg/launcher/internal/control"
	"codeberg.org/codeberg/launcher/internal/registry"
	"codeberg.org/codeberg/launcher/internal/run"
	"codeberg.org/codeberg/launcher/internal/update"
)

func cmdRun(args []string) error {
	o, err := parseShared("run", args)
	if err != nil {
		return err
	}

	c, err := config.Load(*o)
	if err != nil {
		return err
	}

	closeHome, err := lockHome(c.Home)
	if err != nil {
		return err
	}
	defer closeHome()

	term := console.New(os.Stderr, console.Interactive(os.Stderr) && !c.Verbose)
	fmt.Fprintf(term, "Codeberg %s\n\n", version)
	writeStarterFiles(c)

	if err := selectEmbedding(c, o); err != nil {
		return err
	}
	if err := c.ValidateForRun(); err != nil {
		return err
	}

	updates, bridge, err := startUpdates(c, term)
	if err != nil {
		return err
	}
	defer updates.Close()
	defer bridge.Close()

	if err := resolveRoots(c); err != nil {
		return err
	}
	if err := bootstrap.Ensure(c, false); err != nil {
		return err
	}

	err = run.Run(c, term, run.Updates{URL: bridge.URL, Token: bridge.Token,
		Restart: updates.Restarts(), Restarted: consumeRestartMarker()})
	if errors.Is(err, run.ErrRestart) {
		return restartInto(updates, bridge, term, closeHome, args)
	}

	return err
}

// updateInterval is how often a long-running session looks for a release.
const updateInterval = 6 * time.Hour

// restartExec is replaced in tests to verify restart ordering without execing.
var restartExec = func(updates *update.Manager, args []string) error {
	return updates.Exec(args)
}

// lockHome acquires the exclusive runtime home lock and returns an idempotent
// closer safe to invoke explicitly before an update restart and again via defer.
func lockHome(dir string) (func(), error) {
	home, err := lockRuntimeHome(dir)
	if err != nil {
		return nil, err
	}

	var once sync.Once

	return func() {
		once.Do(func() { _ = home.Close() })
	}, nil
}

// consumeRestartMarker reports whether an in-app restart started this
// launcher, and clears the marker so the processes it starts do not inherit it.
func consumeRestartMarker() bool {
	restarted := os.Getenv(update.RestartedEnv) == "1"
	_ = os.Unsetenv(update.RestartedEnv)

	return restarted
}

// startUpdates checks for releases in the background, downloading them when
// this installation can update itself, and serves that state to the browser.
func startUpdates(c *config.Config, term *console.Terminal) (*update.Manager, *control.Server, error) {
	_, prebuilt := c.ResolveRoot()

	updates := update.ForInstall(version, prebuilt)
	updates.OnChange(update.Notices(term))

	bridge, err := control.Listen(updates.Handler())
	if err != nil {
		updates.Close()

		return nil, nil, fmt.Errorf("starting update control: %w", err)
	}

	updates.Every(updateInterval)

	return updates, bridge, nil
}

// restartInto replaces this launcher with the updated release. Everything
// this run started has already stopped. The version is read after Close, so
// the message names the release Exec starts.
func restartInto(
	updates *update.Manager,
	bridge *control.Server,
	term *console.Terminal,
	releaseHome func(),
	args []string,
) error {
	bridge.Close()
	updates.Close()

	// Asked to quit while this run was stopping: stay stopped.
	if !run.ProceedWithRestart() {
		return nil
	}

	// Release the runtime home lock before spawning or execing the replacement
	// so Windows (where execReplace spawns a child process) can acquire
	// `<home>/.home.lock` without deadlocking against the parent launcher.
	if releaseHome != nil {
		releaseHome()
	}

	installed := updates.Installed()
	fmt.Fprintf(term, "\n› restarting into Codeberg %s…\n\n", installed)

	return fmt.Errorf("restart into %s failed: %w (run codeberg again)", installed, restartExec(updates, args))
}

// writeStarterFiles creates template config files on first run so there is an
// obvious place to edit.
func writeStarterFiles(c *config.Config) {
	if created, _ := config.InitFile(c.ConfigPath); created {
		fmt.Fprintf(os.Stderr, "› wrote a starter config at %s\n", c.ConfigPath)
	}

	if created, _ := config.InitMcpFile(mcpConfigPath(c)); created {
		fmt.Fprintf(os.Stderr, "› wrote a starter MCP config at %s\n", mcpConfigPath(c))
	}
}

func mcpConfigPath(c *config.Config) string {
	return filepath.Join(c.Home, "mcp.json")
}

// resolveRoots fills c.Roots with the directories given by --root. Without
// one, projects come from the browser catalog instead.
func resolveRoots(c *config.Config) error {
	if c.Root == "" {
		return nil
	}

	roots, err := registry.Resolve(config.RootPaths(c.Root))
	if err != nil {
		return err
	}

	c.Roots = roots
	return nil
}
