package main

import (
	"bytes"
	"testing"
	"time"

	"github.com/libp2p/go-libp2p/core/network"
)

type scriptedStream struct {
	network.Stream
	input     *bytes.Reader
	output    bytes.Buffer
	deadlines []int
}

func (s *scriptedStream) Read(p []byte) (int, error)  { return s.input.Read(p) }
func (s *scriptedStream) Write(p []byte) (int, error) { return s.output.Write(p) }
func (s *scriptedStream) Close() error                { return nil }
func (s *scriptedStream) SetDeadline(_ time.Time) error {
	s.deadlines = append(s.deadlines, s.input.Len())
	return nil
}

func TestDeadlineRenewedBeforeEachFrame(t *testing.T) {
	frames := []byte{0, 0, 0, 1, 'A', 0, 0, 0, 2, 'B', 'C'}
	s := &scriptedStream{input: bytes.NewReader(frames)}
	echo(s)
	if !bytes.Equal(frames, s.output.Bytes()) {
		t.Fatal("echo changed frame bytes")
	}
	if len(s.deadlines) < 2 || s.deadlines[0] != len(frames) || s.deadlines[1] != 6 {
		t.Fatalf("remaining bytes at deadline renewal %v", s.deadlines)
	}
}
