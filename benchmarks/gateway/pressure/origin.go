// Both origins run out of process. Append the request ID before replying.
package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"net"
	"net/http"
	"os"
	"os/exec"
	"strconv"
	"strings"
	"time"
)

func serve(label, address string) {
	log, err := os.OpenFile(label+".log", os.O_APPEND|os.O_WRONLY|os.O_CREATE, 0600)
	check(err)
	listener, err := net.Listen("tcp4", address)
	check(err)
	fmt.Println(listener.Addr())
	server := http.Server{IdleTimeout: 30 * time.Second, ReadHeaderTimeout: 5 * time.Second}
	server.Handler = http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		path := r.URL.RequestURI()
		id := strings.TrimPrefix(path, "/items/")
		n, err := strconv.Atoi(id)
		if err != nil || r.Method != "GET" || id == path {
			panic("unexpected path")
		}
		if _, err := log.WriteString(id + "\n"); err != nil {
			panic(err)
		}
		if label == "primary" && n < 1000000 && n%10000 == 2000 {
			fmt.Println(id)
			<-r.Context().Done()
			return
		}
		payload, err := json.Marshal(struct {
			Upstream string `json:"upstream"`
			Path     string `json:"path"`
		}{label, path})
		check(err)
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		w.Header().Set("Content-Length", strconv.Itoa(len(payload)))
		w.Header().Set("X-Request-Id", id)
		w.Header().Set("X-Private", "local")
		_, _ = w.Write(payload)
	})
	check(server.Serve(listener))
}

type origin struct {
	proc    *exec.Cmd
	address string
	notice  chan string
}

func launch(label, address string) *origin {
	cmd := exec.Command(os.Args[0], "origin", label, address)
	cmd.Stderr = os.Stderr
	stdout, err := cmd.StdoutPipe()
	check(err)
	check(cmd.Start())
	o := &origin{proc: cmd, notice: make(chan string, 2)}
	go func() {
		in := bufio.NewScanner(stdout)
		for in.Scan() {
			o.notice <- in.Text()
		}
		close(o.notice)
	}()
	select {
	case o.address = <-o.notice:
		if o.address == "" {
			o.close()
			panic("origin did not bind")
		}
	case <-time.After(5 * time.Second):
		o.close()
		panic("origin timed out")
	}
	return o
}

func (o *origin) close() {
	if o.proc.ProcessState == nil {
		_ = o.proc.Process.Kill()
		_ = o.proc.Wait()
	}
}

func (b *batch) interrupt(current **origin, resume <-chan struct{}) {
	old := *current
	select {
	case held := <-old.notice:
		if held != strconv.Itoa(b.Base+2000) {
			panic("wrong held request")
		}
	case <-time.After(10 * time.Second):
		panic("origin did not hold the request")
	}
	b.Stop = now()
	old.close()
	b.Down = now()
	select {
	case <-resume:
	case <-time.After(10 * time.Second):
		panic("load stopped before recovery")
	}
	b.Restart = now()
	*current = launch("primary", old.address)
	b.Ready = now()
}
