package run

import (
	"fmt"
	"io"
	"os"
	"os/exec"
	"strconv"
	"sync"
	"time"

	"codeberg.org/codeberg/launcher/internal/config"
)

// startDaemon starts codeberg-d in standalone mode in its own process group,
// writing both of its output streams to out.
func startDaemon(artifacts config.Artifacts, root string, c *config.Config, out io.Writer, web webRuntime) (*exec.Cmd, error) {
	cmd := exec.Command(artifacts.DaemonBin)
	cmd.Dir = root

	env, err := configureStandaloneDaemon(cmd, artifacts, c, web)
	if err != nil {
		return nil, err
	}

	env["CODEBERG_RESOURCE_ROOT_PID"] = strconv.Itoa(os.Getpid())
	cmd.Env = mergeEnv(os.Environ(), env)

	// Same writer for both streams: os/exec then serializes Write calls for us.
	cmd.Stdout = out
	cmd.Stderr = out

	// Own process group so the terminal's Ctrl-C does not reach the daemon — we
	// manage its lifecycle explicitly.
	setDaemonProcessGroup(cmd)

	if err := cmd.Start(); err != nil {
		return nil, fmt.Errorf("starting daemon: %w", err)
	}

	return cmd, nil
}

// stopper returns the single, idempotent teardown: release the search service
// (cancelling an in-flight install), then signal the daemon to stop and force
// kill it if it overstays. exited closes once the daemon is gone.
func stopper(daemon *exec.Cmd, search interface{ Close() }, exited <-chan struct{}) func() {
	var once sync.Once

	return func() {
		once.Do(func() {
			search.Close()

			terminateDaemon(daemon)

			select {
			case <-exited:
			case <-time.After(5 * time.Second):
				killDaemon(daemon)
			}
		})
	}
}

// startupTee records backend output to the log unconditionally, and
// mirrors it to the terminal only while "live" — i.e. during a verbose startup,
// so developers see indexing/embedding progress before the browser UI starts.
type startupTee struct {
	mu   sync.Mutex
	log  io.Writer
	term io.Writer
	live bool
}

func newStartupTee(logw, termw io.Writer, live bool) *startupTee {
	return &startupTee{log: logw, term: termw, live: live}
}

func (t *startupTee) Write(p []byte) (int, error) {
	t.mu.Lock()
	defer t.mu.Unlock()

	if t.live {
		_, _ = t.term.Write(p)
	}

	return t.log.Write(p)
}

func (t *startupTee) stopLive() {
	t.mu.Lock()
	t.live = false
	t.mu.Unlock()
}
