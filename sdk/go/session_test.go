package ainative

import (
	"encoding/json"
	"strings"
	"testing"
)

func TestStrictHello(t *testing.T) {
	local := offer(2, true)
	bytes, _ := json.Marshal(local)
	good := string(bytes)
	for _, bad := range []string{good + good, strings.Replace(good, "{", "{\"code\":2,", 1), strings.Replace(good, "32768", "0", 1), strings.Replace(good, "32768", "65521", 1), strings.Replace(good, "true", "1", 1)} {
		if _, _, err := parseHello([]byte(bad), local); err == nil {
			t.Fatalf("accepted %s", bad)
		}
	}
	limit, z, err := parseHello([]byte(strings.Replace(strings.Replace(good, "32768", "4096", 1), "true", "false", 1)), local)
	if limit != 4096 || z || err != nil {
		t.Fatal("limits or compression not negotiated")
	}
}
