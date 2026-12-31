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

// Credentials identifies one launcher-owned control server.
type Credentials struct {
	Address string
	Token   string
}

type handoff struct {
	Version int    `json:"version"`
	Port    uint16 `json:"port"`
	Token   string `json:"token"`
}

// UpdateInput preserves the original update-only wire format.
func UpdateInput(address, token string) (io.Reader, error) {
	update, err := Credentials{address, token}.handoff()
	if err != nil {
		return nil, err
	}

	return encode(update)
}

// PairInput names each versioned control explicitly for the offline reader.
func PairInput(search, update Credentials) (io.Reader, error) {
	searchInput, err := search.handoff()
	if err != nil {
		return nil, err
	}

	updateInput, err := update.handoff()
	if err != nil {
		return nil, err
	}

	if searchInput.Port == updateInput.Port || searchInput.Token == updateInput.Token {
		return nil, errors.New("control bridges require distinct ports and tokens")
	}

	return encode(map[string]handoff{"search": searchInput, "update": updateInput})
}

// The recipient selects loopback. No hostname or path crosses the pipe.
func (c Credentials) handoff() (handoff, error) {
	address, token := c.Address, c.Token
	endpoint, err := netip.ParseAddrPort(strings.TrimPrefix(address, "http://"))
	if err != nil || endpoint.Addr() != netip.MustParseAddr("127.0.0.1") ||
		endpoint.Port() == 0 || address != "http://"+endpoint.String() {
		return handoff{}, errors.New("invalid control bridge address")
	}

	if len(token) != 2*tokenBytes {
		return handoff{}, errors.New("invalid control bridge token")
	}

	if _, err := hex.DecodeString(token); err != nil || token != strings.ToLower(token) {
		return handoff{}, errors.New("invalid control bridge token")
	}

	return handoff{Version: 1, Port: endpoint.Port(), Token: token}, nil
}

func encode(value any) (io.Reader, error) {
	payload, err := json.Marshal(value)
	if err != nil {
		return nil, err
	}

	return bytes.NewReader(payload), nil
}
