package update

import (
	"context"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"
)

func TestFetchFailsWhenTheDownloadStalls(t *testing.T) {
	previous := stallTimeout
	stallTimeout = 100 * time.Millisecond
	t.Cleanup(func() { stallTimeout = previous })

	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Length", "1000")
		_, _ = w.Write([]byte("partial"))
		w.(http.Flusher).Flush()

		<-r.Context().Done()
	}))
	defer server.Close()

	err := fetch(context.Background(), server.Client(), server.URL, io.Discard, nil)
	if !errors.Is(err, errStalled) {
		t.Fatalf("fetch = %v, want a stall", err)
	}
}

func TestFetchKeepsASlowDownloadThatKeepsArriving(t *testing.T) {
	previous := stallTimeout
	stallTimeout = 100 * time.Millisecond
	t.Cleanup(func() { stallTimeout = previous })

	// Five chunks 60ms apart take longer than the stall timeout in total.
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		for range 5 {
			_, _ = w.Write([]byte("chunk"))
			w.(http.Flusher).Flush()
			time.Sleep(60 * time.Millisecond)
		}
	}))
	defer server.Close()

	if err := fetch(context.Background(), server.Client(), server.URL, io.Discard, nil); err != nil {
		t.Fatalf("slow download failed: %v", err)
	}
}
