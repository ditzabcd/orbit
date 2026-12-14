# Verification and compatibility

Open the [CI runs](https://github.com/ditzabcd/orbit/actions/workflows/ci.yml) and choose the commit or tag. The `evidence-Linux` and `evidence-Windows` artifacts contain process metrics. Linux includes native X11 window captures with synthetic files and a simulated phone. The CI summary reports the runner image and OS.

## Reproduce a measurement

Dispatch CI on the same revision. It builds the locked release profile with Rust 1.90.0 on native x86-64 Ubuntu 22.04 and Windows Server 2022. Inspect `ldd` and the PE import list in the build logs. Linux loads the window system at GUI startup. CI uses Xvfb with Mesa and a separate headless Weston compositor. Windows hosted runners require a test-only copy of Mesa beside the GUI executable. Release archives exclude those DLLs.

`ci/check.py` measures the stripped binary before compression. After warm-up it times ten `--help` processes and reports median and population standard deviation. For idle measurements, allow two seconds to settle, then sample RSS or working set once a second for 30 seconds and record process CPU as a percentage of one logical core. Software graphics drivers run inside the GUI process and can increase memory use. Measurements exclude child processes. A synthetic ADB process streams exactly 1 GiB. The reported peak samples total ORBIT memory every 5 ms, which bounds the observed increase from above. Throughput on a physical cable will differ.

| Target | Initial budget |
| --- | --- |
| Executable | 15 MiB |
| Warm help | 100 ms median |
| Idle TUI / GUI | 20 / 80 MiB |
| Idle CPU | Below 0.5% |
| Transfer memory increase | 32 MiB |

## Measured results

[Run 49368045835](https://github.com/ditzabcd/orbit/actions/runs/49368045835) used Linux image `20261207.385.1` and Windows image `20261207.389.1`. The table shows medians with population standard deviations where sampled.

| Measurement | Ubuntu 22.04 | Windows Server 2022 |
| --- | ---: | ---: |
| Executable bytes | 7,536,680 | 5,314,048 |
| Help, ms | 0.59 ± 0.04 | 62.50 ± 2.52 |
| Idle TUI, MiB | 5.78 ± 0.00 | Unmeasured |
| Idle GUI, MiB | 107.05 ± 0.00 | 75.65 ± 0.005 |
| Idle GUI CPU | 0.0% | 0.0% |
| Transfer peak, MiB | 5.34 | 6.91 |

The Linux GUI exceeded the initial memory target. Its RSS included 56.52 MiB of LLVM and 9.87 MiB of the Mesa software rasterizer. The table includes both. Hardware acceleration may produce different results.

## Coverage

Rust tests exercise target selection, quoting and terminal layouts. The fixture covers ambiguous devices, JSON, permission denial, disconnection, failed verification, partial writes and full storage. Linux additionally tests SIGINT cancellation, an interactive pseudo-terminal, no display, X11, Wayland and a real Android API 34 emulator. The emulator checks a file round trip and PNG capture. Windows exercises PowerShell and the native desktop with software rendering.

Physical USB drivers, wireless pairing, device-specific power readings, fastboot modes, protected content, screen recording and scrcpy need hardware checks. Windows Terminal with high DPI needs visual inspection on a suitable desktop. Other Android releases may expose different shell utilities or limit `dumpsys` output.

## Architecture decisions

The CLI, terminal and desktop share serial selection, commands and transfer logic. Ratatui uses blocking terminal input while idle. eframe uses Glow to keep the renderer and desktop libraries out of the CLI startup path. This requires OpenGL support in graphical sessions. Operations use a bounded batch and a single active worker. Directory refreshes are synchronous and can take time over slow wireless links. File content streams through 128 KiB buffers. Command output is capped at 16 MiB. ADB command failures preserve the target serial for an explicit retry.
