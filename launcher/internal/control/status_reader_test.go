package control

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"os"
	"os/exec"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func TestRustStatusReader(t *testing.T) {
	binary := os.Getenv("CODEBERG_TEST_UPDATE_READER")
	if binary == "" {
		t.Skip("build the update_compare example to exercise the test bridge")
	}

	const idle = `{"state":"idle","current":"fixture","automatic":false}`
	tests := []struct {
		name   string
		status int
		serve  http.HandlerFunc
	}{
		{"status", 200, func(w http.ResponseWriter, r *http.Request) {
			fmt.Fprint(w, idle)
		}},
		{"redirect", 503, func(w http.ResponseWriter, r *http.Request) {
			http.Redirect(w, r, "/unexpected", http.StatusFound)
		}},
		{"large", 503, func(w http.ResponseWriter, r *http.Request) {
			fmt.Fprint(w, strings.Repeat(" ", 65536), idle)
		}},
		{"private", 503, func(w http.ResponseWriter, r *http.Request) {
			fmt.Fprintf(w, `{"state":"idle","current":%q,"automatic":false}`, r.Header.Get("Authorization"))
		}},
		{"stalled body", 503, func(w http.ResponseWriter, r *http.Request) {
			w.WriteHeader(http.StatusOK)
			w.(http.Flusher).Flush()
			<-r.Context().Done()
		}},
	}

	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			var calls atomic.Int32
			server, err := Listen(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				calls.Add(1)
				if r.Method != http.MethodGet || r.RequestURI != "/" {
					t.Error("unexpected control request")
					w.WriteHeader(http.StatusBadRequest)
					return
				}

				test.serve(w, r)
			}))
			if err != nil {
				t.Fatal(err)
			}
			defer server.Close()

			started := time.Now()
			checkStatusReader(t, binary, server, test.status)

			if calls.Load() != 1 {
				t.Fatal("expected one authorized GET")
			}

			if test.name == "stalled body" && time.Since(started) < 4500*time.Millisecond {
				t.Fatal("reader did not wait for the body deadline")
			}
		})
	}
}

func checkStatusReader(t *testing.T, binary string, server *Server, status int) {
	t.Helper()

	input, err := UpdateInput(server.URL, server.Token)
	if err != nil {
		t.Fatal(err)
	}

	ctx, cancel := context.WithTimeout(context.Background(), 8*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, binary, "--status")
	cmd.Stdin = input
	cmd.Env = []string{}

	output, err := cmd.CombinedOutput()
	if err != nil || bytes.Contains(output, []byte(server.Token)) || bytes.Contains(output, []byte(server.URL)) {
		t.Fatal("status reader failed or disclosed a control value")
	}

	var result struct {
		Status int
		Body   map[string]any
	}
	if err := json.Unmarshal(output, &result); err != nil || result.Status != status {
		t.Fatal("unexpected browser response")
	}
	if status == 200 && (result.Body["current"] != "fixture" || result.Body["state"] != "idle" || result.Body["automatic"] != false) {
		t.Fatal("unexpected update state")
	}
}
