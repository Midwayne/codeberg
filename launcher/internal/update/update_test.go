package update

import (
	"bytes"
	"context"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestNewerStableVersion(t *testing.T) {
	for _, tc := range []struct {
		current string
		latest  string
		want    bool
	}{
		{"v1.2.3", "v1.2.4", true},
		{"1.2.3", "v1.10.0", true},
		{"v1.9.9", "v2.0.0", true},
		{"v1.2.3", "v1.2.3", false},
		{"v2.0.0", "v1.9.9", false},
		{"v1.10.0", "v1.9.0", false},
		{"dev", "v1.2.4", false},
		{"v1.2.3-rc.1", "v1.2.4", false},
		{"v1.2.3", "v1.2.4-beta.1", false},
		{"v1.2.3", "v1.2.4+build", false},
		{"v1.2.3", "v1.2", false},
		{"v1.2.3", "v1.02.4", false},
		{"v1.2.3", "v1.2.999999999999999999999999", false},
		{"v1.2.3", "v1.2.4\nforged notice", false},
	} {
		t.Run(tc.current+"/"+tc.latest, func(t *testing.T) {
			if got := newerStableVersion(tc.current, tc.latest); got != tc.want {
				t.Fatalf("newerStableVersion(%q, %q) = %v", tc.current, tc.latest, got)
			}
		})
	}
}

func TestLatestReleaseFollowsRedirect(t *testing.T) {
	server := releaseServer(t, "v1.10.0", http.StatusOK)

	if got := latestRelease(context.Background(), server.Client(), server.URL+"/releases"); got != "v1.10.0" {
		t.Fatalf("latestRelease = %q, want v1.10.0", got)
	}
}

func TestLatestReleaseIgnoresFailedResponses(t *testing.T) {
	for _, status := range []int{http.StatusNotFound, http.StatusTooManyRequests, http.StatusInternalServerError} {
		t.Run(http.StatusText(status), func(t *testing.T) {
			server := releaseServer(t, "v1.2.4", status)

			if got := latestRelease(context.Background(), server.Client(), server.URL+"/releases"); got != "" {
				t.Fatalf("latestRelease = %q, want empty", got)
			}
		})
	}
}

func TestLatestReleaseIgnoresUnreachableServer(t *testing.T) {
	server := releaseServer(t, "v1.2.4", http.StatusOK)
	server.Close()

	if got := latestRelease(context.Background(), server.Client(), server.URL+"/releases"); got != "" {
		t.Fatalf("latestRelease = %q, want empty", got)
	}
}

func TestUnexpectedReleaseRedirectIsIgnored(t *testing.T) {
	for _, destination := range []string{
		"/another-repo/releases/tag/v1.2.4",
		"/releases/latest",
		"/releases/tag/v1.2.4?unexpected=true",
	} {
		t.Run(destination, func(t *testing.T) {
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.URL.Path == "/releases/latest" && destination != r.URL.Path {
					http.Redirect(w, r, destination, http.StatusFound)
					return
				}

				w.WriteHeader(http.StatusOK)
			}))
			t.Cleanup(server.Close)

			if got := latestRelease(context.Background(), server.Client(), server.URL+"/releases"); got != "" {
				t.Fatalf("latestRelease = %q, want empty", got)
			}
		})
	}
}

func TestNoticesAnnounceEachUpdateOnce(t *testing.T) {
	var out bytes.Buffer
	notify := Notices(&out)

	notify(Status{State: StateDownloading, Current: "v1.2.3", Latest: "v1.2.4"})
	notify(Status{State: StateReady, Current: "v1.2.3", Latest: "v1.2.4"})
	notify(Status{State: StateReady, Current: "v1.2.3", Latest: "v1.2.4"})

	if strings.Count(out.String(), "v1.2.4 is downloaded") != 1 {
		t.Fatalf("ready notice should print exactly once: %q", out.String())
	}

	out.Reset()
	notify(Status{State: StateAvailable, Current: "v1.2.3", Latest: "v1.2.5", Command: sourceCommand})

	if !strings.Contains(out.String(), "v1.2.3 → v1.2.5") || !strings.Contains(out.String(), sourceCommand) {
		t.Fatalf("manual notice missing versions or command: %q", out.String())
	}
}

func releaseServer(t *testing.T, tag string, status int) *httptest.Server {
	t.Helper()

	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodHead {
			t.Errorf("method = %s, want HEAD", r.Method)
		}
		if r.URL.Path == "/releases/latest" {
			http.Redirect(w, r, "/releases/tag/"+tag, http.StatusFound)
			return
		}

		w.WriteHeader(status)
	}))
	t.Cleanup(server.Close)

	return server
}
