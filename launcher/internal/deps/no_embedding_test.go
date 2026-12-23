package deps

import (
	"os"
	"path/filepath"
	"testing"
)

func TestNoEmbeddingBuildSkipsONNXPrerequisite(t *testing.T) {
	for _, r := range requirements(false) {
		if r.label == "onnxruntime" {
			t.Fatal("disabled embeddings must not install ONNX Runtime")
		}
	}

	for _, r := range requirements(true) {
		if r.label == "onnxruntime" {
			return
		}
	}

	t.Fatal("ONNX builds must keep the runtime prerequisite")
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
