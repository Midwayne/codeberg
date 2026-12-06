package update

// upToDate records a check that found nothing newer than the running release,
// or than the one already waiting for a restart.
func (m *Manager) upToDate(latest, checked string, ready bool) {
	m.publish(func(s *Status) {
		s.CheckedAt = checked
		if ready {
			return
		}

		s.State = StateCurrent
		s.Latest = latest
	})
}

// available reports a newer release that this installation updates by hand.
func (m *Manager) available(latest, checked string) {
	m.publish(func(s *Status) {
		s.State = StateAvailable
		s.Latest = latest
		s.NotesURL = notesURL(latest)
		s.CheckedAt = checked
		s.Message = m.note
	})
}

func (m *Manager) download(latest, checked string) {
	behind := m.Installed() != ""
	m.publish(func(s *Status) {
		s.CheckedAt = checked
		if behind {
			s.Next = latest

			return
		}

		s.State = StateDownloading
		s.Latest = latest
		s.NotesURL = notesURL(latest)
		s.Progress = 0
	})

	target, err := m.install(m.ctx, latest, func(done float64) {
		if !behind {
			m.publish(func(s *Status) { s.Progress = done })
		}
	})

	// A finished install has already moved the command link, so it is
	// recorded even when Close cancelled the download at the last moment.
	if err == nil {
		m.installed(latest, target)

		return
	}

	if pinned := asPinned(err); pinned != "" {
		m.pinned(latest, checked, pinned)

		return
	}

	if m.ctx.Err() == nil {
		m.downloadFailed(latest, checked, err)
	}
}

// pinned reports a newer release that waits because the user pinned a
// version while this launcher ran. A release it had ready is withdrawn, so
// Restart does not undo the rollback.
func (m *Manager) pinned(latest, checked, version string) {
	m.mu.Lock()
	if !m.restarting {
		m.ready = ""
		m.target = ""
	}
	m.mu.Unlock()

	m.publish(func(s *Status) {
		s.State = StateAvailable
		s.Latest = latest
		s.NotesURL = notesURL(latest)
		s.CheckedAt = checked
		s.Automatic = false
		s.Message = pinnedNote(version)
		s.Next = ""
	})
}

func (m *Manager) installed(latest, target string) {
	m.mu.Lock()
	frozen := m.restarting
	if !frozen {
		m.ready = latest
		m.target = target
	}
	m.mu.Unlock()

	// A restart is under way into the release it was asked for; this one
	// stays installed for the next start, but is no longer downloading.
	if frozen {
		m.publish(func(s *Status) { s.Next = "" })

		return
	}

	m.publish(func(s *Status) {
		s.State = StateReady
		s.Latest = latest
		s.NotesURL = notesURL(latest)
		s.Next = ""
		s.Progress = 1
	})

	// Only now is the new release the one a restart starts; the one it
	// replaces, and any older, can go. That can be slow, so it runs on its
	// own and the check finishes now; Close waits for it.
	if m.prune != nil && m.ctx.Err() == nil {
		m.work.Add(1)
		go func() {
			defer m.work.Done()

			m.prune(target)
		}()
	}
}

// downloadFailed reports the failure. When an earlier download is installed
// it stays on offer, and the message names the newer release that failed.
func (m *Manager) downloadFailed(latest, checked string, err error) {
	if m.Installed() == "" {
		m.fail(latest, checked, "Download failed: "+err.Error()+".")

		return
	}

	m.publish(func(s *Status) {
		s.Next = ""
		s.Message = "Couldn't download " + latest + ": " + err.Error() + "."
	})
}

func (m *Manager) fail(latest, checked, message string) {
	m.publish(func(s *Status) {
		s.State = StateError
		s.Latest = latest
		s.CheckedAt = checked
		s.Message = message
		s.Progress = 0
	})
}

func (m *Manager) publish(change func(*Status)) {
	m.mu.Lock()
	change(&m.status)
	status := m.status
	notify := m.onChange
	m.mu.Unlock()

	if notify != nil {
		notify(status)
	}
}
