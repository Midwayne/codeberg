package update

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
)

// Handler serves the manager to the browser server over the control bridge:
//
//	GET  /         current status
//	POST /check    start a check (and download) now
//	POST /restart  restart into the installed update
func (m *Manager) Handler() http.Handler {
	mux := http.NewServeMux()

	mux.HandleFunc("GET /{$}", func(w http.ResponseWriter, _ *http.Request) {
		writeStatus(w, http.StatusOK, m.Status())
	})

	mux.HandleFunc("POST /check", func(w http.ResponseWriter, _ *http.Request) {
		writeStatus(w, http.StatusOK, m.Check())
	})

	mux.HandleFunc("POST /restart", func(w http.ResponseWriter, r *http.Request) {
		switch err := m.RequestRestart(requestedVersion(r)); {
		case errors.Is(err, ErrNotReady):
			http.Error(w, "No update is ready yet.", http.StatusConflict)
		case errors.Is(err, ErrChanged):
			http.Error(w, "A different update is ready. Check it, then restart.", http.StatusConflict)
		default:
			writeStatus(w, http.StatusAccepted, m.Status())
		}
	})

	return mux
}

// requestedVersion is the version the page showed when Restart was clicked,
// or "" when the request names none.
func requestedVersion(r *http.Request) string {
	var body struct {
		Version string `json:"version"`
	}

	_ = json.NewDecoder(io.LimitReader(r.Body, 4096)).Decode(&body)

	return body.Version
}

func writeStatus(w http.ResponseWriter, code int, status Status) {
	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("Cache-Control", "no-store")
	w.WriteHeader(code)

	_ = json.NewEncoder(w).Encode(status)
}

// Notices prints one terminal line when an update is ready or, for
// installations that update by hand, available. Progress is left to the UI.
func Notices(out io.Writer) func(Status) {
	announced := ""

	return func(status Status) {
		if status.State != StateReady && status.State != StateAvailable {
			return
		}

		if announced == status.State+status.Latest {
			return
		}
		announced = status.State + status.Latest

		fmt.Fprintln(out, notice(status))
	}
}

func notice(status Status) string {
	if status.State == StateReady {
		return fmt.Sprintf("\n› Codeberg %s is downloaded. Restart from the app (Settings → Updates),\n"+
			"  or it starts the next time you run codeberg.\n", status.Latest)
	}

	return fmt.Sprintf("\n› Codeberg update available: %s → %s\n  %s\n  Stop Codeberg, then run:\n  %s\n",
		status.Current, status.Latest, status.NotesURL, status.Command)
}
