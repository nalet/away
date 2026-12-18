# Hardware H.264 for Away

This optional helper compresses changing rectangles for an RDP desktop.
The gateway can use it when the browser can decode H.264 and
`AWAY_H264_SOCKET` names the same private Unix socket in both processes.
The helper uses FFmpeg's NVENC encoder on Linux and VideoToolbox on macOS.
RGB conversion runs on the CPU. Each picture has its own encoder context
and one independent IDR frame, so dropping one update cannot break the next.
There is no inter-frame compression or software H.264 fallback.
The gateway can continue with JPEG and PNG if the helper is unavailable.

## Linux

Run these checks from this directory on a machine with an NVIDIA GPU
that supports H.264 encoding, its driver and the NVIDIA container runtime.

```sh
docker build --platform linux/amd64 -t away-video:test .
docker run --rm --read-only --cap-drop ALL --security-opt no-new-privileges \
  --network none --gpus 1 away-video:test --probe
```

The build runs `--check`, which checks for the compiled encoder.
`--probe` requires the hardware to encode a synthetic rectangle. Both
exit successfully only when their respective check passes.

In a pod, share a dedicated writable directory between the gateway and
this helper only. Use the same non-root UID, set `AWAY_H264_SOCKET`
to an absolute path such as `/run/away-video/encode.sock` in each
container, and grant the helper one suitable GPU. The runtime needs
the NVIDIA video and compute libraries. The helper can run with a
read-only root filesystem, no Linux capabilities and no network access.
It listens on a mode 0600 socket. Never expose that socket to other pods.

## macOS

Build and exercise VideoToolbox with Homebrew FFmpeg, Clang and Python 3.

```sh
ff=$(brew --prefix ffmpeg)
clang -O2 -std=c11 -Wall -Wextra -Werror -I"$ff/include" -L"$ff/lib" \
    encoder.c -lavcodec -lavutil -lswscale -o away-video
./away-video --probe
python3 test.py
```

The tests use synthetic colours and decode each returned picture
independently. To run the helper locally, export `AWAY_H264_SOCKET` in
both processes, using a private directory and a short absolute path.
Start `./away-video` before connecting a desktop.

## Wire format

Each connection carries a single `AW01` request. The next four bytes hold
the width and height as big-endian unsigned 16-bit numbers. Each side must
be even and between 256 and 4096 inclusive, with at most 3840 × 2160
pixels. The pixels follow in RGB byte order, row by row without padding.
A successful response holds a big-endian unsigned 32-bit length followed
by at most 8 MiB of H.264 Annex B data with baseline SPS, PPS and IDR.
Failure closes the connection. The helper handles one exchange at a time,
limits socket I/O to a 200 ms window, and exits if a driver stalls for
two seconds. The gateway enforces its own shorter deadline.
