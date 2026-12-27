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

type webRuntime struct {
	socket string
}

// Check both executables before either can take a port or open project data.
// An older Node bundle would ignore the extra argument and bind the web port.
func prepareWeb(mode string, artifacts config.Artifacts) (webRuntime, error) {
	switch mode {
	case "", "node":
		return webRuntime{}, nil
	case "rust":
		if !supportsSocket(artifacts.WebScript) || !supportsProxy(artifacts.DaemonBin) {
			return webRuntime{}, fmt.Errorf("Rust web mode needs a matching daemon and agent. Update both or set %s=node", config.KeyWebRuntime)
		}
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

	return webRuntime{socket: socket}, nil
}

func supportsSocket(script string) bool {
	data, err := os.ReadFile(filepath.Join(filepath.Dir(script), "web.protocol.json"))
	if err != nil {
		return false
	}

	var manifest struct {
		Socket int
		SHA256 string
	}

	if json.Unmarshal(data, &manifest) != nil || manifest.Socket != 1 {
		return false
	}

	bundle, err := os.ReadFile(script)
	return err == nil && fmt.Sprintf("%x", sha256.Sum256(bundle)) == manifest.SHA256
}

func supportsProxy(daemon string) bool {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	probe := exec.CommandContext(ctx, daemon, "--capabilities")
	probe.WaitDelay = time.Second
	data, err := probe.Output()

	var caps struct {
		Socket int `json:"web_socket"`
	}

	return err == nil && json.Unmarshal(data, &caps) == nil && caps.Socket == 1
}

func (w webRuntime) close() {
	if w.socket != "" {
		_ = os.Remove(w.socket)
		_ = os.Remove(filepath.Dir(w.socket))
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
