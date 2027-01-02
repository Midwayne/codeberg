package deps

import (
	"os"
	"path/filepath"
	"testing"
)

func TestNoEmbeddingBuildSkipsONNXPrerequisite(t *testing.T) {
	for _, r := range requirements(false, false) {
		if r.label == "onnxruntime" {
			t.Fatal("disabled embeddings must not install ONNX Runtime")
		}
	}

	for _, r := range requirements(true, false) {
		if r.label == "onnxruntime" {
			return
		}
	}

	t.Fatal("ONNX builds must keep the runtime prerequisite")
}

func TestWebUIBuildRequiresNpmOnlyWhenNeeded(t *testing.T) {
	for _, r := range requirements(false, false) {
		if r.label == "npm" {
			t.Fatal("builds that already have web-ui/dist must not require npm")
		}
	}

	for _, r := range requirements(false, true) {
		if r.label == "npm" {
			if r.optional {
				t.Fatal("npm must be a blocking prerequisite when building web-ui/dist")
			}

			return
		}
	}

	t.Fatal("source builds missing web-ui/dist must check for npm")
}

func TestExplicitONNXLibrary(t *testing.T) {
	path := filepath.Join(t.TempDir(), "libonnxruntime.so")
	if err := os.WriteFile(path, nil, 0600); err != nil {
		t.Fatal(err)
	}
	t.Setenv("ORT_DYLIB_PATH", path)
	if !OnnxPresent() {
		t.Fatal("runtime detection ignored a configured shared library")
	}
}
