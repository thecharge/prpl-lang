// Linux loopback pressure run. Execute in a fresh directory.
package main

import (
	"compress/gzip"
	"encoding/json"
	"fmt"
	"net"
	"os"
	"os/exec"
	"sort"
	"strings"
	"time"
)

func check(err error) {
	if err != nil {
		panic(err)
	}
}

func rss(pid int) int {
	data, err := os.ReadFile(fmt.Sprintf("/proc/%d/status", pid))
	check(err)
	for _, line := range strings.Split(string(data), "\n") {
		if strings.HasPrefix(line, "VmRSS:") {
			var kib int
			_, err = fmt.Sscanf(line, "VmRSS: %d kB", &kib)
			check(err)
			return kib
		}
	}
	panic("missing VmRSS")
}

func sample(pid int, stop <-chan struct{}, done chan<- struct{}) {
	defer close(done)
	file, err := os.OpenFile("rss.csv", os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	check(err)
	defer file.Close()
	ticker := time.NewTicker(10 * time.Millisecond)
	defer ticker.Stop()
	for {
		select {
		case <-ticker.C:
			_, err = fmt.Fprintf(file, "%d,%d\n", now(), rss(pid))
			check(err)
		case <-stop:
			return
		}
	}
}

func gateway(binary, primary, backup string) (*exec.Cmd, string) {
	socket, err := net.Listen("tcp4", "127.0.0.1:0")
	check(err)
	address := socket.Addr().String()
	check(socket.Close())
	cmd := exec.Command(binary)
	cmd.Stderr = os.Stderr
	cmd.Env = append(os.Environ(), "GATEWAY_LISTEN="+address, "GATEWAY_PRIMARY="+primary,
		"GATEWAY_BACKUP="+backup, "GATEWAY_MAX_REQUESTS=0", "PRPL_OTEL_MODE=off")
	check(cmd.Start())
	for i := 0; i < 200; i++ {
		c, e := net.DialTimeout("tcp4", address, 50*time.Millisecond)
		if e == nil {
			c.Close()
			return cmd, address
		}
		time.Sleep(10 * time.Millisecond)
	}
	_ = cmd.Process.Kill()
	_ = cmd.Wait()
	panic("listener did not start")
}

func save(b *batch, pid int) {
	file, err := os.OpenFile(fmt.Sprintf("%d.json.gz", b.Base), os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	check(err)
	stream := gzip.NewWriter(file)
	check(json.NewEncoder(stream).Encode(b))
	check(stream.Close())
	check(file.Close())
	times := make([]int64, len(b.Results))
	for i, r := range b.Results {
		if r.Status != 200 || r.Error != "" {
			panic(fmt.Sprintf("failed call at %d: %+v", i, r))
		}
		times[i] = r.End - r.Start
	}
	sort.Slice(times, func(i, j int) bool { return times[i] < times[j] })
	fmt.Printf("base=%d clients=%d rate=%.1f p99=%.3fms rss=%dKiB\n", b.Base, b.Clients,
		float64(len(times))*1e9/float64(b.End-b.Begin), float64(times[len(times)*99/100-1])/1e6, rss(pid))
}

func run(binary string) {
	primary := launch("primary", "127.0.0.1:0")
	defer func() { primary.close() }()
	backup := launch("backup", "127.0.0.1:0")
	defer backup.close()
	cmd, address := gateway(binary, primary.address, backup.address)
	defer func() { _ = cmd.Process.Kill(); _ = cmd.Wait() }()
	pid := cmd.Process.Pid
	done, stop := make(chan struct{}), make(chan struct{})
	go sample(pid, stop, done)
	defer func() { close(stop); <-done }()
	for i, clients := range []int{100, 50, 100, 50, 100, 50, 100} {
		size := 50000
		if i == 0 {
			size = 10000
		}
		b := batch{Clients: clients, Base: 1000000 + i*100000, Results: make([]result, size)}
		b.run(address, nil)
		save(&b, pid)
	}
	for i := 0; i < 12; i++ {
		b := batch{Clients: 50, Base: i * 10000, Results: make([]result, 10000)}
		b.run(address, &primary)
		save(&b, pid)
	}
}

func main() {
	if len(os.Args) == 4 && os.Args[1] == "origin" {
		serve(os.Args[2], os.Args[3])
		return
	}
	if len(os.Args) != 2 {
		panic("pass the native gateway binary")
	}
	for _, p := range []string{"primary.log", "backup.log", "rss.csv"} {
		if _, err := os.Stat(p); !os.IsNotExist(err) {
			panic("require a new output directory")
		}
	}
	run(os.Args[1])
}
