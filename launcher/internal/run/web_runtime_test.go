//go:build unix

package run

import (
	"os"
	"path/filepath"
	"testing"

	"codeberg.org/codeberg/launcher/internal/config"
)

func TestPrepareStandaloneValidatesDaemonCapability(t *testing.T) {
	dir := t.TempDir()
	artifacts := config.Artifacts{
		DaemonBin: filepath.Join(dir, "codeberg-d"),
		WebUIDir:  filepath.Join(dir, "web-ui", "dist"),
	}

	write := func(value string) {
		t.Helper()

		if err := os.WriteFile(artifacts.DaemonBin, []byte(value), 0o700); err != nil {
			t.Fatal(err)
		}
	}

	write("#!/bin/sh\n[ \"$1\" = --capabilities ] && echo '{}'")
	if _, err := prepareStandalone(artifacts); err == nil {
		t.Fatal("daemon without web_standalone must be rejected")
	}

	write("#!/bin/sh\n[ \"$1\" = --capabilities ] && echo '{\"web_standalone\":1}'")
	if _, err := prepareStandalone(artifacts); err != nil {
		t.Fatalf("capable daemon rejected: %v", err)
	}

	status := ProbeWebRuntime(artifacts)
	if !status.DaemonPresent || !status.DaemonStandalone {
		t.Fatalf("ProbeWebRuntime = %+v; want present and standalone", status)
	}
}
