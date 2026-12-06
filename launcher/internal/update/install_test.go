package update

import (
	"archive/tar"
	"bytes"
	"compress/gzip"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

const testPlatform = "linux-x64"

// releaseArchive builds a minimal release tarball whose launcher runs.
func releaseArchive(t *testing.T, skip string) []byte {
	t.Helper()

	var buffer bytes.Buffer
	gz := gzip.NewWriter(&buffer)
	archive := tar.NewWriter(gz)

	for _, name := range append(append([]string{}, releaseExecutables...), releaseFiles...) {
		if name == skip {
			continue
		}

		body := []byte("#!/bin/sh\nexit 0\n")
		if err := archive.WriteHeader(&tar.Header{Name: name, Mode: 0o755, Size: int64(len(body))}); err != nil {
			t.Fatal(err)
		}
		if _, err := archive.Write(body); err != nil {
			t.Fatal(err)
		}
	}

	if err := archive.Close(); err != nil {
		t.Fatal(err)
	}
	if err := gz.Close(); err != nil {
		t.Fatal(err)
	}

	return buffer.Bytes()
}

// installFixture is a releases directory with one running release, its
// command symlink, and a download server for version.
func installFixture(t *testing.T, version string, archive []byte, sum string) *Installer {
	t.Helper()

	root := t.TempDir()
	releases := filepath.Join(root, "releases")
	running := filepath.Join(releases, "v1.0.0-"+testPlatform+"-old", "bin")
	if err := os.MkdirAll(running, 0o755); err != nil {
		t.Fatal(err)
	}

	link := filepath.Join(root, "codeberg")
	if err := os.Symlink(filepath.Join(running, "codeberg"), link); err != nil {
		t.Fatal(err)
	}

	if sum == "" {
		digest := sha256.Sum256(archive)
		sum = hex.EncodeToString(digest[:])
	}
	asset := fmt.Sprintf("codeberg-%s-%s.tar.gz", version, testPlatform)

	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/releases/download/" + version + "/SHA256SUMS":
			fmt.Fprintf(w, "%s  %s\n0000  codeberg-%s-other.tar.gz\n", sum, asset, version)
		case "/releases/download/" + version + "/" + asset:
			_, _ = w.Write(archive)
		default:
			http.NotFound(w, r)
		}
	}))
	t.Cleanup(server.Close)

	return &Installer{Base: server.URL + "/releases", Platform: testPlatform, Releases: releases,
		Link: link, Client: server.Client()}
}

func linkTarget(t *testing.T, link string) string {
	t.Helper()

	target, err := os.Readlink(link)
	if err != nil {
		t.Fatal(err)
	}

	return target
}

func TestInstallVerifiesUnpacksAndSwitchesCommand(t *testing.T) {
	installer := installFixture(t, "v1.1.0", releaseArchive(t, ""), "")
	var progress []float64

	err := installer.Install(context.Background(), "v1.1.0", func(done float64) { progress = append(progress, done) })
	if err != nil {
		t.Fatal(err)
	}

	target := linkTarget(t, installer.Link)
	if !strings.Contains(target, "/v1.1.0-"+testPlatform+"-") || missingReleaseFile(filepath.Dir(filepath.Dir(target))) != "" {
		t.Fatalf("command points at %s, want a complete v1.1.0 release", target)
	}

	if len(progress) == 0 || progress[len(progress)-1] != 1 {
		t.Fatalf("progress = %v, want it to finish at 1", progress)
	}

	assertNoStaging(t, installer.Releases)
}

func TestInstallKeepsCurrentReleaseOnBadDownload(t *testing.T) {
	for name, installer := range map[string]*Installer{
		"checksum mismatch":  installFixture(t, "v1.1.0", releaseArchive(t, ""), strings.Repeat("0", 64)),
		"incomplete release": installFixture(t, "v1.1.0", releaseArchive(t, "libexec/runtime/bin/node"), ""),
	} {
		t.Run(name, func(t *testing.T) {
			before := linkTarget(t, installer.Link)

			if err := installer.Install(context.Background(), "v1.1.0", func(float64) {}); err == nil {
				t.Fatal("bad release was installed")
			}

			if after := linkTarget(t, installer.Link); after != before {
				t.Fatalf("command moved to %s", after)
			}

			if matches, _ := filepath.Glob(filepath.Join(installer.Releases, "v1.1.0-*")); len(matches) != 0 {
				t.Fatalf("bad release left behind: %v", matches)
			}

			assertNoStaging(t, installer.Releases)
		})
	}
}

func TestInstallReusesCompleteEarlierInstall(t *testing.T) {
	installer := installFixture(t, "v1.1.0", nil, "")
	installer.Client = nil // any download would panic

	existing := filepath.Join(installer.Releases, "v1.1.0-"+testPlatform+"-prior")
	if err := unpackForTest(existing, releaseArchive(t, "")); err != nil {
		t.Fatal(err)
	}

	if err := installer.Install(context.Background(), "v1.1.0", func(float64) {}); err != nil {
		t.Fatal(err)
	}

	if target := linkTarget(t, installer.Link); target != filepath.Join(existing, "bin", "codeberg") {
		t.Fatalf("command points at %s, want the earlier install", target)
	}
}

func TestLocateRequiresInstallerLayoutAndMatchingLink(t *testing.T) {
	installer := installFixture(t, "v1.1.0", nil, "")
	exe, _ := filepath.EvalSymlinks(filepath.Dir(installer.Link))
	exe = filepath.Join(exe, "releases", "v1.0.0-"+testPlatform+"-old", "bin", "codeberg")
	if err := os.WriteFile(exe, nil, 0o755); err != nil {
		t.Fatal(err)
	}

	other := filepath.Join(t.TempDir(), "codeberg")
	_ = os.Symlink("/elsewhere/bin/codeberg", other)

	releases, link, ok := locate(exe, []string{other, installer.Link})
	if !ok || link != installer.Link || filepath.Base(releases) != "releases" {
		t.Fatalf("locate = %q %q %v", releases, link, ok)
	}

	if _, _, ok := locate(exe, []string{other}); ok {
		t.Fatal("a link to another binary was accepted")
	}

	if _, _, ok := locate("/usr/local/bin/codeberg", []string{installer.Link}); ok {
		t.Fatal("a binary outside a releases directory was accepted")
	}
}

func assertNoStaging(t *testing.T, releases string) {
	t.Helper()

	if matches, _ := filepath.Glob(filepath.Join(releases, ".update.*")); len(matches) != 0 {
		t.Fatalf("staging left behind: %v", matches)
	}
}

func unpackForTest(dir string, archive []byte) error {
	path := filepath.Join(os.TempDir(), fmt.Sprintf("codeberg-update-test-%d.tar.gz", os.Getpid()))
	defer os.Remove(path)

	if err := os.WriteFile(path, archive, 0o600); err != nil {
		return err
	}

	return unpack(context.Background(), path, dir)
}
