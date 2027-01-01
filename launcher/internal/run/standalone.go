package run

import (
	"errors"
	"fmt"
	"os"
	"os/exec"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/console"
	"codeberg.org/codeberg/launcher/internal/control"
)

const standaloneFlag = "--web-standalone-v1"
const pairedControlsFlag = "--paired-controls-v1"

var errStandaloneExited = errors.New(
	"standalone daemon web server stopped unexpectedly; restart Codeberg",
)

func prepareStandalone(artifacts config.Artifacts) (webRuntime, error) {
	if _, ok := daemonCapabilities(artifacts.DaemonBin); !ok {
		return webRuntime{}, errors.New(
			"standalone web mode requires a daemon with web_standalone support; update or rebuild Codeberg",
		)
	}

	return webRuntime{}, nil
}

func hasPairedControls(web webRuntime) bool {
	return web.searchControl.Address != "" || web.searchControl.Token != "" ||
		web.updateControl.Address != "" || web.updateControl.Token != ""
}

func configureStandaloneDaemon(cmd *exec.Cmd, artifacts config.Artifacts, c *config.Config, web webRuntime) (map[string]string, error) {
	cmd.Args = append(cmd.Args, standaloneFlag, c.WebPort)

	if hasPairedControls(web) {
		input, err := control.PairInput(web.searchControl, web.updateControl)
		if err != nil {
			return nil, fmt.Errorf("preparing paired control handoff: %w", err)
		}

		cmd.Args = append(cmd.Args, pairedControlsFlag)
		cmd.Stdin = input
	}

	env := c.StandaloneDaemonEnv()

	// An explicitly empty root requests the embedded fallback.
	if _, supplied := os.LookupEnv("CODEBERG_WEB_ROOT"); !supplied {
		env["CODEBERG_WEB_ROOT"] = artifacts.WebUIDir
	}

	return env, nil
}

// serveStandalone announces the browser URL and waits in the foreground while
// codeberg-d serves the web port directly.
func serveStandalone(c *config.Config, term *console.Terminal, daemonExited <-chan struct{}, updates Updates, stops stopRequests) error {
	announceReady(term, c, !updates.Restarted)

	return superviseStandalone(daemonExited, updates.Restart, stops)
}

func superviseStandalone(daemonExited <-chan struct{}, restart <-chan struct{}, stops stopRequests) error {
	if requested(stops.terminate) {
		return nil
	}

	select {
	case <-stops.terminate:
		return nil
	case <-restart:
		if requested(stops.terminate) {
			return nil
		}

		return ErrRestart
	case <-daemonExited:
		if requested(stops.terminate) {
			return nil
		}

		return errStandaloneExited
	}
}
