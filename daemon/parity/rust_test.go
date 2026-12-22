// Package parity compares the Rust binary with the Go registry on identical inputs.
package parity

import (
	"bufio"
	"bytes"
	"encoding/json"
	"net/http"
	"os"
	"os/exec"
	"reflect"
	"strings"
	"testing"
	"time"

	"codeberg.org/codeberg/daemon/internal/tools"
	"codeberg.org/codeberg/daemon/internal/workspace"
)

func TestRustTools(t *testing.T) {
	bin := os.Getenv("CODEBERG_RUST_BIN")
	if bin == "" {
		t.Skip("set CODEBERG_RUST_BIN to run cross-backend checks")
	}
	root := t.TempDir()
	run := func(args ...string) {
		cmd := exec.Command("git", args...)
		cmd.Dir = root
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("%v: %s", err, out)
		}
	}
	run("init", "-q")
	if err := os.WriteFile(root+"/sample.txt", []byte("a needle\nb\nneedle again\n"), 0600); err != nil {
		t.Fatal(err)
	}
	run("add", "sample.txt")
	run("-c", "user.name=Test", "-c", "user.email=test@example.org", "commit", "-qm", "fixture")

	ws := workspace.New([]workspace.RepoInfo{{Key: "fixture", Root: root}}, "fixture")
	reg := tools.WithVectorSearch(ws, nil, false)
	cmd := exec.CommandContext(t.Context(), bin)
	cmd.Env = append(os.Environ(), "CODEBERG_HOME="+t.TempDir(), "CODEBERG_VECTOR=false", "CODEBERG_HTTP_PORT=0", "CODEBERG_ROOTS=fixture\t"+root)
	stderr, err := cmd.StderrPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	defer func() { _ = cmd.Process.Kill(); _ = cmd.Wait() }()
	line, err := bufio.NewReader(stderr).ReadString('\n')
	if err != nil {
		t.Fatal(err)
	}
	base := "http://" + strings.TrimSpace(strings.TrimPrefix(line, "Listening on "))
	client := http.Client{Timeout: 5 * time.Second}

	t.Run("registered tools", func(t *testing.T) {
		res, err := client.Get(base + "/tools")
		if err != nil {
			t.Fatal(err)
		}
		defer res.Body.Close()
		var got struct{ Tools []tools.Spec }
		if err := json.NewDecoder(res.Body).Decode(&got); err != nil {
			t.Fatal(err)
		}
		compareSpecs(t, got.Tools, reg.List())
	})

	for name, args := range map[string]string{
		"pipe":  `{"command":"rg absent | wc -l"}`,
		"sed":   `{"path":"sample.txt","script":"2,3p","quiet":true}`,
		"repos": `{}`, "list_dir": `{}`, "tree": `{}`, "glob": `{"pattern":"**/*.txt"}`,
		"read_file": `{"path":"sample.txt","start_line":2}`,
		"grep":      `{"pattern":"needle"}`, "wc": `{"path":"sample.txt"}`,
		"head": `{"path":"sample.txt","lines":2}`, "tail": `{"path":"sample.txt","lines":2}`,
		"git_log": `{}`, "git_blame": `{"path":"sample.txt","start_line":2,"end_line":3}`,
	} {
		t.Run(name, func(t *testing.T) {
			want, err := reg.Call(t.Context(), name, json.RawMessage(args))
			if err != nil {
				t.Fatal(err)
			}
			payload, _ := json.Marshal(map[string]any{"name": name, "args": json.RawMessage(args)})
			response, err := client.Post(base+"/tools/call", "application/json", bytes.NewReader(payload))
			if err != nil {
				t.Fatal(err)
			}
			defer response.Body.Close()
			var got, expected any
			if err := json.NewDecoder(response.Body).Decode(&got); err != nil {
				t.Fatal(err)
			}
			data, _ := json.Marshal(map[string]any{"result": want})
			if err := json.Unmarshal(data, &expected); err != nil {
				t.Fatal(err)
			}
			if response.StatusCode != 200 || !reflect.DeepEqual(got, expected) {
				t.Fatalf("Rust %v, Go %v", got, expected)
			}
		})
	}
}

func TestAllRustSchemas(t *testing.T) {
	data, err := os.ReadFile("../../backend/src/tools.json")
	if err != nil {
		t.Fatal(err)
	}
	var specs []tools.Spec
	if err := json.Unmarshal(data, &specs); err != nil {
		t.Fatal(err)
	}
	compareSpecs(t, specs, tools.Default(nil, nil).List())
}

func compareSpecs(t *testing.T, got, want []tools.Spec) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("Rust has %d tools, Go has %d", len(got), len(want))
	}
	for i, spec := range want {
		var left, right any
		if err := json.Unmarshal(got[i].Schema, &left); err != nil {
			t.Fatal(err)
		}
		if err := json.Unmarshal(spec.Schema, &right); err != nil {
			t.Fatal(err)
		}
		if got[i].Name != spec.Name || !reflect.DeepEqual(left, right) {
			t.Errorf("schema mismatch at %d: %s vs %s", i, got[i].Name, spec.Name)
		}
	}
}
