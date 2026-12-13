// Closed-loop, loopback-only client. A batch counts only after every byte matches.
package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"os"
	"strconv"
	"sync"
	"sync/atomic"
	"time"
)

const request = "GET /ping HTTP/1.1\r\nHost: localhost\r\n\r\n"
const response = "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nContent-Type: text/plain\r\n\r\npong"
const clients = 4

func check(err error) {
	if err != nil {
		panic(err)
	}
}

func main() {
	depth, err := strconv.Atoi(os.Args[1])
	check(err)
	seconds, err := strconv.Atoi(os.Args[2])
	check(err)
	if (depth != 1 && depth != 32) || seconds < 1 || seconds > 120 {
		panic("invalid workload")
	}
	payload := bytes.Repeat([]byte(request), depth)
	oracle := bytes.Repeat([]byte(response), depth)
	start := make(chan struct{})
	var ready, done sync.WaitGroup
	var total atomic.Int64
	var end time.Time
	ready.Add(clients)
	done.Add(clients)
	for i := 0; i < clients; i++ {
		go func() {
			defer done.Done()
			conn, e := net.DialTimeout("tcp", "127.0.0.1:18082", 3*time.Second)
			check(e)
			defer conn.Close()
			check(conn.SetDeadline(time.Now().Add(time.Duration(seconds+8) * time.Second)))
			buf := make([]byte, len(oracle))
			round := func() {
				n, e := conn.Write(payload)
				check(e)
				if n != len(payload) {
					panic("short write")
				}
				_, e = io.ReadFull(conn, buf)
				check(e)
				if !bytes.Equal(buf, oracle) {
					panic(fmt.Sprintf("unexpected response %q", buf[:len(response)]))
				}
			}
			warm := time.Now().Add(time.Second)
			for time.Now().Before(warm) {
				round()
			}
			ready.Done()
			<-start
			for time.Now().Before(end) {
				round()
				total.Add(int64(depth))
			}
		}()
	}
	ready.Wait()
	begin := time.Now()
	end = begin.Add(time.Duration(seconds) * time.Second)
	close(start)
	var samples, times []int64
	for i := 1; i < seconds; i++ {
		time.Sleep(time.Until(begin.Add(time.Duration(i) * time.Second)))
		samples = append(samples, total.Load())
		times = append(times, time.Since(begin).Nanoseconds())
	}
	done.Wait()
	elapsed := time.Since(begin).Nanoseconds()
	samples = append(samples, total.Load())
	check(json.NewEncoder(os.Stdout).Encode(map[string]any{
		"verified": total.Load(), "elapsed_ns": elapsed, "cumulative": samples, "times_ns": append(times, elapsed),
		"request": request, "response": response, "connections": clients, "depth": depth,
	}))
}
