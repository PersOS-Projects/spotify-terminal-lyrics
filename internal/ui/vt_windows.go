//go:build windows

package ui

import (
	"os"
	"syscall"
	"unsafe"
)

// EnableVT turns on virtual terminal processing so ANSI escapes work in
// the classic Windows console (Windows Terminal already enables it).
func EnableVT() {
	const enableVirtualTerminalProcessing = 0x0004

	kernel32 := syscall.NewLazyDLL("kernel32.dll")
	getMode := kernel32.NewProc("GetConsoleMode")
	setMode := kernel32.NewProc("SetConsoleMode")

	handle := syscall.Handle(os.Stdout.Fd())
	var mode uint32
	if r, _, _ := getMode.Call(uintptr(handle), uintptr(unsafe.Pointer(&mode))); r == 0 {
		return
	}
	_, _, _ = setMode.Call(uintptr(handle), uintptr(mode|enableVirtualTerminalProcessing))
}
