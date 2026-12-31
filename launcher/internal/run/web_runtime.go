package run

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"time"

	"codeberg.org/codeberg/launcher/internal/config"
)

const socketFlag = "--web-socket-v1"
const projectsFlag = "--local-projects-v1"
const catalogFlag = "--model-catalog-v1"
const writerFlag = "--model-writer-v1"
const emptySetupFlag = "--empty-setup-v1"

type webRuntime struct {
	socket   string
	projects bool
	setup    bool
	catalog  bool
	writer   bool
}

// Never answer project reads from the local registry if the agent has
// been configured to use another project service.
func (w webRuntime) localProjects(c *config.Config) bool {
	return w.projects && c.DaemonURL == "http://127.0.0.1:"+c.HTTPPort
}

// Only the agent can resolve a configured default and its credentials.
func (w webRuntime) emptySetup(c *config.Config) bool {
	return w.setup && w.localProjects(c) && c.Model == ""
}

func (w webRuntime) localCatalog(c *config.Config) bool {
	return w.catalog && w.localProjects(c)
}

// Check both executables before either can take a port or open project data.
// An older Node bundle would ignore the extra argument and bind the web port.
func prepareWeb(mode string, artifacts config.Artifacts) (webRuntime, error) {
	var runtime webRuntime

	switch mode {
	case "", "node":
		return webRuntime{}, nil
	case "rust":
		agent, ok := agentCapabilities(artifacts.WebScript)
		if !ok {
			return webRuntime{}, fmt.Errorf("Rust web mode needs a matching agent. Update it or set %s=node", config.KeyWebRuntime)
		}

		daemon, ok := daemonCapabilities(artifacts.DaemonBin)
		if !ok {
			return webRuntime{}, fmt.Errorf("Rust web mode needs a matching daemon and agent. Update both or set %s=node", config.KeyWebRuntime)
		}

		runtime = negotiateWeb(agent, daemon)

	default:
		return webRuntime{}, fmt.Errorf("set %s to node or rust", config.KeyWebRuntime)
	}

	dir, err := os.MkdirTemp("", "cb-")
	if err != nil {
		return webRuntime{}, fmt.Errorf("creating private web directory: %w", err)
	}

	socket := filepath.Join(dir, "web.sock")
	if !filepath.IsAbs(socket) || len(socket) > 103 {
		_ = os.Remove(dir)
		return webRuntime{}, fmt.Errorf("set TMPDIR to a shorter absolute path or set %s=node", config.KeyWebRuntime)
	}

	runtime.socket = socket
	return runtime, nil
}

func negotiateWeb(agent agentManifest, daemon daemonManifest) webRuntime {
	return webRuntime{
		projects: agent.Projects == 1 && daemon.Projects == 1,
		setup:    daemon.EmptySetup == 1,
		catalog:  agent.Catalog == 1 && daemon.Catalog == 1,
		writer:   agent.Writer == 1 && daemon.Writer == 1,
	}
}

// Use the same ordered protocol flags for both children. Once negotiated,
// neither child can independently revert to a different settings writer.
func (w webRuntime) localFlags(c *config.Config) []string {
	if !w.localProjects(c) {
		return nil
	}

	flags := []string{projectsFlag}
	if !w.localCatalog(c) {
		return flags
	}

	flags = append(flags, catalogFlag)
	if w.writer {
		flags = append(flags, writerFlag)
	}

	return flags
}

type agentManifest struct {
	Socket   int
	Projects int
	Catalog  int
	Writer   int
	SHA256   string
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

type daemonManifest struct {
	Socket     int `json:"web_socket"`
	Projects   int `json:"web_projects"`
	EmptySetup int `json:"web_empty_setup"`
	Catalog    int `json:"web_catalog"`
	Writer     int `json:"web_model_writer"`
}

func daemonCapabilities(daemon string) (daemonManifest, bool) {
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

	return caps, caps.Socket == 1
}

func (w webRuntime) close() {
	if w.socket != "" {
		_ = os.Remove(w.socket)
		dir := filepath.Dir(w.socket)
		_ = os.Remove(filepath.Join(dir, "models-v1.json"))
		_ = os.Remove(filepath.Join(dir, "m.sock"))
		_ = os.Remove(dir)
	}
}

// Rust reserves the browser port before Node starts. Wait until the private
// listener can accept a request before announcing the browser URL.
func (w webRuntime) whenReady(done <-chan struct{}, ready func()) {
	ticker := time.NewTicker(50 * time.Millisecond)
	defer ticker.Stop()

	for {
		select {
		case <-done:
			return
		case <-ticker.C:
			conn, err := net.DialTimeout("unix", w.socket, 500*time.Millisecond)
			if err == nil {
				conn.Close()
				if !requested(done) {
					ready()
				}

				return
			}
		}
	}
}
