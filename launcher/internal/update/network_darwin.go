package update

import (
	"strings"
	"syscall"
)

// networkFilesystems are macOS file system types shared between machines.
var networkFilesystems = []string{"nfs", "smbfs", "afpfs", "webdav", "cifs", "ftp", "macfuse", "osxfuse"}

// networkFilesystem reports whether dir is on a file system other machines
// may share, or cannot be checked.
var networkFilesystem = func(dir string) bool {
	var stat syscall.Statfs_t
	if err := syscall.Statfs(dir, &stat); err != nil {
		return true
	}

	var name strings.Builder
	for _, c := range stat.Fstypename {
		if c == 0 {
			break
		}

		name.WriteByte(byte(c))
	}

	for _, network := range networkFilesystems {
		if name.String() == network {
			return true
		}
	}

	return false
}
