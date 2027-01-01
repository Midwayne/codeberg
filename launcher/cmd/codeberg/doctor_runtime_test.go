//go:build unix

package main

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"codeberg.org/codeberg/launcher/internal/config"
)

func TestReportWebRuntimeShowsStandaloneCapabilityAndFlagsOldDaemon(t *testing.T) {
	root := t.TempDir()
	c := &config.Config{Repo: root}

	artifacts := c.BackendArtifacts(root)
	if err := os.MkdirAll(filepath.Dir(artifacts.DaemonBin), 0o755); err != nil {
		t.Fatal(err)
	}

	write := func(content string) {
		t.Helper()

		if err := os.WriteFile(artifacts.DaemonBin, []byte(content), 0o700); err != nil {
			t.Fatal(err)
		}
	}

	write("#!/bin/sh\n[ \"$1\" = --capabilities ] && echo '{\"web_standalone\":1}'")

	var out bytes.Buffer
	writeWebRuntimeReport(&out, c)
	if got := out.String(); !strings.Contains(got, "✓ codeberg-d advertises web_standalone") {
		t.Fatalf("expected standalone capability confirmation:\n%s", got)
	}

	write("#!/bin/sh\n[ \"$1\" = --capabilities ] && echo '{}'")

	out.Reset()
	writeWebRuntimeReport(&out, c)
	if got := out.String(); !strings.Contains(got, "✘ codeberg-d does not advertise web_standalone") {
		t.Fatalf("expected missing web_standalone failure:\n%s", got)
	}

	if err := os.Remove(artifacts.DaemonBin); err != nil {
		t.Fatal(err)
	}

	out.Reset()
	writeWebRuntimeReport(&out, c)
	if got := out.String(); !strings.Contains(got, "✘ codeberg-d missing") {
		t.Fatalf("expected missing daemon failure:\n%s", got)
	}
}
