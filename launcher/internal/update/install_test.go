//go:build unix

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
	"time"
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

	launcher, err := installer.Install(context.Background(), "v1.1.0", func(done float64) { progress = append(progress, done) })
	if err != nil {
		t.Fatal(err)
	}

	target := linkTarget(t, installer.Link)
	if launcher != target {
		t.Fatalf("Install returned %s, but the command points at %s", launcher, target)
	}

	if !strings.Contains(target, "/v1.1.0-"+testPlatform+"-") || missingReleaseFile(filepath.Dir(filepath.Dir(target))) != "" {
		t.Fatalf("command points at %s, want a complete v1.1.0 release", target)
	}

	// Another instance's pruning must leave the pending restart alone.
	if !leased(releaseOf(target), time.Now()) {
		t.Fatal("the installed release is not leased")
	}

	if len(progress) == 0 || progress[len(progress)-1] != 1 {
		t.Fatalf("progress = %v, want it to finish at 1", progress)
	}

	assertNoStaging(t, installer.Releases)
}

func TestInstallKeepsCurrentReleaseOnBadDownload(t *testing.T) {
	for name, installer := range map[string]*Installer{
		"checksum mismatch":  installFixture(t, "v1.1.0", releaseArchive(t, ""), strings.Repeat("0", 64)),
		"incomplete release": installFixture(t, "v1.1.0", releaseArchive(t, "libexec/web-ui/dist/index.html"), ""),
	} {
		t.Run(name, func(t *testing.T) {
			before := linkTarget(t, installer.Link)

			if _, err := installer.Install(context.Background(), "v1.1.0", func(float64) {}); err == nil {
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

	if _, err := installer.Install(context.Background(), "v1.1.0", func(float64) {}); err != nil {
		t.Fatal(err)
	}

	if target := linkTarget(t, installer.Link); target != filepath.Join(existing, "bin", "codeberg") {
		t.Fatalf("command points at %s, want the earlier install", target)
	}

	if !leased(existing, time.Now()) {
		t.Fatal("the reused release is not leased")
	}
}

func TestInstallWaitsForPruningBeforeChoosingARelease(t *testing.T) {
	installer := installFixture(t, "v1.1.0", nil, "")
	existing := filepath.Join(installer.Releases, "v1.1.0-"+testPlatform+"-prior")
	if err := unpackForTest(existing, releaseArchive(t, "")); err != nil {
		t.Fatal(err)
	}

	payload := filepath.Join(t.TempDir(), "payload")
	if err := unpackForTest(payload, releaseArchive(t, "")); err != nil {
		t.Fatal(err)
	}

	steps := map[string]func() error{
		"reuse": func() error {
			_, err := installer.reuse(context.Background(), "v1.1.0")
			return err
		},
		"download": func() error {
			_, err := installer.place(context.Background(), payload, filepath.Join(installer.Releases, "v1.1.0-"+testPlatform+"-new"))
			return err
		},
	}

	for name, step := range steps {
		t.Run(name, func(t *testing.T) {
			// Pruning holds the lock while it claims releases.
			unlock, err := lockReleases(context.Background(), installer.Releases)
			if err != nil {
				t.Fatal(err)
			}
			defer unlock()

			done := make(chan error, 1)
			go func() { done <- step() }()

			select {
			case <-done:
				t.Fatal("a release was chosen while pruning held the lock")
			case <-time.After(100 * time.Millisecond):
			}

			unlock()
			if err := <-done; err != nil {
				t.Fatal(err)
			}
		})
	}
}

func TestInstallReusesAReleaseItCannotMark(t *testing.T) {
	installer := installFixture(t, "v1.1.0", nil, "")
	installer.Client = nil // any download would panic

	// Unpacked by another user or with sudo: readable, not writable.
	existing := filepath.Join(installer.Releases, "v1.1.0-"+testPlatform+"-prior")
	if err := unpackForTest(existing, releaseArchive(t, "")); err != nil {
		t.Fatal(err)
	}
	if err := os.Chmod(existing, 0o555); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.Chmod(existing, 0o755) })

	if _, err := installer.Install(context.Background(), "v1.1.0", func(float64) {}); err != nil {
		t.Fatalf("reusing a read-only release failed: %v", err)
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

	// Another instance moved the link to a newer release in the same place.
	newer := filepath.Join(filepath.Dir(filepath.Dir(filepath.Dir(exe))), "v1.1.0-"+testPlatform+"-new", "bin")
	if err := os.MkdirAll(newer, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(newer, "codeberg"), nil, 0o755); err != nil {
		t.Fatal(err)
	}
	moved := filepath.Join(t.TempDir(), "codeberg")
	if err := os.Symlink(filepath.Join(newer, "codeberg"), moved); err != nil {
		t.Fatal(err)
	}

	if _, link, ok := locate(exe, []string{moved}); !ok || link != moved {
		t.Fatal("a link moved to a sibling release was not accepted")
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

func TestInstallGoesAheadWhereTheReleasesLockIsUnavailable(t *testing.T) {
	installer := installFixture(t, "v1.1.0", releaseArchive(t, ""), "")

	// A directory named like the lock file makes it impossible to open, as a
	// file system without flock would refuse it.
	if err := os.Mkdir(filepath.Join(installer.Releases, ".lock"), 0o755); err != nil {
		t.Fatal(err)
	}

	if _, err := installer.Install(context.Background(), "v1.1.0", func(float64) {}); err != nil {
		t.Fatalf("an unavailable lock failed the update: %v", err)
	}
}

func TestAPinWrittenWhileRunningStopsUpdatesAndRestarts(t *testing.T) {
	installer := installFixture(t, "v1.1.0", releaseArchive(t, ""), "")
	before := linkTarget(t, installer.Link)

	pin := filepath.Join(installer.Releases, pinName)
	if err := os.WriteFile(pin, []byte("v1.0.0\n"), 0o644); err != nil {
		t.Fatal(err)
	}

	// Nothing is downloaded while pinned (a download would panic), and
	// neither a download nor a reused release moves the command.
	client := installer.Client
	installer.Client = nil
	if _, err := installer.Install(context.Background(), "v1.1.0", func(float64) {}); asPinned(err) != "v1.0.0" {
		t.Fatalf("Install while pinned = %v", err)
	}
	installer.Client = client
	payload := filepath.Join(t.TempDir(), "payload")
	if err := unpackForTest(payload, releaseArchive(t, "")); err != nil {
		t.Fatal(err)
	}
	if _, err := installer.place(context.Background(), payload, filepath.Join(installer.Releases, "v1.1.0-x")); asPinned(err) == "" {
		t.Fatalf("placing a release while pinned = %v", err)
	}
	if after := linkTarget(t, installer.Link); after != before {
		t.Fatalf("the command moved to %s despite the pin", after)
	}

	// A restart asked for before the pin starts the pinned version instead.
	ready := filepath.Join(installer.Releases, "v1.1.0-ready", "bin", "codeberg")
	if path, name := execPaths(ready, installer.Link); path != installer.Link || name != installer.Link {
		t.Fatalf("restart would run %s", path)
	}
	if err := os.Remove(pin); err != nil {
		t.Fatal(err)
	}
	if path, _ := execPaths(ready, installer.Link); path != ready {
		t.Fatalf("an unpinned restart would run %s", path)
	}
}
