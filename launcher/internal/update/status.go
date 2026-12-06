package update

// Update states reported to the browser UI.
const (
	StateUnsupported = "unsupported" // development or prerelease build: no checks
	StateIdle        = "idle"        // not checked yet
	StateChecking    = "checking"
	StateCurrent     = "current"     // newest release is installed
	StateAvailable   = "available"   // newer release; this install updates by hand
	StateDownloading = "downloading" // fetching and verifying a newer release
	StateReady       = "ready"       // installed; used by the next start or a restart
	StateError       = "error"
)

// Status is the launcher's update state as the browser UI shows it.
type Status struct {
	State     string  `json:"state"`
	Current   string  `json:"current"`
	Latest    string  `json:"latest,omitempty"`
	Progress  float64 `json:"progress,omitempty"`
	Automatic bool    `json:"automatic"`
	NotesURL  string  `json:"notesUrl,omitempty"`
	Command   string  `json:"command,omitempty"`
	Message   string  `json:"message,omitempty"`
	CheckedAt string  `json:"checkedAt,omitempty"`

	// While an update is ready: a check is running, or a newer release is
	// downloading to replace it. The ready one stays available to restart.
	Checking bool   `json:"checking,omitempty"`
	Next     string `json:"next,omitempty"`
}
