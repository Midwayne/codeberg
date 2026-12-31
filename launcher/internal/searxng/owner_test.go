package searxng

import (
	"bufio"
	"context"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"codeberg.org/codeberg/launcher/internal/control"
)

type heldService struct {
	stopping chan struct{}
	release  chan struct{}
	ctx      context.Context
}

func (s *heldService) URL() string {
	return "http://127.0.0.1:1"
}

func (s *heldService) Stop() {
	close(s.stopping)
	select {
	case <-s.release:
	case <-s.ctx.Done():
	}
}

func TestRustSettingsOwnerWaitsForSearchShutdown(t *testing.T) {
	binary := os.Getenv("CODEBERG_TEST_SEARCH_READER")
	if binary == "" {
		t.Skip("build managed_search_compare for the disposable settings owner")
	}

	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	service := &heldService{make(chan struct{}), make(chan struct{}), ctx}
	var starts atomic.Int32
	controller := NewController(func(context.Context) (ManagedService, error) {
		starts.Add(1)
		return service, nil
	})

	server, err := ListenControl(controller)
	if err != nil {
		cancel()
		t.Fatal(err)
	}
	defer func() {
		cancel()
		server.Close()
	}()

	var updates atomic.Int32
	trap := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		updates.Add(1)
	}))
	defer trap.Close()

	input, err := control.PairInput(
		control.Credentials{Address: server.URL, Token: server.Token},
		control.Credentials{Address: trap.URL, Token: strings.Repeat("ac", 32)},
	)
	if err != nil {
		t.Fatal(err)
	}

	cmd := exec.CommandContext(ctx, binary, "--cycle")
	cmd.Env = []string{}
	cmd.Stdin = input
	pipe, err := cmd.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err = cmd.Start(); err != nil {
		t.Fatal(err)
	}

	output := bufio.NewScanner(pipe)
	queued := output.Scan() && output.Text() == "queued"
	if queued {
		select {
		case <-service.stopping:
			close(service.release)
		case <-ctx.Done():
			queued = false
		}
	}

	finished := output.Scan() && output.Text() == "disabled" && !output.Scan()
	if err := cmd.Wait(); err != nil || output.Err() != nil || !queued || !finished {
		t.Fatal("settings owner failed the held shutdown sequence")
	}

	if starts.Load() != 1 || updates.Load() != 0 || controller.Current().Status != "disabled" {
		t.Fatal("unexpected worker lifecycle or update contact")
	}
}
