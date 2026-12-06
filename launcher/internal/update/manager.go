package update

import (
	"context"
	"sync"
	"time"
)

// Install fetches, verifies, and activates one release, reporting progress
// between 0 and 1. A nil Install means this installation updates by hand.
type Install func(ctx context.Context, version string, progress func(float64)) error

// Manager checks for releases, downloads them in the background, and hands a
// restart request to the launcher once a newer release is installed.
type Manager struct {
	mu       sync.Mutex
	status   Status
	busy     bool
	latest   func(context.Context) string
	install  Install
	onChange func(Status)
	ctx      context.Context
	cancel   context.CancelFunc
	restart  chan struct{}
	once     sync.Once
	link     string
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

// Check starts one check (and download) unless one is running, an update is
// already installed, or this build does not take part in updates.
func (m *Manager) Check() Status {
	m.mu.Lock()
	idle := !m.busy && m.status.State != StateReady && m.status.State != StateUnsupported && m.ctx.Err() == nil
	m.busy = m.busy || idle
	m.mu.Unlock()

	if idle {
		m.publish(func(s *Status) { s.State, s.Message, s.Progress = StateChecking, "", 0 })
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

// Close cancels a running check or download; its staging files are removed.
func (m *Manager) Close() { m.cancel() }

func (m *Manager) run() {
	defer func() {
		m.mu.Lock()
		m.busy = false
		m.mu.Unlock()
	}()

	latest := m.latest(m.ctx)
	checked := time.Now().UTC().Format(time.RFC3339)
	switch {
	case m.ctx.Err() != nil:
		return
	case latest == "":
		m.fail("", checked, "Couldn't reach the release server. Check your connection and try again.")
	case !newerStableVersion(m.Status().Current, latest):
		m.publish(func(s *Status) { s.State, s.Latest, s.CheckedAt = StateCurrent, latest, checked })
	case m.install == nil:
		m.publish(func(s *Status) {
			s.State, s.Latest, s.NotesURL, s.CheckedAt = StateAvailable, latest, notesURL(latest), checked
		})
	default:
		m.download(latest, checked)
	}
}

func (m *Manager) download(latest, checked string) {
	m.publish(func(s *Status) {
		s.State, s.Latest, s.NotesURL, s.CheckedAt, s.Progress = StateDownloading, latest, notesURL(latest), checked, 0
	})

	err := m.install(m.ctx, latest, func(done float64) {
		m.publish(func(s *Status) { s.Progress = done })
	})
	if m.ctx.Err() != nil {
		return
	}

	if err != nil {
		m.fail(latest, checked, "Download failed: "+err.Error()+". The current version is kept.")

		return
	}

	m.publish(func(s *Status) { s.State, s.Progress = StateReady, 1 })
}

func (m *Manager) fail(latest, checked, message string) {
	m.publish(func(s *Status) {
		s.State, s.Latest, s.CheckedAt, s.Message, s.Progress = StateError, latest, checked, message, 0
	})
}

func (m *Manager) publish(change func(*Status)) {
	m.mu.Lock()
	change(&m.status)
	status, notify := m.status, m.onChange
	m.mu.Unlock()

	if notify != nil {
		notify(status)
	}
}
