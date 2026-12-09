//go:build windows

package ui

import (
	"os"
	"strconv"
	"syscall"
	"unsafe"
)

type coord struct{ x, y int16 }

type smallRect struct{ left, top, right, bottom int16 }

type consoleScreenBufferInfo struct {
	size              coord
	cursorPosition    coord
	attributes        uint16
	window            smallRect
	maximumWindowSize coord
}

// Size returns the console window size in characters, falling back to
// COLUMNS/LINES and then 80x24.
func Size() (width, height int) {
	width, height = 80, 24
	kernel32 := syscall.NewLazyDLL("kernel32.dll")
	getInfo := kernel32.NewProc("GetConsoleScreenBufferInfo")

	var info consoleScreenBufferInfo
	handle := syscall.Handle(os.Stdout.Fd())
	if r, _, _ := getInfo.Call(uintptr(handle), uintptr(unsafe.Pointer(&info))); r != 0 {
		w := int(info.window.right-info.window.left) + 1
		h := int(info.window.bottom-info.window.top) + 1
		if w > 0 && h > 0 {
			return w, h
		}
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
