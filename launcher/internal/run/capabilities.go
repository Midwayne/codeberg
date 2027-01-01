package run

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"time"

	"codeberg.org/codeberg/launcher/internal/config"
)

type agentManifest struct {
	Socket          int    `json:"socket"`
	Projects        int    `json:"projects"`
	Catalog         int    `json:"catalog"`
	Writer          int    `json:"writer"`
	Execution       int    `json:"execution"`
	SHA256          string `json:"sha256"`
	ExecutionSHA256 string `json:"executionSha256"`
}

type daemonManifest struct {
	Socket     int `json:"web_socket"`
	Standalone int `json:"web_standalone"`
	Projects   int `json:"web_projects"`
	EmptySetup int `json:"web_empty_setup"`
	Catalog    int `json:"web_catalog"`
	Writer     int `json:"web_model_writer"`
}

// WebRuntimeStatus summarizes standalone-mode readiness for diagnostics.
type WebRuntimeStatus struct {
	DaemonPresent    bool
	DaemonStandalone bool
	ExecutionPresent bool
	ExecutionValid   bool
}

// ProbeWebRuntime inspects codeberg-d capabilities and the execution worker
// bundle without modifying disk state or binding any port.
func ProbeWebRuntime(artifacts config.Artifacts) WebRuntimeStatus {
	var status WebRuntimeStatus

	if artifacts.DaemonBin != "" {
		if _, err := os.Stat(artifacts.DaemonBin); err == nil {
			status.DaemonPresent = true
			if caps, ok := probeDaemon(artifacts.DaemonBin); ok && caps.Standalone == 1 {
				status.DaemonStandalone = true
			}
		}
	}

	if artifacts.ExecutionScript != "" {
		if _, err := os.Stat(artifacts.ExecutionScript); err == nil {
			status.ExecutionPresent = true
			if _, ok := executionCapabilities(artifacts.ExecutionScript); ok {
				status.ExecutionValid = true
			}
		}
	}

	return status
}

func agentCapabilities(script string) (agentManifest, bool) {
	data, err := os.ReadFile(filepath.Join(filepath.Dir(script), "web.protocol.json"))
	if err != nil {
		return agentManifest{}, false
	}

	var manifest agentManifest
	if json.Unmarshal(data, &manifest) != nil || manifest.Socket != 1 {
		return agentManifest{}, false
	}

	bundle, err := os.ReadFile(script)
	return manifest, err == nil && fmt.Sprintf("%x", sha256.Sum256(bundle)) == manifest.SHA256
}

func executionCapabilities(script string) (agentManifest, bool) {
	if script == "" {
		return agentManifest{}, false
	}

	data, err := os.ReadFile(filepath.Join(filepath.Dir(script), "web.protocol.json"))
	if err != nil {
		return agentManifest{}, false
	}

	var manifest agentManifest
	if json.Unmarshal(data, &manifest) != nil || manifest.Execution != 1 || manifest.ExecutionSHA256 == "" {
		return agentManifest{}, false
	}

	bundle, err := os.ReadFile(script)
	if err != nil {
		return agentManifest{}, false
	}

	return manifest, fmt.Sprintf("%x", sha256.Sum256(bundle)) == manifest.ExecutionSHA256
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

	return caps, ok && (caps.Socket == 1 || caps.Standalone == 1)
}
