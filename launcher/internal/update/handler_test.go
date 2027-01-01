package update

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestRestartHandlerPreservesVersionSelection(t *testing.T) {
	const version = "v1.2.4"
	selected := `{"version":"v1.2.4"}`
	limit := selected + strings.Repeat(" ", 4096-len(selected))

	for _, test := range []struct {
		name string
		body string
		want int
	}{
		{"matching at limit", limit, http.StatusAccepted},
		{"legacy empty object", `{}`, http.StatusAccepted},
		{"misspelled selection", `{"verison":"v1.2.3"}`, http.StatusBadRequest},
		{"stale", `{"version":"v1.2.3"}`, http.StatusConflict},
		{"truncated", `{"version":"v1.2.3"`, http.StatusBadRequest},
		{"null version", `{"version":null}`, http.StatusBadRequest},
		{"null object", "null", http.StatusBadRequest},
		{"wrong type", `{"version":3}`, http.StatusBadRequest},
		{"trailing value", selected + "{}", http.StatusBadRequest},
		{"over limit", limit + " ", http.StatusBadRequest},
		{"long stale version", `{"version":"` + strings.Repeat("a", 4096) + `"}`, http.StatusBadRequest},
	} {
		t.Run(test.name, func(t *testing.T) {
			manager := &Manager{ready: version, restart: make(chan struct{})}
			request := httptest.NewRequest(http.MethodPost, "/restart", strings.NewReader(test.body))
			response := httptest.NewRecorder()

			manager.Handler().ServeHTTP(response, request)

			select {
			case <-manager.Restarts():
				if test.want != http.StatusAccepted {
					t.Fatal("unexpected restart signal")
				}
			default:
				if test.want == http.StatusAccepted {
					t.Fatal("restart signal missing")
				}
			}

			if response.Code != test.want {
				t.Fatalf("got %d, want %d", response.Code, test.want)
			}
		})
	}
}
