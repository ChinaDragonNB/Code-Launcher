package main

import (
	"fmt"
	"log"
	"net/http"
)

func main() {
	http.HandleFunc("/", func(w http.ResponseWriter, r *http.Request) {
		log.Print(r.Method, " ", r.URL.Path)
		fmt.Fprintln(w, "公园天气（模拟）：晴间多云，23°C，微风。")
	})
	log.Print("Listening on http://127.0.0.1:18081")
	log.Fatal(http.ListenAndServe("127.0.0.1:18081", nil))
}
