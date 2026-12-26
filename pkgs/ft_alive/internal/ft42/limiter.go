package ft42

import (
	"context"
	"time"
)

// Limiter spaces out requests to at most a fixed rate. A token appears every
// 1/rate seconds; Wait blocks until one is available or the context is done.
type Limiter struct {
	ch chan struct{}
}

// NewLimiter starts a limiter at ratePerSec requests per second. Non-positive
// rates fall back to two per second.
func NewLimiter(ratePerSec float64) *Limiter {
	if ratePerSec <= 0 {
		ratePerSec = 2
	}
	l := &Limiter{ch: make(chan struct{}, 1)}
	interval := time.Duration(float64(time.Second) / ratePerSec)
	if interval <= 0 {
		interval = time.Millisecond
	}
	go func() {
		t := time.NewTicker(interval)
		defer t.Stop()
		for range t.C {
			select {
			case l.ch <- struct{}{}:
			default: // a token is already waiting; drop this tick
			}
		}
	}()
	return l
}

// Wait blocks until a token is free or ctx is cancelled.
func (l *Limiter) Wait(ctx context.Context) error {
	select {
	case <-l.ch:
		return nil
	case <-ctx.Done():
		return ctx.Err()
	}
}
