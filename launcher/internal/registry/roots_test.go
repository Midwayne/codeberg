package registry

import (
	"os"
	"path/filepath"
	"testing"
)

func TestResolveKeysDirectoriesAndDropsRepeats(t *testing.T) {
	base := t.TempDir()
	first := filepath.Join(base, "one", "api")
	second := filepath.Join(base, "two", "api")

	for _, dir := range []string{first, second} {
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
	}

	entries, err := Resolve([]string{first, " ", second, first})
	if err != nil {
		t.Fatal(err)
	}

	if len(entries) != 2 {
		t.Fatalf("got %d entries, want 2: %+v", len(entries), entries)
	}

	if entries[0].Key != "api" || entries[1].Key == "api" {
		t.Fatalf("keys = %q, %q; want api and a disambiguated api", entries[0].Key, entries[1].Key)
	}
}

func TestResolveRejectsFilesAndEmptyInput(t *testing.T) {
	file := filepath.Join(t.TempDir(), "notes.txt")
	if err := os.WriteFile(file, nil, 0o644); err != nil {
		t.Fatal(err)
	}

	if _, err := Resolve([]string{file}); err == nil {
		t.Fatal("Resolve(file) succeeded, want an error")
	}

	if _, err := Resolve(nil); err == nil {
		t.Fatal("Resolve(nil) succeeded, want an error")
	}
}
