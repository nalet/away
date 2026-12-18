"""Exercise the helper locally, using only generated pixels and a private Unix socket."""
import os
from pathlib import Path
import socket
import stat
import struct
import subprocess
import tempfile
import time
import unittest

HERE = Path(__file__).resolve().parent
BINARY = os.environ.get("VIDEO_BINARY", str(HERE / "away-video"))


class Video(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(dir="/tmp")
        self.addCleanup(directory.cleanup)
        self.path = directory.name + "/video"
        self.env = dict(os.environ, AWAY_H264_SOCKET=self.path)
        self.start()

    def start(self):
        self.process = subprocess.Popen([BINARY], env=self.env)
        self.addCleanup(self.stop)
        for _ in range(100):
            if self.process.poll() is not None:
                self.fail("helper exited before listening")
            try:
                with self.connect():
                    return
            except (FileNotFoundError, ConnectionRefusedError):
                time.sleep(.01)
        self.fail("helper did not start")

    def stop(self):
        self.process.terminate()
        self.process.wait(timeout=2)

    def connect(self):
        sock = socket.socket(socket.AF_UNIX)
        try:
            sock.settimeout(1)
            sock.connect(self.path)
            return sock
        except OSError:
            sock.close()
            raise

    def exchange(self, data):
        with self.connect() as sock:
            sock.sendall(data)
            with sock.makefile("rb") as reply:
                return reply.read()

    def test_private_socket_and_recovery(self):
        self.assertEqual(stat.S_IMODE(os.stat(self.path).st_mode), 0o600)
        self.assertNotEqual(subprocess.run([BINARY], env=self.env).returncode, 0)
        self.stop()
        self.start()
        self.stop()
        os.unlink(self.path)
        Path(self.path).write_text("keep")
        self.assertNotEqual(subprocess.run([BINARY], env=self.env).returncode, 0)
        self.assertEqual(Path(self.path).read_text(), "keep")

    def test_reject_partial_and_invalid_input(self):
        for magic, width, height in [(b"bad!", 256, 256), (b"AW01", 0, 0), (b"AW01", 257, 256),
                                     (b"AW01", 4096, 4096), (b"AW01", 65535, 65535)]:
            self.assertEqual(self.exchange(struct.pack("!4sHH", magic, width, height)), b"")
        self.assertEqual(self.exchange(b"AW"), b"")
        self.assertEqual(self.exchange(struct.pack("!4sHH", b"AW01", 1024, 768)), b"")

    def test_encode_and_decode_independently(self):
        for w, h, colour in [(1920, 1080, b"\xff\0\0"), (1920, 1080, b"\0\xff\0"),
                             (3828, 1910, b"\0\0\xff"), (3840, 2160, b"\xff\0\0")]:
            # Distinct patches on a fine pattern make stale pictures and stride errors visible.
            checks = (b"\x80\xa0\xf0" * 8 + b"\x40\x40\x40" * 8) * (w // 16 + 1)
            row = colour * (w // 2) + checks[:3 * (w // 2)]
            request = struct.pack("!4sHH", b"AW01", w, h) + row * h
            before = time.monotonic()
            reply = self.exchange(request)
            elapsed = (time.monotonic() - before) * 1000
            self.assertGreater(len(reply), 4, "a usable hardware encoder is required")
            stream = reply[4:]
            self.assertEqual(struct.unpack("!I", reply[:4])[0], len(stream))
            self.assertTrue(stream.startswith(b"\x00\x00\x00\x01"))
            pixels = subprocess.check_output(
                ["ffmpeg", "-v", "error", "-f", "h264", "-i", "pipe:0", "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1"],
                input=stream,
            )
            self.assertEqual(len(pixels), w * h * 3)
            for y in [8, h - 8]:
                for x in [16, w // 2 + 4, w // 2 + 12]:
                    i = 3 * (y * w + x)
                    for a, b in zip(pixels[i:i+3], row[3*x:3*x+3]):
                        self.assertLess(abs(a - b), 30)
            print(f"{w}x{h}    {len(stream)} bytes    {elapsed:.1f} ms")


if __name__ == "__main__":
    unittest.main()
