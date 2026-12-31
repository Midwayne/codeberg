package control

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"net/netip"
	"strings"
)

type updateHandoff struct {
	Version int    `json:"version"`
	Port    uint16 `json:"port"`
	Token   string `json:"token"`
}

// UpdateInput prepares one bounded stdin payload for the offline reader.
// The recipient always selects loopback. No hostname or path crosses the pipe.
func UpdateInput(address, token string) (io.Reader, error) {
	endpoint, err := netip.ParseAddrPort(strings.TrimPrefix(address, "http://"))
	if err != nil || endpoint.Addr() != netip.MustParseAddr("127.0.0.1") ||
		endpoint.Port() == 0 || address != "http://"+endpoint.String() {
		return nil, errors.New("invalid update bridge address")
	}

	if len(token) != 2*tokenBytes {
		return nil, errors.New("invalid update bridge token")
	}

	if _, err := hex.DecodeString(token); err != nil || token != strings.ToLower(token) {
		return nil, errors.New("invalid update bridge token")
	}

	payload, err := json.Marshal(updateHandoff{Version: 1, Port: endpoint.Port(), Token: token})
	if err != nil {
		return nil, err
	}

	return bytes.NewReader(payload), nil
}
