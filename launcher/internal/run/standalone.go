package run

import (
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"

	"codeberg.org/codeberg/launcher/internal/config"
	"codeberg.org/codeberg/launcher/internal/console"
	"codeberg.org/codeberg/launcher/internal/control"
)

const standaloneFlag = "--web-standalone-v1"
const pairedControlsFlag = "--paired-controls-v1"

var errStandaloneExited = errors.New(
	"standalone daemon web server stopped unexpectedly. Restart Codeberg or set CODEBERG_WEB_RUNTIME=node",
)

func prepareStandalone(artifacts config.Artifacts) (webRuntime, error) {
	daemon, ok := daemonCapabilities(artifacts.DaemonBin)
	if !ok || daemon.Standalone != 1 {
		return webRuntime{}, fmt.Errorf(
			"standalone web mode requires a daemon with web_standalone support. Update Codeberg or set %s=node",
			config.KeyWebRuntime,
		)
	}

	if _, ok := executionCapabilities(artifacts.ExecutionScript); !ok {
		return webRuntime{}, fmt.Errorf(
			"standalone web mode requires a matching agent execution bundle (%s). Update Codeberg or set %s=node",
			artifacts.ExecutionScript, config.KeyWebRuntime,
		)
	}

	return webRuntime{
		standalone:      true,
		executionScript: artifacts.ExecutionScript,
	}, nil
}

func hasPairedControls(web webRuntime) bool {
	return web.searchControl.Address != "" || web.searchControl.Token != "" ||
		web.updateControl.Address != "" || web.updateControl.Token != ""
}

func configureStandaloneDaemon(cmd *exec.Cmd, root string, c *config.Config, web webRuntime) (map[string]string, error) {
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
	if web.nodeBin != "" {
		env["CODEBERG_NODE_BIN"] = web.nodeBin
	}

	if web.executionScript != "" {
		env["CODEBERG_EXECUTION_SCRIPT"] = web.executionScript
	}

	// An explicitly empty root requests the embedded fallback.
	if _, supplied := os.LookupEnv("CODEBERG_WEB_ROOT"); !supplied {
		env["CODEBERG_WEB_ROOT"] = filepath.Join(root, "agent", "web-ui", "dist")
	}

	return env, nil
}

// serveStandalone announces the browser URL and waits in the foreground while
// codeberg-d serves the web port directly without an eager Node server.
func serveStandalone(c *config.Config, term *console.Terminal, fe frontEnd, updates Updates, stops stopRequests) error {
	announceReady(term, c, !updates.Restarted)

	return superviseStandalone(fe.listenerExited, updates.Restart, stops)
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
