package main

import (
	"context"
	"crypto/tls"
	"crypto/x509"
	an "github.com/roanbrasil/ai-native-protocol/sdk/go"
	"os"
	"strconv"
)

func main() {
	roots := x509.NewCertPool()
	pem, e := os.ReadFile(os.Args[1])
	if e != nil || !roots.AppendCertsFromPEM(pem) {
		panic("cert")
	}
	cfg := &tls.Config{RootCAs: roots}
	addr := "127.0.0.1:" + os.Args[2]
	c, _ := strconv.Atoi(os.Args[3])
	code := byte(c)
	ctx := context.Background()
	limit, e := an.Discover(ctx, addr, cfg, code)
	if e != nil {
		panic(e)
	}
	s, e := an.Connect(ctx, addr, cfg, code, true)
	if e != nil {
		panic(e)
	}
	defer s.Close()
	if limit != s.Limit() {
		panic("limit")
	}
	data, e := s.Receive(42)
	if e != nil {
		panic(e)
	}
	if e = s.Send(42, data); e != nil {
		panic(e)
	}
}
