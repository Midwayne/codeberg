package run

import "strings"

const (
	searchControlURL   = "CODEBERG_SEARCH_CONTROL_URL"
	searchControlToken = "CODEBERG_SEARCH_CONTROL_TOKEN"
	updateControlURL   = "CODEBERG_UPDATE_CONTROL_URL"
	updateControlToken = "CODEBERG_UPDATE_CONTROL_TOKEN"
)

// Control settings belong to one launcher run. Only explicit overrides for
// the managed front end may supply them to a child.
func privateControlKey(key string) bool {
	switch key {
	case searchControlURL, searchControlToken,
		updateControlURL, updateControlToken:
		return true
	default:
		return false
	}
}

// mergeEnv removes inherited controls and replaces duplicate keys with overrides.
func mergeEnv(base []string, overrides map[string]string) []string {
	out := make([]string, 0, len(base)+len(overrides))

	for _, kv := range base {
		key, _, _ := strings.Cut(kv, "=")
		if _, replaced := overrides[key]; !replaced && !privateControlKey(key) {
			out = append(out, kv)
		}
	}

	for k, v := range overrides {
		out = append(out, k+"="+v)
	}
	return out
}
