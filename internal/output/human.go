package output

import (
	"fmt"
	"io"

	"github.com/ajthom90/ost-cli/internal/ost"
)

// Human writes a speedtest-cli-like report.
func Human(w io.Writer, res *ost.Result, version string) {
	_ = version
	fmt.Fprintln(w, "OpenSpeedTest CLI by ost-cli")
	fmt.Fprintf(w, "Server: %s\n", res.Server)
	fmt.Fprintf(w, "     Latency:  %7.2f ms   (%.2f ms jitter)\n", res.Ping.LatencyMs, res.Ping.JitterMs)
	fmt.Fprintln(w)
	if res.Download != nil {
		fmt.Fprintf(w, "  Download:  %8.2f Mbps (data used: %s)\n",
			ost.Mbps(res.Download.BandwidthBps), ost.FormatDataUsed(res.Download.Bytes))
	}
	if res.Upload != nil {
		fmt.Fprintf(w, "    Upload:  %8.2f Mbps (data used: %s)\n",
			ost.Mbps(res.Upload.BandwidthBps), ost.FormatDataUsed(res.Upload.Bytes))
	}
}
