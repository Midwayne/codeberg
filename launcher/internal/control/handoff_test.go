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

const fixtureAddress = "http://127.0.0.1:43105"

func TestUpdateInputUsesOnlyVersionPortAndToken(t *testing.T) {
	token := strings.Repeat("ab", 32)
	input, err := UpdateInput(fixtureAddress, token)
	if err != nil {
		t.Fatal(err)
	}

	data, err := io.ReadAll(input)
	if err != nil {
		t.Fatal(err)
	}

	var fields map[string]any
	if err := json.Unmarshal(data, &fields); err != nil {
		t.Fatal(err)
	}

	if len(fields) != 3 || fields["version"] != 1.0 || fields["port"] != 43105.0 || fields["token"] != token {
		t.Fatal("update handoff changed its wire format")
	}
}

func TestUpdateInputRejectsInvalidBridgesWithoutEchoingValues(t *testing.T) {
	token := strings.Repeat("ab", 32)
	for _, pair := range [][2]string{
		{"", token},
		{"http://localhost:43105", token},
		{"http://127.0.0.1:0", token},
		{"http://127.0.0.1:65536", token},
		{fixtureAddress + "/other", token},
		{fixtureAddress, token[:63]},
		{fixtureAddress, token[:63] + "z"},
	} {
		input, err := UpdateInput(pair[0], pair[1])
		if input != nil || err == nil || strings.Contains(err.Error(), pair[1]) {
			t.Fatal("invalid bridge was accepted or its token was exposed")
		}
	}
}

func TestUpdateInputWithRustReader(t *testing.T) {
	binary := os.Getenv("CODEBERG_TEST_UPDATE_READER")
	if binary == "" {
		t.Skip("build the offline update_compare example to exercise the pipe")
	}

	token := strings.Repeat("ab", 32)
	input, err := UpdateInput(fixtureAddress, token)
	if err != nil {
		t.Fatal(err)
	}

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	cmd := exec.CommandContext(ctx, binary, "--handoff")
	cmd.Env = []string{}
	cmd.Stdin = input

	output, err := cmd.CombinedOutput()
	if err != nil || string(output) != "accepted\n" {
		t.Fatal("offline reader failed or wrote unexpected output")
	}

	invalid := exec.CommandContext(ctx, binary, "--handoff")
	invalid.Env = []string{}
	invalid.Stdin = strings.NewReader(token)

	output, err = invalid.CombinedOutput()
	if err == nil || len(output) == 0 || strings.Contains(string(output), token) {
		t.Fatal("malformed input was accepted or mishandled")
	}
}
