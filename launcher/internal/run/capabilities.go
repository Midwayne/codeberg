package run

import (
	"context"
	"encoding/json"
	"os"
	"os/exec"
	"time"

	"codeberg.org/codeberg/launcher/internal/config"
)

type daemonManifest struct {
	Standalone int `json:"web_standalone"`
}

// WebRuntimeStatus summarizes standalone-mode readiness for diagnostics.
type WebRuntimeStatus struct {
	DaemonPresent    bool
	DaemonStandalone bool
}

// ProbeWebRuntime inspects codeberg-d capabilities without modifying disk
// state or binding any port.
func ProbeWebRuntime(artifacts config.Artifacts) WebRuntimeStatus {
	var status WebRuntimeStatus

	if artifacts.DaemonBin == "" {
		return status
	}

	if _, err := os.Stat(artifacts.DaemonBin); err != nil {
		return status
	}

	status.DaemonPresent = true
	if caps, ok := probeDaemon(artifacts.DaemonBin); ok && caps.Standalone == 1 {
		status.DaemonStandalone = true
	}

	return status
}

func probeDaemon(daemon string) (daemonManifest, bool) {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	probe := exec.CommandContext(ctx, daemon, "--capabilities")
	probe.Env = mergeEnv(probe.Environ(), nil)
	probe.WaitDelay = time.Second
	data, err := probe.Output()

	var caps daemonManifest
	if err != nil || json.Unmarshal(data, &caps) != nil {
		return daemonManifest{}, false
	}

	return caps, true
}

func daemonCapabilities(daemon string) (daemonManifest, bool) {
	caps, ok := probeDaemon(daemon)

	return caps, ok && caps.Standalone == 1
}
