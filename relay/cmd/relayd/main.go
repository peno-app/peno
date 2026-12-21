// Command relayd runs the native-agent-ide relay server: a blind forwarder
// for pairing, splicing and control-plane frames. See docs/architecture.md.
package main

import (
	"flag"
	"fmt"
	"os"
)

func main() {
	configPath := flag.String("config", "", "path to relay config file")
	flag.Parse()
	fmt.Fprintf(os.Stderr, "relayd: not implemented yet (config %q); see docs/architecture.md\n", *configPath)
}
