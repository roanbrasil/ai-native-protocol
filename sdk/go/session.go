package ainative

import (
	"bytes"
	"context"
	"crypto/tls"
	"encoding/binary"
	"encoding/json"
	"io"
	"net"
	"time"
	"unicode/utf8"
)

// Session has one reader and one writer. Close on protocol or I/O errors.
type Session struct {
	conn       net.Conn
	code       byte
	limit      int
	compressed bool
}

func (s *Session) Close() error { return s.conn.Close() }
func (s *Session) Limit() int   { return s.limit }

func offer(code byte, compression bool) map[string]any {
	p := [][3]string{{}, {"ayllu/aap/0.1", "debate.decision", "aap.tally"}, {"ai-native/live/0.1", "run.snapshot", "run.sequence"}, {"ai-native/offer/0.1", "service.offer", "offer.fixed-price"}}[code]
	max := 16384
	if code == 2 {
		max = 32768
	}
	return map[string]any{"version": 1, "code": code, "parent": "ai-native/0.1", "profile": p[0], "operation": p[1], "requires": []string{"thread", "report-only", p[2]}, "max_bytes": max, "zlib": compression}
}

func parseHello(data []byte, local map[string]any) (int, bool, error) {
	if !utf8.Valid(data) {
		return 0, false, invalid
	}
	d := json.NewDecoder(bytes.NewReader(data))
	d.UseNumber()
	if t, e := d.Token(); e != nil || t != json.Delim('{') {
		return 0, false, invalid
	}
	seen := map[string]bool{}
	limit := local["max_bytes"].(int)
	z := false
	for d.More() {
		t, e := d.Token()
		k, ok := t.(string)
		if e != nil || !ok || seen[k] || local[k] == nil {
			return 0, false, invalid
		}
		seen[k] = true
		var v any
		if d.Decode(&v) != nil {
			return 0, false, invalid
		}
		switch k {
		case "max_bytes":
			n, ok := v.(json.Number)
			if !ok {
				return 0, false, invalid
			}
			size, e := n.Int64()
			if e != nil || size < 1 || size > 65520 {
				return 0, false, invalid
			}
			if int(size) < limit {
				limit = int(size)
			}
		case "zlib":
			b, ok := v.(bool)
			if !ok {
				return 0, false, invalid
			}
			z = b && local[k].(bool)
		default:
			a, _ := json.Marshal(v)
			b, _ := json.Marshal(local[k])
			if !bytes.Equal(a, b) {
				return 0, false, invalid
			}
		}
	}
	if t, e := d.Token(); e != nil || t != json.Delim('}') || len(seen) != len(local) {
		return 0, false, invalid
	}
	if _, e := d.Token(); e != io.EOF {
		return 0, false, invalid
	}
	return limit, z, nil
}

// Connect verifies the server certificate and negotiates one profile.
func Connect(ctx context.Context, addr string, cfg *tls.Config, code byte, compression bool) (*Session, error) {
	if cfg == nil || cfg.InsecureSkipVerify || code < 1 || code > 3 {
		return nil, invalid
	}
	ctx, cancel := context.WithTimeout(ctx, 5*time.Second)
	defer cancel()
	c, e := (&tls.Dialer{Config: cfg}).DialContext(ctx, "tcp", addr)
	if e != nil {
		return nil, e
	}
	success := false
	defer func() {
		if !success {
			c.Close()
		}
	}()
	end, _ := ctx.Deadline()
	c.SetDeadline(end)
	local := offer(code, compression)
	data, _ := json.Marshal(local)
	var h [4]byte
	binary.BigEndian.PutUint32(h[:], uint32(len(data)))
	if _, e = c.Write(append(h[:], data...)); e != nil {
		return nil, e
	}
	if _, e = io.ReadFull(c, h[:]); e != nil {
		return nil, e
	}
	size := binary.BigEndian.Uint32(h[:])
	if size < 1 || size > 65536 {
		return nil, invalid
	}
	data = make([]byte, size)
	if _, e = io.ReadFull(c, data); e != nil {
		return nil, e
	}
	limit, z, e := parseHello(data, local)
	if e != nil {
		return nil, e
	}
	success = true
	return &Session{c, code, limit, z}, nil
}

func (s *Session) Send(channel uint32, data []byte) error {
	if len(data) > s.limit {
		return invalid
	}
	frame, e := Encode(s.code, channel, data, s.compressed)
	if e != nil {
		return e
	}
	s.conn.SetWriteDeadline(time.Now().Add(10 * time.Second))
	_, e = s.conn.Write(frame)
	return e
}
func (s *Session) Receive(channel uint32) ([]byte, error) {
	s.conn.SetReadDeadline(time.Now().Add(10 * time.Second))
	h := make([]byte, 16)
	if _, e := io.ReadFull(s.conn, h); e != nil {
		return nil, e
	}
	n, raw := binary.BigEndian.Uint32(h[8:]), binary.BigEndian.Uint32(h[12:])
	if n < 1 || n > raw || raw > uint32(s.limit) {
		return nil, invalid
	}
	frame := append(h, make([]byte, n)...)
	if _, e := io.ReadFull(s.conn, frame[16:]); e != nil {
		return nil, e
	}
	return Decode(s.code, channel, frame, s.compressed)
}
func Discover(ctx context.Context, addr string, cfg *tls.Config, code byte) (int, error) {
	s, e := Connect(ctx, addr, cfg, code, false)
	if e != nil {
		return 0, e
	}
	defer s.Close()
	return s.Limit(), nil
}
