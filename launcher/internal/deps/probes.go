package deps

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"
)

// OnnxPresent checks the dynamically loaded runtime. Rust builds need no ONNX headers.
func OnnxPresent() bool {
	return OnnxLibrary("") != ""
}

// OnnxLibrary resolves the same shared library for dependency checks and launch.
func OnnxLibrary(root string) string {
	if path := os.Getenv("ORT_DYLIB_PATH"); fileExists(path) {
		return path
	}

	hints := []string{
		root,
		os.Getenv("ONNXRUNTIME_ROOT"),
		"/opt/homebrew/opt/onnxruntime",
		"/usr/local",
		"/opt/homebrew",
		"/usr",
	}

	for _, h := range hints {
		if h == "" {
			continue
		}

		for _, suffix := range []string{"libonnxruntime.so", "libonnxruntime.dylib", "onnxruntime.dll"} {
			if path := filepath.Join(h, "lib", suffix); fileExists(path) {
				return path
			}
		}
	}

	return ""
}

func hasBin(name string) func() bool {
	return func() bool { _, err := exec.LookPath(name); return err == nil }
}

func fileExists(p string) bool { _, err := os.Stat(p); return err == nil }

func truthy(s string) bool {
	switch strings.ToLower(strings.TrimSpace(s)) {
	case "1", "true", "yes", "on":
		return true
	}
	return false
}
