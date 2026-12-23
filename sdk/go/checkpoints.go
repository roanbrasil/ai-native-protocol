package ainative

import (
	"bytes"
	"context"
	"os/exec"
	"strconv"
	"strings"
	"time"
)

// Checkpoints uses the shared SQLite helper. Supply trusted absolute paths.
type Checkpoints struct{ Helper, Database, Validator, Principal string }

func (c Checkpoints) count(ctx context.Context, mode string, data []byte) (int, error) {
	if len(data) == 0 || len(data) > 65536 {
		return 0, invalid
	}
	ctx, cancel := context.WithTimeout(ctx, 20*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, "python3", "-B", c.Helper, mode, "--", c.Database, c.Validator, c.Principal)
	cmd.Stdin = bytes.NewReader(data)
	out, err := cmd.Output()
	if err != nil {
		return 0, err
	}
	n, err := strconv.Atoi(strings.TrimSpace(string(out)))
	if err != nil || n < 0 || n > 256 {
		return 0, invalid
	}
	return n, nil
}

// Pending counts new events at the end of a validated full snapshot.
func (c Checkpoints) Pending(ctx context.Context, data []byte) (int, error) {
	return c.count(ctx, "pending", data)
}

// Acknowledge only after successfully handling the pending suffix.
func (c Checkpoints) Acknowledge(ctx context.Context, data []byte) (int, error) {
	return c.count(ctx, "ack", data)
}
