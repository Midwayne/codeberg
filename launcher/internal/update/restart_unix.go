//go:build unix

package update

import "syscall"

func execReplace(target, name string, args, env []string) error {
	return syscall.Exec(target, append([]string{name}, args...), env)
}
