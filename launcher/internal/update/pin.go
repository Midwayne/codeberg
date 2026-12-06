package update

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

// pinName records a version installed on purpose with the installer's
// CODEBERG_VERSION, as for a rollback. While it is there, Codeberg shows newer
// releases with the installer command instead of installing them; running the
// installer for the latest release removes it.
const pinName = ".pinned"

// updatesFor is how this installation updates: by itself through installer,
// or by hand, with a note saying why, while the user has pinned a version.
func updatesFor(installer *Installer) (Install, string) {
	if pinned := pinnedVersion(installer.Releases); pinned != "" {
		return nil, pinnedNote(pinned)
	}

	return installer.Install, ""
}

// pinnedVersion is the version the installer pinned in releases, or "".
func pinnedVersion(releases string) string {
	data, err := os.ReadFile(filepath.Join(releases, pinName))
	if err != nil {
		return ""
	}

	version := strings.TrimSpace(string(data))
	if _, ok := stableVersion(version); !ok {
		return ""
	}

	return version
}

// pinnedNote explains, next to a newer release, why it is not installed.
func pinnedNote(version string) string {
	return fmt.Sprintf("Codeberg stays on %s, the version you installed. To update, stop Codeberg, run this, then start it again.", version)
}

// pinnedError reports a pin the installer wrote after this launcher started,
// as when the user rolled back while it ran.
type pinnedError struct{ version string }

func (e pinnedError) Error() string {
	return "pinned to " + e.version
}

// checkPin fails with a pinnedError while releases holds a pin.
func checkPin(releases string) error {
	if version := pinnedVersion(releases); version != "" {
		return pinnedError{version}
	}

	return nil
}

// asPinned returns the pinned version an Install error reports, or "".
func asPinned(err error) string {
	var pin pinnedError
	if errors.As(err, &pin) {
		return pin.version
	}

	return ""
}
