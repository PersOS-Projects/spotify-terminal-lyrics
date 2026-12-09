//go:build !windows

package ui

// EnableVT is a no-op outside Windows.
func EnableVT() {}
