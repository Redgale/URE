// What Go programs ask of the system. Prints the same as on Linux (../all.txt), run as `all one two` in a new folder.
package main

import (
	"bufio"
	"bytes"
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/sha256"
	"crypto/tls"
	"crypto/x509"
	"crypto/x509/pkix"
	"embed"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"log/slog"
	"maps"
	"math/big"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"os/signal"
	"os/user"
	"path/filepath"
	"reflect"
	"regexp"
	"runtime"
	"runtime/debug"
	"slices"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"text/template"
	"time"
	"unsafe"
)

//go:embed all.go
var own embed.FS

func check(err error) {
	if err != nil {
		panic(err)
	}
}
func part(name string, f func()) {
	fmt.Println("--", name)
	defer func() {
		if r := recover(); r != nil {
			fmt.Println("panic:", r)
		}
	}()
	f()
}

type shape interface{ Area() float64 }
type square struct{ Side float64 `json:"side"` }

func (s square) Area() float64 { return s.Side * s.Side }

func sum[T int | float64](v ...T) (t T) {
	for _, x := range v {
		t += x
	}
	return
}

func main() {
	if len(os.Args) > 1 && os.Args[1] == "child" {
		in, _ := io.ReadAll(os.Stdin)
		fmt.Printf("child %s %q %s\n", strings.Join(os.Args[2:], ","), in, os.Getenv("GIVEN"))
		fmt.Fprintln(os.Stderr, "to standard error")
		os.Exit(7)
	}
	part("language", func() {
		fmt.Println(runtime.GOOS, os.Args[1:], sum(1, 2, 3), sum(1.5, 2), square{3}.Area(), unsafe.Sizeof(uintptr(0)))
		var s shape
		defer func() { fmt.Println("recovered:", recover()) }()
		fmt.Println(s.Area())
	})
	part("goroutines", func() {
		var wg sync.WaitGroup
		var n atomic.Int64
		c := make(chan int)
		for i := range 1000 {
			wg.Go(func() { time.Sleep(time.Duration(i%5) * time.Millisecond); n.Add(int64(i)); c <- i })
		}
		go func() { wg.Wait(); close(c) }()
		t := 0
		for v := range c {
			t += v
		}
		fmt.Println(n.Load(), t)
		ctx, stop := context.WithTimeout(context.Background(), 30*time.Millisecond)
		defer stop()
		select {
		case <-ctx.Done():
			fmt.Println(ctx.Err())
		case <-time.After(5 * time.Second):
			fmt.Println("late")
		}
	})
	part("one that computes lets others run", func() {
		var stop atomic.Bool
		time.AfterFunc(50*time.Millisecond, func() { stop.Store(true) })
		var keep [][]byte
		for n := 0; !stop.Load(); n++ {
			keep = append(keep[:n%100:n%100], make([]byte, 1000))
		}
		fmt.Println("stopped", len(keep) >= 0)
	})
	part("files", func() {
		check(os.MkdirAll("d/e", 0o755))
		check(os.WriteFile("d/a.txt", []byte("first\nsecond\n"), 0o640))
		check(os.Symlink("a.txt", "d/link"))
		check(os.Link("d/a.txt", "d/hard"))
		check(os.Chmod("d/hard", 0o600))
		at := time.Date(2020, 1, 2, 3, 4, 5, 0, time.UTC)
		check(os.Chtimes("d/a.txt", at, at))
		filepath.WalkDir("d", func(p string, e fs.DirEntry, err error) error {
			i, err := e.Info()
			check(err)
			if e.IsDir() {
				fmt.Println(p, i.Mode())
			} else {
				fmt.Println(p, i.Mode(), i.Size(), i.Mode().IsRegular() && i.ModTime().Equal(at))
			}
			return nil
		})
		st, err := os.Stat("d/link")
		sys := st.Sys().(*syscall.Stat_t)
		fmt.Println(st.Mode(), err, sys.Nlink, sys.Uid == uint32(os.Getuid()), sys.Blksize)
		f, err := os.OpenFile("d/a.txt", os.O_RDWR|os.O_APPEND, 0)
		check(err)
		f.WriteString("third\n")
		n, err := f.Seek(6, io.SeekStart)
		b := make([]byte, 6)
		f.Read(b)
		m, e2 := f.ReadAt(b[:2], 1)
		fmt.Printf("%d %v %q %d %v\n", n, err, b, m, e2)
		check(f.Truncate(5))
		check(f.Sync())
		f.Close()
		_, err = f.Write(nil)
		fmt.Println(err)
		_, err = os.Open("d/none")
		fmt.Println(err, errors.Is(err, fs.ErrNotExist))
		fmt.Println(os.Remove("d"), os.Mkdir("d", 0o755))
		check(os.Rename("d/hard", "d/e/moved"))
		t, _ := os.Readlink("d/link")
		es, _ := os.ReadDir("d")
		fmt.Println(t, len(es))
		root, err := os.OpenRoot("d")
		check(err)
		_, err = root.Open("../../etc/passwd")
		fmt.Println(err)
		data, err := root.ReadFile("a.txt")
		fmt.Printf("%q %v\n", data, err)
		check(os.CopyFS("copy", os.DirFS("d/e")))
		check(os.RemoveAll("d"))
		_, err = os.Stat("d")
		fmt.Println(err)
		tmp, err := os.CreateTemp("", "x*.txt")
		check(err)
		fmt.Println(filepath.Dir(tmp.Name()), os.Remove(tmp.Name()))
	})
	part("memory of files", func() {
		f, _ := os.Create("map")
		f.WriteString("0123456789")
		m, err := syscall.Mmap(int(f.Fd()), 0, 10, syscall.PROT_READ|syscall.PROT_WRITE, syscall.MAP_SHARED)
		fmt.Printf("%q %v\n", m, err)
		copy(m[3:], "abc")
		check(syscall.Munmap(m))
		d, _ := os.ReadFile("map")
		fmt.Printf("%q\n", d)
	})
	part("programs", func() {
		self, err := os.Executable()
		check(err)
		c := exec.Command(self, "child", "a b", "c")
		c.Stdin, c.Env = strings.NewReader("input"), append(os.Environ(), "GIVEN=value")
		var out, e bytes.Buffer
		c.Stdout, c.Stderr = &out, &e
		err = c.Run()
		fmt.Printf("%s%s%v %d\n", &out, &e, err, c.ProcessState.ExitCode())
		_, err = exec.Command("no-such-program").Output()
		fmt.Println(err)
		_, err = exec.Command("/etc/passwd").Output()
		fmt.Println(err)
		o, err := exec.Command("sh", "-c", "kill -9 $$").CombinedOutput()
		fmt.Println(len(o), err)
		ctx, stop := context.WithTimeout(context.Background(), 100*time.Millisecond)
		defer stop()
		t := time.Now()
		err = exec.CommandContext(ctx, "sleep", "20").Run()
		fmt.Println(err, time.Since(t) < 10*time.Second)
		c = exec.Command("cat")
		w, _ := c.StdinPipe()
		r, _ := c.StdoutPipe()
		check(c.Start())
		s := bufio.NewScanner(r)
		for i := range 3 {
			fmt.Fprintln(w, "line", i)
			s.Scan()
			fmt.Println(s.Text())
		}
		w.Close()
		fmt.Println(c.Wait())
		var wg sync.WaitGroup
		var ok atomic.Int32
		for range 8 {
			wg.Go(func() {
				if exec.Command("sh", "-c", "exit 0").Run() == nil {
					ok.Add(1)
				}
			})
		}
		wg.Wait()
		fmt.Println(ok.Load())
		c = exec.Command("pwd")
		c.Dir = "/"
		c.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
		o, err = c.Output()
		fmt.Printf("%q %v\n", o, err)
	})
	part("signals", func() {
		c := make(chan os.Signal, 4)
		signal.Notify(c, syscall.SIGUSR1, syscall.SIGTERM)
		me, _ := os.FindProcess(os.Getpid())
		for _, s := range []syscall.Signal{syscall.SIGUSR1, syscall.SIGTERM} {
			check(me.Signal(s))
			fmt.Println(<-c)
		}
		signal.Reset(syscall.SIGTERM)
		signal.Ignore(syscall.SIGUSR2)
		check(me.Signal(syscall.SIGUSR2))
		fmt.Println(signal.Ignored(syscall.SIGUSR2), len(c))
		ctx, stop := signal.NotifyContext(context.Background(), syscall.SIGHUP)
		me.Signal(syscall.SIGHUP)
		<-ctx.Done()
		stop()
		fmt.Println(ctx.Err())
		r, w, _ := os.Pipe()
		r.Close()
		_, err := w.Write([]byte("x"))
		fmt.Println(err)
	})
	part("network", func() {
		l, err := net.Listen("tcp", "127.0.0.1:0")
		check(err)
		go func() {
			for {
				c, err := l.Accept()
				if err != nil {
					return
				}
				go func() { defer c.Close(); io.Copy(c, c) }()
			}
		}()
		c, err := net.Dial("tcp", l.Addr().String())
		check(err)
		fmt.Fprint(c, "echo")
		c.(*net.TCPConn).CloseWrite()
		b, err := io.ReadAll(c)
		fmt.Printf("%q %v\n", b, err)
		c, _ = net.Dial("tcp", l.Addr().String())
		c.SetReadDeadline(time.Now().Add(20 * time.Millisecond))
		_, err = c.Read(make([]byte, 1))
		fmt.Println(errors.Is(err, os.ErrDeadlineExceeded))
		l.Close()
		u, err := net.ListenPacket("udp", "127.0.0.1:0")
		check(err)
		v, _ := net.Dial("udp", u.LocalAddr().String())
		v.Write([]byte("datagram"))
		b = make([]byte, 100)
		n, _, err := u.ReadFrom(b)
		fmt.Printf("%q %v\n", b[:n], err)
		x, err := net.Listen("unix", "sock")
		check(err)
		go func() { c, _ := x.Accept(); fmt.Fprintf(c, "over a path"); c.Close() }()
		c, err = net.Dial("unix", "sock")
		check(err)
		b, _ = io.ReadAll(c)
		fmt.Printf("%q\n", b)
		x.Close()
		_, err = os.Stat("sock")
		fmt.Println(os.IsNotExist(err))
		_, err = net.Dial("tcp", "127.0.0.1:1")
		fmt.Println(err)
		a, err := net.LookupHost("localhost")
		fmt.Println(slices.Contains(a, "127.0.0.1"), err)
	})
	part("web", func() {
		h := http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			b, _ := io.ReadAll(r.Body)
			w.Header().Set("X-Path", r.URL.Path)
			fmt.Fprintf(w, "%s %s %s", r.Method, r.Proto, b)
		})
		s := httptest.NewServer(h)
		r, err := http.Post(s.URL+"/some/where", "text/plain", strings.NewReader("body"))
		check(err)
		b, _ := io.ReadAll(r.Body)
		fmt.Println(r.Status, r.Header.Get("X-Path"), string(b))
		s.Close()
		s = httptest.NewUnstartedServer(h)
		s.EnableHTTP2 = true
		s.StartTLS()
		r, err = s.Client().Get(s.URL)
		check(err)
		b, _ = io.ReadAll(r.Body)
		fmt.Println(r.Status, string(b), r.TLS.Version == tls.VersionTLS13)
		r.Body.Close()
		s.Close()
	})
	part("the library", func() {
		var q square
		check(json.Unmarshal([]byte(`{"side": 2.5}`), &q))
		b, _ := json.Marshal(map[string]any{"b": []int{1, 2}, "a": q})
		fmt.Println(string(b), reflect.TypeOf(q).Field(0).Tag)
		fmt.Println(regexp.MustCompile(`(\w+)@(\w+)`).ReplaceAllString("me@here", "$2 at $1"))
		template.Must(template.New("").Parse("{{range .}}<{{.}}>{{end}}\n")).Execute(os.Stdout, []string{"x", "y"})
		fmt.Printf("%x\n", sha256.Sum256([]byte("abc")))
		fmt.Println(new(big.Int).Exp(big.NewInt(3), big.NewInt(200), nil))
		k, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
		check(err)
		t := x509.Certificate{SerialNumber: big.NewInt(1), Subject: pkix.Name{CommonName: "ure"}, NotAfter: time.Now().Add(time.Hour)}
		d, err := x509.CreateCertificate(rand.Reader, &t, &t, &k.PublicKey, k)
		check(err)
		c, err := x509.ParseCertificate(d)
		fmt.Println(c.Subject, err)
		z, err := time.LoadLocation("Europe/Paris")
		check(err)
		fmt.Println(time.Unix(1750000000, 0).In(z))
		src, _ := own.ReadFile("all.go")
		fmt.Println(bytes.Contains(src, []byte("go:embed")), slices.Sorted(maps.Keys(map[string]int{"b": 1, "a": 2})))
		slog.New(slog.NewTextHandler(os.Stdout, &slog.HandlerOptions{ReplaceAttr: func(_ []string, a slog.Attr) slog.Attr {
			if a.Key == "time" {
				return slog.Attr{}
			}
			return a
		}})).Info("logged", "n", 1)
	})
	part("the runtime", func() {
		var m runtime.MemStats
		big := make([]byte, 50<<20)
		big[1] = 1
		runtime.GC()
		runtime.ReadMemStats(&m)
		fmt.Println(m.NumGC > 0, m.Sys > 50<<20)
		big = nil
		debug.FreeOSMemory()
		var f func(int) int
		f = func(n int) int {
			if n == 0 {
				return 0
			}
			var pad [100]byte
			pad[n%100] = 1
			return f(n-1) + int(pad[n%100])
		}
		fmt.Println(f(100000))
		_, file, line, ok := runtime.Caller(0)
		fmt.Println(filepath.Base(file), line > 0, ok, strings.Contains(string(debug.Stack()), "main.main"))
		u, err := user.Current()
		fmt.Println(u.Uid == fmt.Sprint(os.Getuid()), err)
		_, err = os.Hostname()
		wd, e2 := os.Getwd()
		fmt.Println(err, wd != "", e2)
		os.Setenv("SET", "x y")
		os.Unsetenv("GONE")
		fmt.Println(os.ExpandEnv("$SET-${GONE}"))
		os.Stdout.Sync()
	})
	go func() { panic(fmt.Errorf("the end: %w", fs.ErrClosed)) }()
	select {}
}
