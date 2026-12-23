package main

import (
	an "github.com/roanbrasil/ai-native-protocol/sdk/go"
	"io"
	"os"
)

func main() {
	body, err := io.ReadAll(io.LimitReader(os.Stdin, 65537))
	if err != nil {
		os.Exit(1)
	}
	f := an.Encode
	if os.Args[1] == "unpack" {
		f = an.Decode
	}
	out, err := f(os.Args[2][0]-'0', 42, body, os.Args[3] == "zlib")
	if err != nil {
		os.Exit(1)
	}
	os.Stdout.Write(out)
}
