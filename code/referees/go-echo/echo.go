// The referee for chapter 13: the shortest Go echo server we could write
// that a reader would recognise. One goroutine per phone, and a Read that
// looks as if it waits, the way chapter 1's server did. Underneath, the
// runtime's netpoller waits for every phone in one kqueue or epoll.
//
//	go-echo [PORT [PORTS]]   (127.0.0.1, port 2390, 1 port; PORTS ports
//	                          from PORT up, for more than one port's worth
//	                          of phones from one address)
//
// Once a second it prints what it holds: phones, goroutines, the threads
// the runtime has started, and its memory as the runtime counts it.
package main

import (
	"fmt"
	"net"
	"os"
	"runtime"
	"runtime/pprof"
	"strconv"
	"sync/atomic"
	"time"
)

var phones atomic.Int64

func main() {
	port, ports := 2390, 1
	if len(os.Args) > 1 {
		port, _ = strconv.Atoi(os.Args[1])
	}
	if len(os.Args) > 2 {
		ports, _ = strconv.Atoi(os.Args[2])
	}
	for k := 0; k < ports; k++ {
		ln, err := net.Listen("tcp", fmt.Sprintf("127.0.0.1:%d", port+k))
		if err != nil {
			fmt.Fprintln(os.Stderr, "go echo:", err)
			os.Exit(1)
		}
		go answer(ln)
	}
	fmt.Printf("go echo: listening on 127.0.0.1:%d, %d port(s), %s\n",
		port, ports, runtime.Version())
	report()
}

// answer takes every phone that calls one port and gives it a goroutine.
func answer(ln net.Listener) {
	for {
		c, err := ln.Accept()
		if err != nil {
			fmt.Fprintln(os.Stderr, "go echo:", err)
			continue
		}
		go echo(c)
	}
}

// echo is one phone's whole life: read, write back, until it hangs up.
func echo(c net.Conn) {
	phones.Add(1)
	defer func() { c.Close(); phones.Add(-1) }()
	buf := make([]byte, 128)
	for {
		n, err := c.Read(buf)
		if err != nil {
			return
		}
		if _, err := c.Write(buf[:n]); err != nil {
			return
		}
	}
}

// report prints, once a second, what the server holds. ReadMemStats
// stops the program for a moment; once a second it does not matter here.
func report() {
	threads := pprof.Lookup("threadcreate")
	var m runtime.MemStats
	for {
		time.Sleep(time.Second)
		runtime.ReadMemStats(&m)
		fmt.Printf("go echo: phones %d, goroutines %d, threads started %d; "+
			"stacks %d KiB, heap %d KiB in %d objects, from the system "+
			"%d KiB\n", phones.Load(), runtime.NumGoroutine(),
			threads.Count(), m.StackInuse/1024, m.HeapInuse/1024,
			m.HeapObjects, m.Sys/1024)
	}
}
