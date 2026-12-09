//go:build linux || darwin || freebsd || netbsd || openbsd || dragonfly

package ui

import (
	"os"
	"strconv"
	"syscall"
	"unsafe"
)

type winsize struct {
	rows, cols, xpixel, ypixel uint16
}

// Size returns the terminal size in characters, falling back to COLUMNS/LINES
// and then 80x24 when it cannot be detected.
func Size() (width, height int) {
	width, height = 80, 24
	var ws winsize
	if _, _, errno := syscall.Syscall(syscall.SYS_IOCTL, os.Stdout.Fd(),
		uintptr(syscall.TIOCGWINSZ), uintptr(unsafe.Pointer(&ws))); errno == 0 {
		if ws.cols > 0 {
			width = int(ws.cols)
		}
		if ws.rows > 0 {
			height = int(ws.rows)
		}
		return width, height
	}
	if s := os.Getenv("COLUMNS"); s != "" {
		if n, err := strconv.Atoi(s); err == nil && n > 0 {
			width = n
		}
	}
	if s := os.Getenv("LINES"); s != "" {
		if n, err := strconv.Atoi(s); err == nil && n > 0 {
			height = n
		}
	}
	return width, height
}
