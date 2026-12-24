// An extended Linux check. Reuse the normal client's request and recovery paths.
package main

import (
	"fmt"
	"os"
	"strings"
	"testing"
)

func TestMain(m *testing.M) {
	if len(os.Args) == 4 && os.Args[1] == "origin" {
		serve(os.Args[2], os.Args[3])
		return
	}
	os.Exit(m.Run())
}

func snapshot(pid, base int, file *os.File) {
	recordMaps(pid, base)
	rollup, err := os.ReadFile(fmt.Sprintf("/proc/%d/smaps_rollup", pid))
	check(err)
	var resident, anonymous, dirty int
	for _, line := range strings.Split(string(rollup), "\n") {
		_, _ = fmt.Sscanf(line, "Rss: %d kB", &resident)
		_, _ = fmt.Sscanf(line, "Anonymous: %d kB", &anonymous)
		_, _ = fmt.Sscanf(line, "Private_Dirty: %d kB", &dirty)
	}
	fds, err := os.ReadDir(fmt.Sprintf("/proc/%d/fd", pid))
	check(err)
	_, err = fmt.Fprintf(file, "%d,%d,%d,%d,%d,%d\n", base, now(), resident, anonymous, dirty, len(fds))
	check(err)
}

// Keep only sizes and a per-process index for live mappings. Never save addresses or paths.
func recordMaps(pid, base int) {
	data, err := os.ReadFile(fmt.Sprintf("/proc/%d/smaps", pid))
	check(err)
	out, err := os.OpenFile("regions.csv", os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0600)
	check(err)
	defer out.Close()
	index, size := 0, 0
	for _, line := range strings.Split(string(data), "\n") {
		if strings.HasPrefix(line, "Size:") {
			_, err = fmt.Sscanf(line, "Size: %d kB", &size)
			check(err)
			index++
		}
		if strings.HasPrefix(line, "Anonymous:") {
			var resident int
			_, err = fmt.Sscanf(line, "Anonymous: %d kB", &resident)
			check(err)
			if resident != 0 {
				_, err = fmt.Fprintf(out, "%d,%d,%d,%d\n", base, index, size, resident)
				check(err)
			}
		}
	}
}

func TestOutageSoak(t *testing.T) {
	binary := os.Getenv("PRPL_PRESSURE_GATEWAY")
	if binary == "" {
		t.Skip("requires a standalone gateway and an empty working directory")
	}
	file, err := os.OpenFile("rollup.csv", os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	check(err)
	defer file.Close()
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
	warm := batch{Clients: 100, Base: 1000000, Results: make([]result, 10000)}
	warm.run(address, nil)
	save(&warm, pid)
	snapshot(pid, warm.Base, file)
	for i := 0; i < 96; i++ {
		b := batch{Clients: 50, Base: i * 10000, Results: make([]result, 10000)}
		b.run(address, &primary)
		save(&b, pid)
		snapshot(pid, b.Base, file)
	}
}
