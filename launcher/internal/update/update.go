// Package update finds newer stable releases, downloads and verifies them in
// the background, and installs them beside the running release so the next
// start (or an in-app restart) uses the new version.
package update

import (
	"context"
	"net/http"
	"strings"
	"time"
)

const releasesURL = "https://github.com/Midwayne/codeberg/releases"
const checkTimeout = 10 * time.Second

// Latest returns a function that reports the newest published release tag,
// or "" when it cannot be determined.
func Latest() func(context.Context) string {
	client := &http.Client{Timeout: checkTimeout}

	return func(ctx context.Context) string {
		return latestRelease(ctx, client, releasesURL)
	}
}

func notesURL(version string) string {
	return releasesURL + "/tag/" + version
}

func latestRelease(ctx context.Context, client *http.Client, base string) string {
	req, err := http.NewRequestWithContext(ctx, http.MethodHead, base+"/latest", nil)
	if err != nil {
		return ""
	}
	req.Header.Set("User-Agent", "codeberg-update-check")

	response, err := client.Do(req)
	if err != nil {
		return ""
	}
	defer response.Body.Close()

	if response.StatusCode != http.StatusOK {
		return ""
	}

	// Resolve the same latest-release redirect used by the installer. Only
	// accept tags under this repository, never arbitrary redirect destinations.
	final := response.Request.URL
	prefix := base + "/tag/"
	if final.RawQuery != "" || final.Fragment != "" || !strings.HasPrefix(final.String(), prefix) {
		return ""
	}

	return strings.TrimPrefix(final.String(), prefix)
}
