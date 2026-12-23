package ainative

import (
	"context"
	"crypto/sha256"
	"crypto/tls"
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"regexp"
	"sort"
	"time"
)

const marketProtocol = "ai-native/market/0.1"
const maxAmount = 1<<53 - 1

var marketID = regexp.MustCompile("^[a-zA-Z0-9_.:-]{1,128}$")
var marketError = errors.New("invalid or rejected market exchange")

// Provider identifies an authorized endpoint. TLS must include a client certificate.
type Provider struct {
	Name, Address, Fingerprint string
	TLS                        *tls.Config
}
type Quote struct {
	ID         string `json:"id"`
	Agent      string `json:"agent"`
	Request    string `json:"request_id"`
	Capability string `json:"capability"`
	Price      uint64 `json:"usd_cents"`
	Duration   uint64 `json:"duration_ms"`
	Expires    uint64 `json:"expires_at"`
}
type Candidate struct {
	Agent string
	Price uint64
}

func (p Provider) call(ctx context.Context, msg any) (map[string]json.RawMessage, error) {
	if p.TLS == nil || p.TLS.InsecureSkipVerify || !marketID.MatchString(p.Name) {
		return nil, marketError
	}
	ctx, cancel := context.WithTimeout(ctx, 5*time.Second)
	defer cancel()
	conn, e := (&tls.Dialer{Config: p.TLS}).DialContext(ctx, "tcp", p.Address)
	if e != nil {
		return nil, e
	}
	defer conn.Close()
	deadline, _ := ctx.Deadline()
	conn.SetDeadline(deadline)
	leaf := conn.(*tls.Conn).ConnectionState().PeerCertificates[0]
	if fmt.Sprintf("%x", sha256.Sum256(leaf.Raw)) != p.Fingerprint {
		return nil, marketError
	}
	b, e := json.Marshal([]any{marketProtocol, msg})
	if e != nil || len(b) > 65536 {
		return nil, marketError
	}
	var h [4]byte
	binary.BigEndian.PutUint32(h[:], uint32(len(b)))
	if _, e = conn.Write(append(h[:], b...)); e != nil {
		return nil, e
	}
	if _, e = io.ReadFull(conn, h[:]); e != nil {
		return nil, e
	}
	n := binary.BigEndian.Uint32(h[:])
	if n == 0 || n > 65536 {
		return nil, marketError
	}
	b = make([]byte, n)
	if _, e = io.ReadFull(conn, b); e != nil {
		return nil, e
	}
	var pair []json.RawMessage
	var protocol string
	var obj map[string]json.RawMessage
	if json.Unmarshal(b, &pair) != nil || len(pair) != 2 || json.Unmarshal(pair[0], &protocol) != nil || protocol != marketProtocol || json.Unmarshal(pair[1], &obj) != nil || obj == nil || obj["error"] != nil {
		return nil, marketError
	}
	return obj, nil
}

// FindProviders performs a fresh query per peer. Failures are reported separately.
func FindProviders(ctx context.Context, peers []Provider, capability string, budget uint64) ([]Candidate, []string, error) {
	if !marketID.MatchString(capability) || budget > maxAmount || len(peers) > 64 {
		return nil, nil, marketError
	}
	seen := map[string]bool{}
	for _, p := range peers {
		if seen[p.Name] {
			return nil, nil, marketError
		}
		seen[p.Name] = true
	}
	type result struct {
		p      Provider
		prices map[string]*uint64
	}
	replies := make(chan result, len(peers))
	for _, p := range peers {
		go func(p Provider) {
			obj, e := p.call(ctx, map[string]string{"op": "list"})
			var name string
			var prices map[string]*uint64
			if e != nil || json.Unmarshal(obj["agent"], &name) != nil || name != p.Name || json.Unmarshal(obj["prices"], &prices) != nil || len(prices) > 128 {
				prices = nil
			}
			for key, v := range prices {
				if !marketID.MatchString(key) || v == nil || *v > maxAmount {
					prices = nil
					break
				}
			}
			replies <- result{p, prices}
		}(p)
	}
	var matches []Candidate
	var failed []string
	for range peers {
		r := <-replies
		if r.prices == nil {
			failed = append(failed, r.p.Name)
		} else if v := r.prices[capability]; v != nil && *v <= budget {
			matches = append(matches, Candidate{r.p.Name, *v})
		}
	}
	sort.Strings(failed)
	sort.Slice(matches, func(i, j int) bool {
		a, b := matches[i], matches[j]
		return a.Price < b.Price || a.Price == b.Price && a.Agent < b.Agent
	})
	return matches, failed, nil
}

func (p Provider) Quote(ctx context.Context, request, capability string, budget uint64) (Quote, error) {
	var q Quote
	if !marketID.MatchString(request) || !marketID.MatchString(capability) || budget > maxAmount {
		return q, marketError
	}
	obj, e := p.call(ctx, map[string]string{"op": "quote", "request_id": request, "capability": capability})
	if e != nil {
		return q, e
	}
	return p.validateQuote(obj, request, capability, budget)
}

func (p Provider) Counter(ctx context.Context, prior Quote, bid uint64) (Quote, error) {
	if prior.Agent != p.Name || bid >= prior.Price || prior.Price > maxAmount || !marketID.MatchString(prior.ID) || !marketID.MatchString(prior.Request) || !marketID.MatchString(prior.Capability) {
		return Quote{}, marketError
	}
	obj, e := p.call(ctx, map[string]any{"op": "counter", "request_id": prior.Request, "id": prior.ID, "capability": prior.Capability, "bid": bid})
	if e != nil {
		return Quote{}, e
	}
	q, e := p.validateQuote(obj, prior.Request, prior.Capability, prior.Price-1)
	if e != nil || q.Price < bid || q.ID == prior.ID || q.Duration != prior.Duration || q.Expires != prior.Expires {
		return Quote{}, marketError
	}
	return q, nil
}

func (p Provider) validateQuote(obj map[string]json.RawMessage, request, capability string, budget uint64) (Quote, error) {
	var q Quote
	for _, k := range []string{"id", "agent", "request_id", "capability", "usd_cents", "duration_ms", "expires_at"} {
		if obj[k] == nil || string(obj[k]) == "null" {
			return q, marketError
		}
	}
	data, _ := json.Marshal(obj)
	if len(obj) != 7 || json.Unmarshal(data, &q) != nil || q.Agent != p.Name || q.Capability != capability || q.Request != request || !marketID.MatchString(q.ID) || q.Price > budget || q.Duration == 0 || q.Duration > maxAmount || q.Expires > maxAmount || q.Expires <= uint64(time.Now().Unix()) {
		return Quote{}, marketError
	}
	return q, nil
}

func (p Provider) Accept(ctx context.Context, q Quote, budget uint64) (string, error) {
	if p.Name != q.Agent || q.Price > budget || budget > maxAmount || !marketID.MatchString(q.ID) || !marketID.MatchString(q.Request) || !marketID.MatchString(q.Capability) {
		return "", marketError
	}
	obj, e := p.call(ctx, map[string]any{"op": "accept", "id": q.ID, "request_id": q.Request, "capability": q.Capability, "usd_cents": q.Price})
	if e != nil {
		return "", e
	}
	var id string
	if len(obj) != 1 || json.Unmarshal(obj["accepted"], &id) != nil || id != q.ID {
		return "", marketError
	}
	return id, nil
}
