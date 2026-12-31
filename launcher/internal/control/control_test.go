package control

import (
	"net/http"
	"sync/atomic"
	"testing"
)

func TestPrivateBridgeRejectsAmbiguousHeadersBeforeDispatch(t *testing.T) {
	var calls atomic.Int32
	server, err := Listen(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		calls.Add(1)
		w.WriteHeader(http.StatusNoContent)
	}))
	if err != nil {
		t.Fatal(err)
	}
	defer server.Close()

	bearer := "Bearer " + server.Token
	for _, test := range []struct {
		name        string
		credentials []string
		origins     []string
	}{
		{"bare token", []string{server.Token}, nil},
		{"duplicate credentials", []string{bearer, "Bearer other"}, nil},
		{"empty origin", []string{bearer}, []string{""}},
		{"multiple origins", []string{bearer}, []string{"", "https://example.invalid"}},
	} {
		t.Run(test.name, func(t *testing.T) {
			request, err := http.NewRequest(http.MethodGet, server.URL, nil)
			if err != nil {
				t.Fatal(err)
			}

			request.Header["Authorization"] = test.credentials
			request.Header["Origin"] = test.origins

			response, err := http.DefaultClient.Do(request)
			if err != nil {
				t.Fatal(err)
			}
			defer response.Body.Close()

			if response.StatusCode != http.StatusUnauthorized {
				t.Errorf("unexpected status %d", response.StatusCode)
			}
		})
	}

	if calls.Load() != 0 {
		t.Error("rejected requests reached the private handler")
	}
}
