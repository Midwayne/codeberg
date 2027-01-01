package run

import "io"

// bestEffort writes to a terminal that may have closed. A failed write is
// dropped, so the output keeps reaching the log.
type bestEffort struct{ w io.Writer }

func (b bestEffort) Write(p []byte) (int, error) {
	_, _ = b.w.Write(p)

	return len(p), nil
}
