package control

import (
	"context"
	"encoding/json"
	"io"
	"os"
	"os/exec"
	"strings"
	"testing"
	"time"
)

func TestPairInputRejectsSharedOrInvalidEndpoints(t *testing.T) {
	search := Credentials{fixtureAddress, strings.Repeat("ab", 32)}
	for _, other := range []Credentials{
		{search.Address, strings.Repeat("cd", 32)},
		{"http://127.0.0.1:43106", search.Token},
		{"http://localhost:43106", strings.Repeat("cd", 32)},
		{"http://127.0.0.1:43106", "malformed"},
	} {
		for _, pair := range [][2]Credentials{{search, other}, {other, search}} {
			input, err := PairInput(pair[0], pair[1])
			if input != nil || err == nil || strings.Contains(err.Error(), other.Token) {
				t.Fatal("unsafe control pair")
			}
		}
	}
}

func TestPairInputPreservesControlIdentities(t *testing.T) {
	search := Credentials{fixtureAddress, strings.Repeat("ab", 32)}
	update := Credentials{"http://127.0.0.1:43106", strings.Repeat("cd", 32)}
	input, err := PairInput(search, update)
	if err != nil {
		t.Fatal(err)
	}

	data, err := io.ReadAll(input)
	if err != nil || len(data) > 256 {
		t.Fatal("invalid pair size")
	}

	var pair map[string]handoff
	if json.Unmarshal(data, &pair) != nil || pair["search"].Token != search.Token ||
		pair["search"].Port != 43105 || pair["update"].Token != update.Token || pair["update"].Port != 43106 {
		t.Fatal("control identities changed in transit")
	}

	t.Run("Rust reader", func(t *testing.T) {
		verifyPairReader(t, string(data), search, update)
	})
}

func verifyPairReader(t *testing.T, raw string, search, update Credentials) {
	t.Helper()

	binary := os.Getenv("CODEBERG_TEST_SEARCH_READER")
	if binary == "" {
		t.Skip("build managed_search_compare for the paired handoff")
	}

	for name, payload := range map[string]string{
		"valid":          raw,
		"same port":      strings.ReplaceAll(raw, "43106", "43105"),
		"same token":     strings.ReplaceAll(raw, update.Token, search.Token),
		"invalid token":  strings.ReplaceAll(raw, search.Token, strings.ToUpper(search.Token)),
		"wrong version":  strings.Replace(raw, `"version":1`, `"version":2`, 1),
		"invalid update": strings.ReplaceAll(raw, update.Token, strings.ToUpper(update.Token)),
		"one missing":    strings.Split(raw, `,"update":`)[0] + "}",
		"unknown field":  `{"host":"example.invalid",` + raw[1:],
		"duplicate":      strings.TrimSuffix(raw, "}") + "," + raw[1:],
		"unfinished":     raw[:len(raw)-1],
		"oversized":      raw + strings.Repeat(" ", 257-len(raw)),
	} {
		t.Run(name, func(t *testing.T) {
			checkPair(t, binary, payload, name == "valid")
		})
	}
}

func checkPair(t *testing.T, binary, payload string, valid bool) {
	t.Helper()

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	cmd := exec.CommandContext(ctx, binary, "--handoff")
	cmd.Env = []string{}
	cmd.Stdin = strings.NewReader(payload)
	output, err := cmd.CombinedOutput()

	if valid {
		if err != nil || string(output) != "accepted\n" {
			t.Fatal("offline pair was refused or disclosed private input")
		}
		return
	}

	if err == nil || string(output) != "Error: \"invalid control pair\"\n" {
		t.Fatal("invalid pair was accepted or emitted unexpected diagnostics")
	}
}
