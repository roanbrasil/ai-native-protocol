package main

import (
	"context"
	"crypto/tls"
	"crypto/x509"
	an "github.com/roanbrasil/ai-native-protocol/sdk/go"
	"os"
	"strings"
)

func must(ok bool) {
	if !ok {
		panic("market check failed")
	}
}
func main() {
	args := os.Args[1:]
	cert, e := tls.LoadX509KeyPair(args[0], args[1])
	must(e == nil)
	roots := x509.NewCertPool()
	pem, e := os.ReadFile(args[2])
	must(e == nil && roots.AppendCertsFromPEM(pem))
	p := an.Provider{Name: "north", Address: "127.0.0.1:" + args[3], Fingerprint: args[4], TLS: &tls.Config{RootCAs: roots, Certificates: []tls.Certificate{cert}}}
	bad := p
	bad.Name = "wrong"
	bad.Fingerprint = strings.Repeat("0", 64)
	ctx := context.Background()
	cursor := an.Checkpoints{Helper: args[5], Database: args[6], Validator: args[7], Principal: "source"}
	data, e := os.ReadFile(args[8])
	must(e == nil)
	n, e := cursor.Pending(ctx, data)
	must(e == nil && n == 1)
	n, e = cursor.Acknowledge(ctx, data)
	must(e == nil && n == 1)
	n, e = cursor.Pending(ctx, data)
	must(e == nil && n == 0)
	matches, failed, e := an.FindProviders(ctx, []an.Provider{p, bad}, "java", 5)
	must(e == nil && len(matches) == 1 && matches[0].Price == 5 && len(failed) == 1 && failed[0] == "wrong")
	bad.Name = p.Name
	_, e = bad.Quote(ctx, "go-pin", "java", 5)
	must(e != nil)
	q, e := p.Quote(ctx, "go-1", "java", 5)
	must(e == nil)
	_, e = p.Accept(ctx, q, 4)
	must(e != nil)
	q, e = p.Counter(ctx, q, 1)
	must(e == nil && q.Price == 3)
	done := make(chan bool, 2)
	for i := 0; i < 2; i++ {
		go func() { id, e := p.Accept(ctx, q, 5); done <- e == nil && id == q.ID }()
	}
	must(<-done && <-done)
}
