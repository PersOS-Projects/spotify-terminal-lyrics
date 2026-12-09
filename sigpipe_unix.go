//go:build !windows

package main

import (
	"os/signal"
	"syscall"
)

// ignoreSIGPIPE lets the app exit cleanly when its output is piped into a
// command that closes early (for example `stl lyrics ... | head`).
func ignoreSIGPIPE() {
	signal.Ignore(syscall.SIGPIPE)
}
