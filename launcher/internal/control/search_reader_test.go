package control

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func searchFixture(t *testing.T) (string, *Server, *atomic.Int32) {
	t.Helper()

	binary := os.Getenv("CODEBERG_TEST_SEARCH_READER")
	if binary == "" {
		t.Skip("build managed_search_compare for the paired test bridges")
	}

	var updates atomic.Int32
	trap := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		updates.Add(1)
		w.WriteHeader(http.StatusForbidden)
	}))
	t.Cleanup(trap.Close)

	// Count every contact, even when a redirect drops the authorization header.
	update := &Server{URL: trap.URL, Token: strings.Repeat("bc", 32)}

	return binary, update, &updates
}

func TestRustManagedSearchReadsOnlySearchControl(t *testing.T) {
	binary, update, updates := searchFixture(t)

	for _, test := range []struct {
		name  string
		reply string
		want  string
	}{
		{"ready", `{"status":"ready","url":"http://127.0.0.1:1"}`, "ready"},
		{"other credential", fmt.Sprintf(`{"status":"starting","message":%q}`, update.Token), "error"},
		{"other endpoint", fmt.Sprintf(`{"status":"ready","url":%q}`, update.URL), "error"},
		{"redirect", "", "error"},
	} {
		t.Run(test.name, func(t *testing.T) {
			var calls atomic.Int32
			search, err := Listen(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				calls.Add(1)
				if r.Method != http.MethodGet || r.RequestURI != "/" {
					t.Error("unexpected search operation")
					w.WriteHeader(http.StatusBadRequest)
					return
				}

				if test.reply == "" {
					http.Redirect(w, r, update.URL, http.StatusTemporaryRedirect)
					return
				}

				fmt.Fprint(w, test.reply)
			}))
			if err != nil {
				t.Fatal(err)
			}
			defer search.Close()

			checkSearch(t, binary, search, update, "--status", test.want)
			if calls.Load() != 1 || updates.Load() != 0 {
				t.Fatal("expected one authorized search GET only")
			}
		})
	}
}

func checkSearch(t *testing.T, binary string, search, update *Server, mode, want string) {
	t.Helper()

	input, err := PairInput(Credentials{search.URL, search.Token}, Credentials{update.URL, update.Token})
	if err != nil {
		t.Fatal(err)
	}

	ctx, cancel := context.WithTimeout(context.Background(), 8*time.Second)
	defer cancel()

	cmd := exec.CommandContext(ctx, binary, mode)
	cmd.Stdin = input
	cmd.Env = []string{}

	output, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatal("search control failed")
	}

	for _, value := range []string{search.URL, search.Token, update.URL, update.Token} {
		if bytes.Contains(output, []byte(value)) {
			t.Fatal("private setting reached browser status")
		}
	}

	var result map[string]any
	if json.Unmarshal(output, &result) != nil || result["status"] != want || result["url"] != nil {
		t.Fatal("unexpected public status")
	}
}

func TestRustSearchConfigurationSendsOneBooleanAndRejectsRedirects(t *testing.T) {
	binary, update, updates := searchFixture(t)

	for _, test := range []struct {
		mode string
		body string
		want string
	}{
		{"--enable", `{"enabled":true}`, "starting"},
		{"--disable", `{"enabled":false}`, "disabled"},
		{"--disable", `{"enabled":false}`, "error"},
	} {
		t.Run(test.want, func(t *testing.T) {
			var calls atomic.Int32
			search, err := Listen(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				calls.Add(1)
				body, err := io.ReadAll(io.LimitReader(r.Body, 256))
				if err != nil || string(body) != test.body || r.Method != http.MethodPut || r.RequestURI != "/" || r.Header.Get("Content-Type") != "application/json" {
					t.Error("invalid private search configuration")
					w.WriteHeader(http.StatusBadRequest)
					return
				}

				if test.want == "error" {
					http.Redirect(w, r, update.URL, http.StatusTemporaryRedirect)
					return
				}

				fmt.Fprintf(w, `{"status":%q}`, test.want)
			}))
			if err != nil {
				t.Fatal(err)
			}
			defer search.Close()

			checkSearch(t, binary, search, update, test.mode, test.want)
			if calls.Load() != 1 || updates.Load() != 0 {
				t.Fatal("unexpected search retry or update request")
			}
		})
	}
}
