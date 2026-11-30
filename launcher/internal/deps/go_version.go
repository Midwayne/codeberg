package deps

import (
	"fmt"
	"os/exec"
	"strconv"
	"strings"
)

// requiredGo is the `go` line of the launcher and daemon go.mod files.
const requiredGo = "1.27"

func hasSupportedGo() bool {
	goBin, err := exec.LookPath("go")
	return err == nil && CheckGo(goBin) == nil
}

// CheckGo verifies that goBin can build the modules: either it is new enough, or
// it may fetch the required toolchain itself. Distribution packages are often
// older and set GOTOOLCHAIN=local, which turns that fetch off.
func CheckGo(goBin string) error {
	output, err := exec.Command(goBin, "env", "GOVERSION", "GOTOOLCHAIN").Output()
	if err != nil {
		return fmt.Errorf("cannot check Go at %s: %w", goBin, err)
	}

	fields := strings.Fields(string(output))
	if len(fields) != 2 {
		return fmt.Errorf("cannot determine the Go version at %s", goBin)
	}

	if err := goSupports(fields[0], fields[1]); err != nil {
		return fmt.Errorf("%w (Go at %s). Install Go %s or newer from https://go.dev/dl/", err, goBin, requiredGo)
	}

	return nil
}

// goSupports reports whether a Go of `version` (e.g. "go1.22.2") with the given
// GOTOOLCHAIN setting ends up building with at least requiredGo.
func goSupports(version, toolchain string) error {
	if atLeast(version, requiredGo) {
		return nil
	}

	// "auto" and "<name>+auto" download the toolchain go.mod asks for.
	if toolchain == "auto" || strings.HasSuffix(toolchain, "+auto") {
		return nil
	}

	// An explicit pin such as "go1.27.4" or "go1.27.4+path" selects that toolchain.
	if name := strings.SplitN(toolchain, "+", 2)[0]; strings.HasPrefix(name, "go") && atLeast(name, requiredGo) {
		return nil
	}

	return fmt.Errorf("Codeberg needs Go %s or newer; found %s, and GOTOOLCHAIN=%s stops Go from fetching a newer toolchain", requiredGo, version, toolchain)
}

// atLeast compares the major.minor of a "go1.x[.y]" version against "1.y".
func atLeast(version, minimum string) bool {
	have, ok := majorMinor(strings.TrimPrefix(version, "go"))
	want, _ := majorMinor(minimum)

	return ok && (have[0] > want[0] || (have[0] == want[0] && have[1] >= want[1]))
}

func majorMinor(version string) ([2]int, bool) {
	parts := strings.SplitN(version, ".", 3)
	if len(parts) < 2 {
		return [2]int{}, false
	}

	major, errMajor := strconv.Atoi(parts[0])
	// Pre-releases such as "27rc1" still name their minor version first.
	minor, errMinor := strconv.Atoi(leadingDigits(parts[1]))

	return [2]int{major, minor}, errMajor == nil && errMinor == nil
}

func leadingDigits(s string) string {
	end := 0
	for end < len(s) && s[end] >= '0' && s[end] <= '9' {
		end++
	}

	return s[:end]
}
