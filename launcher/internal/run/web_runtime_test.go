package run

import (
	"crypto/sha256"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"testing"

	"codeberg.org/codeberg/launcher/internal/config"
)

func TestWebRuntimeSelection(t *testing.T) {
	for _, mode := range []string{"", "node"} {
		runtime, err := prepareWeb(mode, config.Artifacts{})
		if err != nil || runtime.socket != "" {
			t.Fatalf("direct mode tried to require private artifacts: %v", err)
		}
	}

	dir := t.TempDir()
	artifacts := config.Artifacts{
		DaemonBin: filepath.Join(dir, "codeberg-d"),
		WebScript: filepath.Join(dir, "web.js"),
	}

	write := func(path, value string) {
		t.Helper()

		if err := os.WriteFile(path, []byte(value), 0700); err != nil {
			t.Fatal(err)
		}
	}
	reject := func(mode string) {
		t.Helper()

		if runtime, err := prepareWeb(mode, artifacts); err == nil {
			runtime.close()
			t.Fatal("accepted incompatible stack")
		}
	}

	write(artifacts.WebScript, "current")
	write(artifacts.DaemonBin, "#!/bin/sh\necho '{}'")
	reject("rust")

	manifest := fmt.Sprintf(`{"socket":1,"sha256":"%x"}`, sha256.Sum256([]byte("current")))
	write(filepath.Join(dir, "web.protocol.json"), manifest)
	reject("rust")

	write(artifacts.DaemonBin, "#!/bin/sh\n[ \"$1\" = --capabilities ] && echo '{\"web_socket\":1}'")
	reject("unknown")

	runtime, err := prepareWeb("rust", artifacts)
	if err != nil {
		t.Fatal(err)
	}
	defer runtime.close()

	parent := filepath.Dir(runtime.socket)
	info, err := os.Stat(parent)
	if err != nil || !filepath.IsAbs(runtime.socket) || info.Mode().Perm() != 0700 {
		t.Fatalf("expected private parent: %v", err)
	}

	write(runtime.socket, "")
	write(filepath.Join(parent, "models-v1.json"), "{}")
	write(filepath.Join(parent, "m.sock"), "")
	runtime.close()
	if _, err := os.Stat(parent); !os.IsNotExist(err) {
		t.Fatalf("private endpoint left behind: %v", err)
	}

	write(artifacts.WebScript, "stale")
	reject("rust")
}

func TestLocalProjectNegotiation(t *testing.T) {
	dir := t.TempDir()
	artifacts := config.Artifacts{
		DaemonBin: filepath.Join(dir, "codeberg-d"),
		WebScript: filepath.Join(dir, "web.js"),
	}
	if err := os.WriteFile(artifacts.WebScript, []byte("current"), 0600); err != nil {
		t.Fatal(err)
	}

	for _, tc := range []struct {
		agent, daemon, setup         int
		agentCatalog, daemonCatalog  int
		url                          string
		want, wantSetup, wantCatalog bool
	}{
		{1, 1, 1, 1, 1, "http://127.0.0.1:48080", true, true, true},
		{1, 1, 0, 0, 1, "http://127.0.0.1:48080", true, false, false},
		{1, 1, 2, 1, 0, "http://127.0.0.1:48080", true, false, false},
		{1, 1, 1, 2, 1, "http://127.0.0.1:48080", true, true, false},
		{0, 1, 1, 1, 1, "http://127.0.0.1:48080", false, false, false},
		{1, 0, 1, 1, 1, "http://127.0.0.1:48080", false, false, false},
		{1, 1, 1, 1, 1, "http://127.0.0.1:3000", false, false, false},
	} {
		manifest := fmt.Sprintf(`{"socket":1,"projects":%d,"catalog":%d,"sha256":"%x"}`, tc.agent, tc.agentCatalog, sha256.Sum256([]byte("current")))
		if err := os.WriteFile(filepath.Join(dir, "web.protocol.json"), []byte(manifest), 0600); err != nil {
			t.Fatal(err)
		}

		script := fmt.Sprintf("#!/bin/sh\necho '{\"web_socket\":1,\"web_projects\":%d,\"web_empty_setup\":%d,\"web_catalog\":%d}'", tc.daemon, tc.setup, tc.daemonCatalog)
		if err := os.WriteFile(artifacts.DaemonBin, []byte(script), 0700); err != nil {
			t.Fatal(err)
		}

		runtime, err := prepareWeb("rust", artifacts)
		if err != nil {
			t.Fatal(err)
		}
		runtime.close()

		c := &config.Config{HTTPPort: "48080", DaemonURL: tc.url}
		if got := runtime.localProjects(c); got != tc.want {
			t.Fatalf("negotiation %+v got %v", tc, got)
		}

		if got := runtime.emptySetup(c); got != tc.wantSetup {
			t.Fatalf("empty setup negotiation %+v got %v", tc, got)
		}

		c.Model = "openai:sample"
		if runtime.emptySetup(c) {
			t.Fatal("a configured model must be resolved by the agent")
		}

		if got := runtime.localCatalog(c); got != tc.wantCatalog {
			t.Fatalf("catalog negotiation %+v got %v", tc, got)
		}
	}
}

func TestPrivateWriterRequiresBothVersionsAndLocalCatalog(t *testing.T) {
	c := &config.Config{HTTPPort: "48080", DaemonURL: "http://127.0.0.1:48080"}

	for _, tc := range []struct {
		agent, daemon int
		enabled       bool
	}{
		{1, 1, true},
		{0, 1, false},
		{1, 0, false},
		{1, 2, false},
	} {
		agent := agentManifest{Projects: 1, Catalog: 1, Writer: tc.agent}
		daemon := daemonManifest{Projects: 1, Catalog: 1, Writer: tc.daemon}
		flags := negotiateWeb(agent, daemon).localFlags(c)

		want := []string{projectsFlag, catalogFlag}
		if tc.enabled {
			want = append(want, writerFlag)
		}

		if !slices.Equal(flags, want) {
			t.Fatalf("unexpected flags for %+v: %v", tc, flags)
		}

		agent.Catalog = 0
		if flags := negotiateWeb(agent, daemon).localFlags(c); !slices.Equal(flags, []string{projectsFlag}) {
			t.Fatalf("writer selected without catalog support: %v", flags)
		}
	}
}
