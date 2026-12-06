package update

import (
	"os"
	"path/filepath"
	"sync"
	"time"
)

// leaseName is the file whose modification time says a launcher needs its
// release: the one it runs from, or one it will restart into. A lease is
// time-based, so it works whether or not the launcher's process can be seen,
// as from another container sharing the releases.
const leaseName = ".last-used"

// A lease protects a release from pruning for leaseTerm; launchers renew
// theirs every leaseRenewal while they run.
const (
	leaseTerm    = time.Hour
	leaseRenewal = 5 * time.Minute
)

// renewLease marks release as needed now. It fails on a release this user
// cannot write to, such as one unpacked with sudo.
func renewLease(release string) error {
	path := filepath.Join(release, leaseName)
	now := time.Now()

	if err := os.Chtimes(path, now, now); err == nil {
		return nil
	}

	return os.WriteFile(path, nil, 0o644)
}

// leased reports whether release's lease was renewed within leaseTerm of now.
func leased(release string, now time.Time) bool {
	info, err := os.Stat(filepath.Join(release, leaseName))

	return err == nil && now.Sub(info.ModTime()) < leaseTerm
}

// leaseSet renews this launcher's leases until it exits.
type leaseSet struct {
	mu      sync.Mutex
	running string
	pending string
	once    sync.Once
}

// leases is this process's lease set; KeepLeases starts it.
var leases = &leaseSet{}

// KeepLeases leases the installed release this launcher runs from, and keeps
// renewing it, so another instance does not prune it while this one starts.
// Call it first thing; it does nothing outside an installer-managed release.
func KeepLeases() {
	leases.start(executable(), leaseRenewal)
}

func (l *leaseSet) start(exe string, every time.Duration) {
	l.once.Do(func() {
		root := releaseRoot(exe)
		if root == "" || filepath.Base(root) != "releases" {
			return
		}

		l.mu.Lock()
		l.running = releaseOf(exe)
		l.mu.Unlock()

		l.renew()
		go func() {
			for range time.Tick(every) {
				l.renew()
			}
		}()
	})
}

// restartInto leases release, which a restart will start, in place of any
// earlier one.
func (l *leaseSet) restartInto(release string) {
	l.mu.Lock()
	l.pending = release
	l.mu.Unlock()

	l.renew()
}

func (l *leaseSet) renew() {
	l.mu.Lock()
	running, pending := l.running, l.pending
	l.mu.Unlock()

	for _, release := range []string{running, pending} {
		if release != "" {
			_ = renewLease(release)
		}
	}
}
