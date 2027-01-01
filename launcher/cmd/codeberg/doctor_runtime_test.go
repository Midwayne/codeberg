package main

import (
	"bytes"
	"crypto/sha256"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"codeberg.org/codeberg/launcher/internal/config"
)

func TestReportWebRuntimeShowsModeStandaloneCapabilityAndExecutionBundle(t *testing.T) {
	root := t.TempDir()
	c := &config.Config{
		Repo:            root,
		WebRuntime:      "daemon",
		ExecutionIdleMS: "1500",
	}

	artifacts := c.BackendArtifacts(root)
	for _, p := range []string{artifacts.DaemonBin, artifacts.WebScript, artifacts.ExecutionScript} {
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
	}

	write := func(path, content string) {
		t.Helper()

		if err := os.WriteFile(path, []byte(content), 0o700); err != nil {
			t.Fatal(err)
		}
	}

	write(artifacts.DaemonBin, "#!/bin/sh\n[ \"$1\" = --capabilities ] && echo '{\"web_socket\":1,\"web_standalone\":1}'")
	write(artifacts.WebScript, "web")
	write(artifacts.ExecutionScript, "exec")
	manifest := fmt.Sprintf(`{"socket":1,"execution":1,"sha256":"%x","executionSha256":"%x"}`,
		sha256.Sum256([]byte("web")), sha256.Sum256([]byte("exec")))
	write(filepath.Join(filepath.Dir(artifacts.ExecutionScript), "web.protocol.json"), manifest)

	var out bytes.Buffer
	writeWebRuntimeReport(&out, c)
	got := out.String()

	for _, want := range []string{
		"CODEBERG_WEB_RUNTIME=daemon (normalized to standalone)",
		"web_standalone",
		"execution.js",
		"CODEBERG_EXECUTION_IDLE_MS=1500",
	} {
		if !strings.Contains(got, want) {
			t.Fatalf("doctor report missing %q:\n%s", want, got)
		}
	}

	// Older daemon without web_standalone and mismatched execution.js must be flagged clearly.
	write(artifacts.DaemonBin, "#!/bin/sh\n[ \"$1\" = --capabilities ] && echo '{\"web_socket\":1}'")
	write(artifacts.ExecutionScript, "stale-exec")

	out.Reset()
	c.WebRuntime = "standalone"
	writeWebRuntimeReport(&out, c)
	got = out.String()

	if !strings.Contains(got, "✘ codeberg-d does not advertise web_standalone") {
		t.Fatalf("expected missing web_standalone failure in standalone mode:\n%s", got)
	}

	if !strings.Contains(got, "✘ execution worker manifest mismatch") {
		t.Fatalf("expected execution manifest mismatch failure:\n%s", got)
	}

	// Missing execution.js and invalid mode should both be reported.
	if err := os.Remove(artifacts.ExecutionScript); err != nil {
		t.Fatal(err)
	}

	out.Reset()
	c.WebRuntime = "invalid-mode"
	writeWebRuntimeReport(&out, c)
	got = out.String()

	if !strings.Contains(got, `✘ CODEBERG_WEB_RUNTIME="invalid-mode"`) {
		t.Fatalf("expected invalid runtime mode error:\n%s", got)
	}

	if !strings.Contains(got, "execution worker missing") {
		t.Fatalf("expected missing execution.js report:\n%s", got)
	}
}
