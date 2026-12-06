package update

import (
	"context"
	"errors"
	"fmt"
	"io"
	"time"
)

// stallTimeout ends a download that receives nothing for this long. A slow
// connection keeps going for as long as it needs; a dead one fails.
var stallTimeout = time.Minute

var errStalled = errors.New("connection stalled")

// watchStall returns a context that is cancelled when touch is not called
// within stallTimeout. stop releases the watchdog.
func watchStall(parent context.Context) (ctx context.Context, touch, stop func()) {
	ctx, cancel := context.WithCancelCause(parent)

	cause := fmt.Errorf("%w: nothing received for %d seconds", errStalled, int(stallTimeout.Seconds()))
	timer := time.AfterFunc(stallTimeout, func() { cancel(cause) })

	touch = func() { timer.Reset(stallTimeout) }
	stop = func() {
		timer.Stop()
		cancel(nil)
	}

	return ctx, touch, stop
}

// stallCause reports a stall instead of the bare cancellation it caused.
func stallCause(ctx context.Context, err error) error {
	if cause := context.Cause(ctx); err != nil && errors.Is(cause, errStalled) {
		return cause
	}

	return err
}

// activityReader calls touch whenever data arrives.
type activityReader struct {
	r     io.Reader
	touch func()
}

func (a *activityReader) Read(buffer []byte) (int, error) {
	n, err := a.r.Read(buffer)
	if n > 0 {
		a.touch()
	}

	return n, err
}
