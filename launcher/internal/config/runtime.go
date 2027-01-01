package config

import (
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
)

// DefaultWebRuntime returns the default CODEBERG_WEB_RUNTIME for this platform:
// "standalone" on Unix and "node" on Windows.
func DefaultWebRuntime() string {
	return defaultWebRuntime(runtime.GOOS)
}

func defaultWebRuntime(goos string) string {
	if goos == "windows" {
		return "node"
	}

	return "standalone"
}

// NormalizeWebRuntime maps a CODEBERG_WEB_RUNTIME setting onto its canonical
// mode ("node", "rust", or "standalone"), reporting whether it is recognized.
func NormalizeWebRuntime(mode string) (string, bool) {
	switch strings.ToLower(strings.TrimSpace(mode)) {
	case "":
		return DefaultWebRuntime(), true
	case "node":
		return "node", true
	case "rust":
		return "rust", true
	case "standalone", "daemon", "lazy":
		return "standalone", true
	default:
		return "", false
	}
}

// NodeBinary prefers the shipped runtime, including when an older system Node
// is installed. Source checkouts retain their existing PATH-based behavior.
func (c *Config) NodeBinary() (string, error) {
	if bin := c.runtimeBin(); bin != "" {
		node := filepath.Join(bin, "node")
		if info, err := os.Stat(node); err == nil && info.Mode().IsRegular() {
			return node, nil
		}
	}

	return exec.LookPath("node")
}

func (c *Config) runtimeBin() string {
	root, prebuilt := c.ResolveRoot()
	if !prebuilt {
		return ""
	}

	bin := filepath.Join(root, "runtime", "bin")
	if info, err := os.Stat(bin); err == nil && info.IsDir() {
		return bin
	}

	return ""
}

func (c *Config) addRuntimePath(env map[string]string) {
	if bin := c.runtimeBin(); bin != "" {
		env["PATH"] = bin + string(os.PathListSeparator) + os.Getenv("PATH")
	}
}
