package update

import (
	"context"
	"sync"
	"time"
)

// Install fetches, verifies, and activates one release, reporting progress
// between 0 and 1. It returns the activated release's launcher. A nil Install
// means this installation updates by hand.
type Install func(ctx context.Context, version string, progress func(float64)) (string, error)

// Manager checks for releases, downloads them in the background, and hands a
// restart request to the launcher once a newer release is installed.
type Manager struct {
	mu       sync.Mutex
	status   Status
	busy     bool
	work     sync.WaitGroup
	latest   func(context.Context) string
	install  Install
	onChange func(Status)
	ctx      context.Context
	cancel   context.CancelFunc
	restart  chan struct{}
	once     sync.Once
	link     string
	ready    string
	target   string

	// restarting freezes ready and target once a restart is requested, so a
	// download finishing during shutdown cannot change what starts.
	restarting bool

	// prune removes releases older than a newly installed target, if set.
	prune func(target string)

	// note explains why a newer release is updated by hand, if it is not
	// the usual reason: this installation cannot update itself.
	note string
}

// NewManager reports on current. command is shown when install is nil.
func NewManager(current string, latest func(context.Context) string, install Install, command string) *Manager {
	ctx, cancel := context.WithCancel(context.Background())

	state := StateIdle
	if _, ok := stableVersion(current); !ok {
		state = StateUnsupported
	}

	return &Manager{
		status:  Status{State: state, Current: current, Automatic: install != nil, Command: command},
		latest:  latest,
		install: install,
		ctx:     ctx,
		cancel:  cancel,
		restart: make(chan struct{}),
	}
}

// OnChange is called after every state change, outside the manager's lock.
func (m *Manager) OnChange(notify func(Status)) {
	m.mu.Lock()
	m.onChange = notify
	m.mu.Unlock()
}

// Status returns a copy of the current state.
func (m *Manager) Status() Status {
	m.mu.Lock()
	defer m.mu.Unlock()

	return m.status
}

// Check starts one check (and download) unless one is running or this build
// does not take part in updates. While an update waits for a restart the
// state stays ready, so the restart stays on offer; Checking and Next report
// the check and any newer download.
func (m *Manager) Check() Status {
	m.mu.Lock()
	start := !m.busy && m.status.State != StateUnsupported && m.ctx.Err() == nil
	quiet := m.status.State == StateReady
	if start {
		m.busy = true
		m.work.Add(1)
	}
	m.mu.Unlock()

	if start {
		m.publish(func(s *Status) {
			s.Message = ""
			if quiet {
				s.Checking = true

				return
			}

			s.State = StateChecking
			s.Progress = 0
		})
	}

	if start {
		go m.run()
	}

	return m.Status()
}

// Every checks now and then after each interval until Close.
func (m *Manager) Every(interval time.Duration) {
	go func() {
		ticker := time.NewTicker(interval)
		defer ticker.Stop()

		for {
			m.Check()

			select {
			case <-m.ctx.Done():
				return
			case <-ticker.C:
			}
		}
	}()
}

// Close cancels a running check, download, or cleanup and waits for it to
// stop, so staging files are removed before the launcher exits.
func (m *Manager) Close() {
	m.mu.Lock()
	m.cancel()
	m.mu.Unlock()

	m.work.Wait()
}

// Installed is the version that a restart starts, or "" before one is ready.
func (m *Manager) Installed() string {
	m.mu.Lock()
	defer m.mu.Unlock()

	return m.ready
}

func (m *Manager) run() {
	defer m.finish()

	latest := m.latest(m.ctx)
	checked := time.Now().UTC().Format(time.RFC3339)
	ready := m.Installed()

	baseline := m.Status().Current
	if ready != "" {
		baseline = ready
	}

	switch {
	case m.ctx.Err() != nil:
		return
	case latest == "" && ready != "":
		m.publish(func(s *Status) { s.Message = "Couldn't reach the release server." })
	case latest == "":
		m.fail("", checked, "Couldn't reach the release server.")
	case !newerStableVersion(baseline, latest):
		m.upToDate(latest, checked, ready != "")
	case m.install == nil:
		m.available(latest, checked)
	default:
		m.download(latest, checked)
	}
}

func (m *Manager) finish() {
	m.publish(func(s *Status) { s.Checking = false })

	m.mu.Lock()
	m.busy = false
	m.mu.Unlock()

	m.work.Done()
}
