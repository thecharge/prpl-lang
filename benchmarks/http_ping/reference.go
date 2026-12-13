// Independent Go net/http comparator. Same route, status, headers and body on the wire.
package main

import (
	"io"
	"log"
	"net/http"
	"time"
)

func main() {
	server := http.Server{Addr: "127.0.0.1:18082", ReadHeaderTimeout: 5 * time.Second,
		IdleTimeout: 5 * time.Second, Handler: http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			w.Header()["Date"] = nil
			w.Header().Set("Content-Type", "text/plain")
			if r.Method != "GET" || r.RequestURI != "/ping" {
				w.Header().Set("Content-Length", "9")
				w.WriteHeader(404)
				io.WriteString(w, "not found")
				return
			}
			w.Header().Set("Content-Length", "4")
			io.WriteString(w, "pong")
		})}
	log.Fatal(server.ListenAndServe())
}
