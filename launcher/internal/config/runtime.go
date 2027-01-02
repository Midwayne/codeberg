package config

import (
	"os"
	"path/filepath"
)

func (c *Config) runtimeBin() string {
	root, prebuilt := c.ResolveRoot()
	if !prebuilt {
		return ""
	}

	bin := filepath.Join(root, "bin")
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
