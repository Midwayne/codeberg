package searxng

import (
	"encoding/json"
	"io"
	"net/http"
	"strings"

	"codeberg.org/codeberg/launcher/internal/control"
)

// ControlServer is a private loopback bridge for the browser server. Its random
// bearer token is passed only through the child process environment.
type ControlServer struct {
	URL        string
	Token      string
	server     *control.Server
	controller *Controller
}

func ListenControl(controller *Controller) (*ControlServer, error) {
	bridge := &ControlServer{controller: controller}

	server, err := control.Listen(http.HandlerFunc(bridge.handle))
	if err != nil {
		return nil, err
	}

	bridge.server = server
	bridge.URL = server.URL
	bridge.Token = server.Token

	return bridge, nil
}

func (c *ControlServer) Close() {
	c.server.Close()
	c.controller.Close()
}

func (c *ControlServer) handle(w http.ResponseWriter, r *http.Request) {
	if r.URL.Path != "/" {
		http.NotFound(w, r)

		return
	}
	status := c.controller.Current()
	if r.Method == http.MethodPut {
		enabled, valid := readControlEnabled(w, r)
		if !valid {
			http.Error(w, "enabled must be a boolean", http.StatusBadRequest)

			return
		}
		status = c.controller.Configure(enabled)
	} else if r.Method != http.MethodGet {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)

		return
	}

	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("Cache-Control", "no-store")
	_ = json.NewEncoder(w).Encode(status)
}

func readControlEnabled(w http.ResponseWriter, r *http.Request) (bool, bool) {
	if !strings.HasPrefix(r.Header.Get("Content-Type"), "application/json") {
		return false, false
	}
	var input struct {
		Enabled *bool `json:"enabled"`
	}
	decoder := json.NewDecoder(http.MaxBytesReader(w, r.Body, 1024))
	if decoder.Decode(&input) != nil || input.Enabled == nil {
		return false, false
	}
	if decoder.Decode(new(any)) != io.EOF {
		return false, false
	}

	return *input.Enabled, true
}
