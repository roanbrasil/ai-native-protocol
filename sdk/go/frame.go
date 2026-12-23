// Package ainative implements binary v1 framing for validated records.
package ainative

import (
	"bytes"
	"compress/zlib"
	"encoding/binary"
	"errors"
	"io"
)

var invalid = errors.New("invalid binary frame")

func valid(code byte, channel uint32, size uint32) bool {
	return code >= 1 && code <= 3 && channel > 0 && size > 0 && (size <= 16384 || code == 2 && size <= 32768)
}
func Encode(code byte, channel uint32, data []byte, compression bool) ([]byte, error) {
	if len(data) > 32768 || !valid(code, channel, uint32(len(data))) {
		return nil, invalid
	}
	body := data
	if compression && len(data) >= 256 {
		var b bytes.Buffer
		writer, err := zlib.NewWriterLevel(&b, zlib.BestSpeed)
		if err != nil {
			return nil, err
		}
		if _, err = writer.Write(data); err != nil {
			return nil, err
		}
		if err = writer.Close(); err != nil {
			return nil, err
		}
		if b.Len() < len(data) {
			code |= 128
			body = b.Bytes()
		}
	}
	out := make([]byte, 16+len(body))
	copy(out, []byte{'A', 'N', 1, code})
	binary.BigEndian.PutUint32(out[4:], channel)
	binary.BigEndian.PutUint32(out[8:], uint32(len(body)))
	binary.BigEndian.PutUint32(out[12:], uint32(len(data)))
	copy(out[16:], body)
	return out, nil
}

// Decode returns a view of frame when compression is off.
func Decode(code byte, channel uint32, frame []byte, compression bool) ([]byte, error) {
	if len(frame) <= 16 || len(frame) > 65536 {
		return nil, invalid
	}
	body := frame[16:]
	raw := binary.BigEndian.Uint32(frame[12:])
	if !valid(code, channel, raw) || string(frame[:3]) != "AN\x01" || frame[3]&127 != code || binary.BigEndian.Uint32(frame[4:]) != channel || binary.BigEndian.Uint32(frame[8:]) != uint32(len(body)) {
		return nil, invalid
	}
	if frame[3]&128 != 0 {
		if !compression || len(body) >= int(raw) {
			return nil, invalid
		}
		b := bytes.NewReader(body)
		reader, err := zlib.NewReader(b)
		if err != nil {
			return nil, err
		}
		defer reader.Close()
		body, err = io.ReadAll(io.LimitReader(reader, int64(raw)+1))
		if err != nil || b.Len() != 0 {
			return nil, invalid
		}
	}
	if len(body) != int(raw) {
		return nil, invalid
	}
	return body, nil
}
