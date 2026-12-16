// Karan's register in Go (chapter 13): no back room, no queue. Each of N
// goroutines writes register lines to a file of its own and waits for the
// disk after each one (f.Sync: fsync on Linux, F_FULLFSYNC on the Mac),
// the way chapter 7's loop did before it had workers. The question is
// what the runtime does with its threads while those goroutines wait.
//
//	karan-sync DIR GOROUTINES LINES   (LINES register lines each)
package main

import (
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"runtime/pprof"
	"strconv"
	"sync"
	"time"
)

const line = "Gudiya, 5 years, red frock, lost near ghat 3. " +
	"Her mother waits at the khoya-paaya tent.\n"

func main() {
	if len(os.Args) != 4 {
		fmt.Fprintln(os.Stderr, "usage: karan-sync DIR GOROUTINES LINES")
		os.Exit(2)
	}
	dir := os.Args[1]
	n, _ := strconv.Atoi(os.Args[2])
	lines, _ := strconv.Atoi(os.Args[3])
	threads := pprof.Lookup("threadcreate")
	before := threads.Count()
	start := time.Now()
	var wg sync.WaitGroup
	for k := 0; k < n; k++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			name := filepath.Join(dir, fmt.Sprintf("register-%d.txt", k))
			f, err := os.Create(name)
			if err != nil {
				panic(err)
			}
			defer f.Close()
			for range lines {
				if _, err := f.WriteString(line); err != nil {
					panic(err)
				}
				if err := f.Sync(); err != nil {
					panic(err)
				}
			}
		}()
	}
	wg.Wait()
	secs := time.Since(start).Seconds()
	fmt.Printf("karan-sync: %d goroutines, %d register lines each, "+
		"%d synced in %.3f s (%.1f a second); %d cores for Go code; "+
		"threads started: %d before, %d after\n",
		n, lines, n*lines, secs, float64(n*lines)/secs,
		runtime.GOMAXPROCS(0), before, threads.Count())
}
