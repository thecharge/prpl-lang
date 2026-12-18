// The native reference uses the standard Go HTTP path dispatcher.
package main

import (
	"fmt"
	"log"
	"net/http"
	"os"
	"strconv"
)

func item(w http.ResponseWriter, r *http.Request) {
	index := 1
	if _, err := strconv.ParseUint(r.PathValue("id"), 10, 64); err != nil {
		index = 2
	}
	fmt.Fprintf(w, "%d %s", index, r.URL.Path)
}

func main() {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /items/new", func(w http.ResponseWriter, r *http.Request) { fmt.Fprint(w, "0 ", r.URL.Path) })
	mux.HandleFunc("GET /items/{id}", item)
	mux.HandleFunc("GET /healthz", func(w http.ResponseWriter, r *http.Request) { fmt.Fprint(w, "3 ", r.URL.Path) })
	mux.HandleFunc("/", func(w http.ResponseWriter, r *http.Request) { w.WriteHeader(404); fmt.Fprint(w, r.URL.Path) })
	log.Fatal(http.ListenAndServe(os.Args[1], mux))
}
