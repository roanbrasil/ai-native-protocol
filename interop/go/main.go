// Loopback fixture. The parent test process closes stdin to end the server.
package main

import (
	"bufio"
	"encoding/binary"
	"fmt"
	"github.com/libp2p/go-libp2p"
	"github.com/libp2p/go-libp2p/core/network"
	"io"
	"os"
	"time"
)

func echo(s network.Stream) {
	defer s.Close()
	for {
		if err := s.SetDeadline(time.Now().Add(10 * time.Second)); err != nil {
			return
		}
		var n uint32
		if binary.Read(s, binary.BigEndian, &n) != nil {
			return
		}
		if n == 0 || n > 65536 {
			s.Reset()
			return
		}
		b := make([]byte, n)
		if _, err := io.ReadFull(s, b); err != nil {
			return
		}
		if binary.Write(s, binary.BigEndian, n) != nil {
			return
		}
		if _, err := s.Write(b); err != nil {
			return
		}
	}
}
func main() {
	h, err := libp2p.New(libp2p.ListenAddrStrings("/ip4/127.0.0.1/tcp/0", "/ip4/127.0.0.1/udp/0/quic-v1"), libp2p.DisableRelay())
	if err != nil {
		panic(err)
	}
	defer h.Close()
	h.SetStreamHandler("/example.org/echo/1", echo)
	h.SetStreamHandler("/ai-native/capabilities/0.1", func(s network.Stream) {
		defer s.Close()
		b := []byte(`{"bindings":["mcp@2025-11-25","a2a@1.0","kafka-value@1","chaski-payload@1"],"max_bytes":16384,"operation":"debate.decision","parent":"ai-native/0.1","profile":"ayllu/aap/0.1","supports":["thread","report-only","aap.tally"]}`)
		if binary.Write(s, binary.BigEndian, uint32(len(b))) == nil {
			s.Write(b)
		}
	})
	for _, addr := range h.Addrs() {
		fmt.Printf("%s/p2p/%s\n", addr, h.ID())
	}
	bufio.NewReader(os.Stdin).ReadByte()
}
