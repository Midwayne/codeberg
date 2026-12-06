//go:build !darwin && !linux

package update

// networkFilesystem cannot tell on this system, so it assumes the directory
// may be shared and nothing is cleaned up.
var networkFilesystem = func(string) bool {
	return true
}
