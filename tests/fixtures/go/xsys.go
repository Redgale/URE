// golang.org/x/sys/unix and x/term, which know Linux by its processors.
package main

import (
	"fmt"
	"os"

	"golang.org/x/sys/unix"
	"golang.org/x/term"
)

func main() {
	var u unix.Utsname
	unix.Uname(&u)
	fmt.Println(unix.ByteSliceToString(u.Sysname[:]))
	var st unix.Stat_t
	fmt.Println(unix.Stat("/etc/passwd", &st) == nil && st.Size > 0, unix.Getpid() == os.Getpid())
	_, _, err := term.GetSize(0)
	fmt.Println(term.IsTerminal(0), err)
	b, err := unix.Mmap(-1, 0, 100000, unix.PROT_READ|unix.PROT_WRITE, unix.MAP_ANON|unix.MAP_PRIVATE)
	b[99999] = 7
	fmt.Println(len(b), err, unix.Munmap(b))
	fds, _ := unix.Socketpair(unix.AF_UNIX, unix.SOCK_STREAM, 0)
	f, _ := os.Open("/etc/passwd")
	unix.Sendmsg(fds[0], []byte("x"), unix.UnixRights(int(f.Fd())), nil, 0)
	oob, in := make([]byte, 64), make([]byte, 8)
	n, on, _, _, err := unix.Recvmsg(fds[1], in, oob, 0)
	ms, _ := unix.ParseSocketControlMessage(oob[:on])
	got, _ := unix.ParseUnixRights(&ms[0])
	fmt.Println(n, err, len(got))
}
