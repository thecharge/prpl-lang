// Closed-loop HTTP/1.1 driver. One outstanding request per socket, no retries.
package main

import (
	"bufio"
	"fmt"
	"io"
	"net"
	"net/http"
	"strconv"
	"sync"
	"sync/atomic"
	"time"
)

type result struct {
	ID, Client                          int
	Start, End                          int64
	Status                              int
	Body, Upstream, Attempts, RequestID string
	Error                               string
}

type batch struct {
	Base, Clients                          int
	Begin, End, Stop, Down, Restart, Ready int64
	Results                                []result
}

var epoch = time.Now()

func now() int64 { return time.Since(epoch).Nanoseconds() }

func exchange(conn net.Conn, reader *bufio.Reader, row *result) error {
	if err := conn.SetDeadline(time.Now().Add(8 * time.Second)); err != nil {
		return err
	}
	id := strconv.Itoa(row.ID)
	wire := "GET /items/" + id + " HTTP/1.1\r\nHost: " + conn.RemoteAddr().String() + "\r\nConnection: keep-alive\r\n\r\n"
	if _, err := io.WriteString(conn, wire); err != nil {
		return err
	}
	resp, err := http.ReadResponse(reader, nil)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	body, err := io.ReadAll(io.LimitReader(resp.Body, 4097))
	if err != nil {
		return err
	}
	row.End = now()
	row.Body = string(body)
	row.Status = resp.StatusCode
	row.RequestID = resp.Header.Get("X-Request-Id")
	row.Upstream = resp.Header.Get("X-Gateway-Upstream")
	row.Attempts = resp.Header.Get("X-Gateway-Attempts")
	if resp.Close || resp.ContentLength != int64(len(body)) || len(body) > 4096 || resp.Header.Get("X-Private") != "" {
		return fmt.Errorf("invalid framing, leaked header or closed connection")
	}
	return nil
}

func (b *batch) client(id int, conn net.Conn, start <-chan struct{}, next *atomic.Int64, resume chan<- struct{}, ready <-chan struct{}) {
	defer conn.Close()
	reader := bufio.NewReader(conn)
	<-start
	for n := 0; n < len(b.Results)/b.Clients; n++ {
		i := int(next.Add(1) - 1)
		if i == 7000 && resume != nil {
			close(resume)
		}
		if i >= 9000 && ready != nil {
			<-ready
		}
		row := &b.Results[i]
		row.ID = b.Base + i
		row.Client = id
		row.Start = now()
		if err := exchange(conn, reader, row); err != nil {
			row.Error = err.Error()
			row.End = now()
			return
		}
	}
}

func (b *batch) run(address string, primary **origin) {
	var next atomic.Int64
	var wg sync.WaitGroup
	var resume, ready chan struct{}
	start := make(chan struct{})
	if primary != nil {
		resume = make(chan struct{})
		ready = make(chan struct{})
	}
	for id := 0; id < b.Clients; id++ {
		conn, err := net.DialTimeout("tcp", address, 3*time.Second)
		check(err)
		wg.Add(1)
		go func() {
			defer wg.Done()
			b.client(id, conn, start, &next, resume, ready)
		}()
	}
	b.Begin = now()
	close(start)
	if primary != nil {
		b.interrupt(primary, resume)
		close(ready)
	}
	wg.Wait()
	b.End = now()
}
