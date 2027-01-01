//go:build windows

package run

import "os"

func absorbBrokenPipes() {}

func interruptSignal() os.Signal {
	return os.Interrupt
}

func terminationSignals() []os.Signal {
	return nil
}
