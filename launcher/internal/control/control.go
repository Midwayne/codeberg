// Package control serves private loopback bridges between the launcher and the
// browser server it starts. Each bridge has a random bearer token that is
// passed only through the child process environment, and rejects any request
// that carries an Origin header so a web page cannot reach it.
package control

import (
	"crypto/rand"
	"crypto/subtle"
	"encoding/hex"
	"net"
	"net/http"
	"strings"
	"time"
)

const tokenBytes = 32

// Server is one authenticated loopback bridge.
type Server struct {
	URL    string
	Token  string
	server *http.Server
}

// Listen serves handler on a random loopback port behind the token check.
func Listen(handler http.Handler) (*Server, error) {
	secret := make([]byte, tokenBytes)
	if _, err := rand.Read(secret); err != nil {
		return nil, err
	}

	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		return nil, err
	}

	control := &Server{URL: "http://" + listener.Addr().String(), Token: hex.EncodeToString(secret)}
	control.server = &http.Server{Handler: control.authorize(handler), ReadHeaderTimeout: 5 * time.Second}

	go func() { _ = control.server.Serve(listener) }()

	return control, nil
}

// Close stops accepting requests.
func (s *Server) Close() {
	_ = s.server.Close()
}

func (s *Server) authorize(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if !s.authorized(r.Header) {
			http.Error(w, "unauthorized", http.StatusUnauthorized)

			return
		}

		next.ServeHTTP(w, r)
	})
}

func (s *Server) authorized(headers http.Header) bool {
	credentials := headers.Values("Authorization")
	if len(credentials) != 1 || len(headers.Values("Origin")) != 0 {
		return false
	}

	token, bearer := strings.CutPrefix(credentials[0], "Bearer ")

	return bearer && subtle.ConstantTimeCompare([]byte(token), []byte(s.Token)) == 1
}
