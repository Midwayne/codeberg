package deps

import (
	"os"
	"regexp"
	"testing"
)

func TestGoSupportsNewEnoughOrSelfUpgradingToolchains(t *testing.T) {
	cases := []struct {
		version, toolchain string
		ok                 bool
	}{
		{"go1.27.4", "local", true},
		{"go1.28rc1", "local", true},
		{"go2.0.0", "local", true},
		// A distribution Go that may not fetch the required toolchain cannot build the modules.
		{"go1.22.2", "local", false},
		{"go1.26.11", "local", false},
		{"go1.26.11", "path", false},
		{"go1.27rc1", "local", true},
		// Older Go that downloads the toolchain go.mod requires.
		{"go1.22.2", "auto", true},
		{"go1.22.2", "local+auto", true},
		{"go1.22.2", "go1.27.4", true},
		{"go1.22.2", "go1.26.0+path", false},
		{"devel", "local", false},
	}

	for _, c := range cases {
		if err := goSupports(c.version, c.toolchain); (err == nil) != c.ok {
			t.Errorf("goSupports(%q, %q) = %v, want ok=%v", c.version, c.toolchain, err, c.ok)
		}
	}
}

func TestRequiredGoMatchesTheModules(t *testing.T) {
	directive := regexp.MustCompile(`(?m)^go (\S+)$`)

	for _, path := range []string{"../../go.mod", "../../../daemon/go.mod"} {
		data, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}

		match := directive.FindSubmatch(data)
		if match == nil || string(match[1]) != requiredGo {
			t.Errorf("%s requires go %s; the launcher checks for %s", path, match, requiredGo)
		}
	}
}
