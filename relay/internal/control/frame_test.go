package control

import (
	"bufio"
	"encoding/json"
	"os"
	"reflect"
	"testing"
)

func TestGoldenFrames(t *testing.T) {
	f, err := os.Open("../../../protocol/fixtures/relay-v1.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	s := bufio.NewScanner(f)
	lines := 0
	for s.Scan() {
		lines++
		var r Response
		if err = json.Unmarshal(s.Bytes(), &r); err != nil {
			t.Fatal(err)
		}
		switch r.Type {
		case "welcome", "pair_code", "pair_status", "pairs", "splice_status", "unpaired", "push_registered", "push_result", "error":
			var want, got any
			if json.Unmarshal(s.Bytes(), &want) != nil || json.Unmarshal(r.Encode(), &got) != nil || !reflect.DeepEqual(want, got) {
				t.Errorf("response mismatch at %d: %s", lines, r.Encode())
			}
		default:
			if _, err := Decode(s.Bytes()); err != nil {
				t.Errorf("request at %d: %v", lines, err)
			}
		}
	}
	if s.Err() != nil || lines == 0 {
		t.Fatalf("fixtures: %v", s.Err())
	}
}

func TestRejectAmbiguousFrames(t *testing.T) {
	for _, raw := range []string{
		`{"v":1,"type":"pair_list","name":""}`,
		`{"v":1,"type":"pair_list"} {}`,
		`{"v":1,"type":"data","payload":"YQ","pairing_id":"a","pairing_id":"b"}`,
		`{"v":1,"type":"data","payload":"YQ","pairing_id":"a","droppable":null}`,
		`{"v":1,"type":"data","payload":"YQ","pairing_id":"a","Droppable":true}`,
		`{"v":1,"type":"data","payload":"YQ","pairing_id":"a","prompt":"secret"}`,
		`{"v":1,"type":"pair_handshake","payload":"YQ","pairing_id":"a","droppable":false}`,
		`{"v":1,"type":"hello","role":"mobile","public_key":"bad"}`,
		`{"v":1,"type":"hello","role":"mobile","device_id":"a","token":"b"}`,
		`{"v":1,"type":"data","pairing_id":"a","payload":"not base64"}`,
	} {
		if _, err := Decode([]byte(raw)); err != ErrFrame {
			t.Errorf("accepted %s: %v", raw, err)
		}
	}
}

func TestGate(t *testing.T) {
	g := NewGate(Limits{MaxConnections: 2, PerIP: 1, Attempts: 3})
	if !g.Acquire("a", true) || g.Acquire("a", true) || !g.Acquire("b", true) || g.Acquire("c", true) {
		t.Fatal("socket limits")
	}
	g.Release("a")
	if !g.Acquire("a", true) || g.Acquire("a", false) {
		t.Fatal("attempt budget not retained across reconnect")
	}
}
