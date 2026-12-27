package run

import (
	"crypto/sha256"
	"fmt"
	"os"
	"path/filepath"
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
	runtime.close()
	if _, err := os.Stat(parent); !os.IsNotExist(err) {
		t.Fatalf("private endpoint left behind: %v", err)
	}

	write(artifacts.WebScript, "stale")
	reject("rust")
}
