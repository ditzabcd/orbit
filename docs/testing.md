# Verification and compatibility

Open the [CI runs](https://github.com/ditzabcd/orbit/actions/workflows/ci.yml) and choose the commit or tag. The `evidence-Linux` artifact contains process metrics and X11 captures with synthetic files and a simulated phone. The CI summary reports the runner image and OS.

## Reproduce a measurement

Dispatch CI on the same revision. It builds the locked release profile with Rust 1.90.0 on native x86-64 Ubuntu 22.04. Inspect `ldd` in the build logs. ORBIT loads the window system at GUI startup. CI uses Xvfb with Mesa and a separate headless Weston compositor.

`ci/check.py` measures the stripped `orbit` executable. After warm-up it times ten `--help` processes and reports median and population standard deviation. For idle measurements, allow two seconds to settle, then sample RSS once a second for 30 seconds and record process CPU as a percentage of one logical core. Software graphics drivers run inside the GUI process and can increase memory use. Measurements exclude child processes. A synthetic ADB process streams exactly 1 GiB. The reported peak samples total ORBIT RSS every 5 ms. Short spikes between samples may be missed. Throughput on a physical cable will differ.

| Target | Initial budget |
| --- | --- |
| Executable | 15 MiB |
| Warm help | 100 ms median |
| Idle TUI / GUI | 20 / 80 MiB |
| Idle CPU | Below 0.5% |
| Transfer memory increase | 32 MiB |

## Measured results

The [Linux job](https://github.com/ditzabcd/orbit/actions/runs/49376544425/job/151963357378) used image `20261207.385.1`. The table shows medians with population standard deviations where sampled. See the tag's CI summary for the measurements of each published executable.

| Measurement | Ubuntu 22.04 |
| --- | ---: |
| Executable bytes | 7,589,032 |
| Help, ms | 0.60 ± 0.03 |
| Idle TUI, MiB | 5.89 ± 0.00 |
| Idle GUI, MiB | 109.18 ± 0.00 |
| Idle GUI and TUI CPU | 0.0% |
| Transfer peak, MiB | 5.17 |

The GUI exceeded the initial memory target. Its RSS included 56.52 MiB of LLVM and 9.87 MiB of the Mesa software rasterizer. The table includes both. Hardware acceleration may produce different results.

## Coverage

Rust tests exercise target selection, quoting and terminal layouts. The fixture covers ambiguous devices, JSON, permission denial, disconnection, failed verification, partial writes and full storage. Linux additionally tests SIGINT cancellation, terminal restoration, no display, X11, Wayland and an Android API 34 emulator. The emulator checks a file round trip and PNG capture. Tag builds download `orbit` and `SHA256SUMS` from the public release, compare the hashes and run the downloaded binary.

Physical USB, wireless pairing, device-specific power readings, fastboot modes, protected content, screen recording and scrcpy need hardware checks. Other Android releases may expose different shell utilities or limit `dumpsys` output.

## Architecture decisions

The CLI, terminal and desktop share serial selection, commands and transfer logic. Ratatui uses blocking terminal input while idle. eframe uses Glow to keep the renderer and desktop libraries out of the CLI startup path. This requires OpenGL support in graphical sessions. Operations use a bounded batch and a single active worker. Directory refreshes are synchronous and can take time over slow wireless links. File content streams through 128 KiB buffers. Command output is capped at 16 MiB. ADB command failures preserve the target serial for an explicit retry.
