// Desktop picture quality and performance. No program, console or VNC session
// negotiates different formats. An older gateway can still stream PNG as before.
import type { Rectangle } from './wire';

// Respect the device scale up to a full HD picture. Once the window itself
// exceeds that, ask the machine for less room, keeping the proportions.
export function desktopSize(width: number, height: number, scale: number, smaller: boolean) {
  if (!smaller) return { width, height, scale };
  const ratio = Math.min(1920 / Math.max(width, height), 1080 / Math.min(width, height));
  if (ratio >= 1) return { width, height, scale: Math.min(scale, Math.floor(ratio * 100)) };
  return { width: Math.round(width * ratio), height: Math.round(height * ratio), scale: 100 };
}

// Annex B, baseline, up to level 5.2. Every update includes the parameter sets
// and an IDR picture. The browser may choose a different decoder if necessary.
const avc: VideoDecoderConfig = { codec: 'avc1.42E034', hardwareAcceleration: 'prefer-hardware', optimizeForLatency: true };

async function canDecode() {
  if (typeof VideoDecoder === 'undefined' || typeof EncodedVideoChunk === 'undefined') return false;
  try {
    return (await VideoDecoder.isConfigSupported(avc)).supported === true;
  } catch {
    return false;
  }
}

// The ordered drawing queue has only one outstanding decode at a time.
// Flush each independent frame so that a still screen never waits for another.
class Video {
  private picture?: VideoFrame;
  private decoder = new VideoDecoder({
    output: (frame) => {
      this.picture?.close();
      this.picture = frame;
    },
    error: () => {}, // A failed decoder also rejects the flush below.
  });

  async decode({ data, width, height }: Rectangle) {
    if (this.decoder.state === 'unconfigured') this.decoder.configure(avc);
    this.decoder.decode(new EncodedVideoChunk({ type: 'key', timestamp: Math.round(performance.now() * 1000), data }));
    let deadline: number | undefined;
    try {
      await Promise.race([
        this.decoder.flush(),
        new Promise<never>((_, reject) => {
          deadline = window.setTimeout(() => reject(new Error('No video frame')), 1500);
        }),
      ]);
      const frame = this.picture;
      if (!frame || frame.displayWidth !== width || frame.displayHeight !== height) throw new Error('Wrong video frame size');
      this.picture = undefined;
      return frame;
    } finally {
      window.clearTimeout(deadline);
    }
  }

  close() {
    if (this.decoder.state !== 'closed') this.decoder.close();
    this.picture?.close();
    this.picture = undefined;
  }
}

// The choice of size belongs to this machine in this browser. Only the
// choice is remembered. The counters below exist while the session is open.
export class Graphics {
  private readonly preference: string;
  smaller = false;
  private socket?: WebSocket;
  private video?: Video;
  private jpeg = false;
  private offered = false;
  private sequence = 0;
  private sentAt?: number;
  private ms?: number;
  private bytes = 0;
  private frames = 0;
  private pixels = 0;
  private codec?: Rectangle['codec'];
  private format?: Rectangle['codec'];

  constructor(machine: string) {
    this.preference = 'away.performance.' + machine;
    try { this.smaller = localStorage.getItem(this.preference) === '1'; } catch { /* Private browsing. */ }
  }

  choose(smaller: boolean) {
    this.smaller = smaller;
    try {
      if (smaller) localStorage.setItem(this.preference, '1');
      else localStorage.removeItem(this.preference);
    } catch { /* The choice still applies to this session. */ }
  }

  async offer(socket: WebSocket) {
    if (this.offered) return;
    this.offered = true;
    this.socket = socket;
    // Never hold up a still image or the person's input for a decoder check.
    const supported = await canDecode();
    if (this.socket !== socket || socket.readyState !== WebSocket.OPEN) return;
    if (supported) {
      try { this.video = new Video(); } catch { /* JPEG and PNG remain available. */ }
    }
    this.jpeg = true;
    this.tell();
  }

  private tell() {
    if (this.socket?.readyState === WebSocket.OPEN) {
      this.socket.send(JSON.stringify({ graphics: { jpeg: this.jpeg, h264: !!this.video } }));
    }
  }

  async decode(rectangle: Rectangle) {
    if (rectangle.codec === 'H.264') return this.video?.decode(rectangle);
    if (rectangle.codec === 'JPEG' && this.jpeg) return createImageBitmap(new Blob([rectangle.data], { type: 'image/jpeg' }));
    return undefined;
  }

  failed(codec: Rectangle['codec']) {
    if (codec === 'PNG' || (codec === 'H.264' ? !this.video : !this.jpeg)) return;
    this.video?.close();
    this.video = undefined;
    if (codec === 'JPEG') this.jpeg = false;
    this.tell(); // A downgrade also requests a complete repaint.
  }

  close() {
    this.socket = undefined;
    this.offered = false;
    this.jpeg = false;
    this.video?.close();
    this.video = undefined;
    this.sentAt = this.ms = this.format = this.codec = undefined;
    this.pixels = 0;
  }

  received(n: number) {
    this.bytes += n;
  }

  painted({ width, height, codec }: Rectangle) {
    // A video frame can be bordered by tiny lossless strips. Show the codec
    // that covered the biggest part of the latest painted batch.
    if (width * height > this.pixels) {
      this.pixels = width * height;
      this.codec = codec;
    }
  }

  drawn() {
    if (this.pixels) {
      this.frames++;
      this.format = this.codec;
      this.pixels = 0;
    }
  }

  probe() {
    const now = performance.now();
    if (this.sentAt !== undefined && now - this.sentAt < 5000) return;
    if (this.sentAt !== undefined) this.ms = undefined;
    if (this.socket?.readyState !== WebSocket.OPEN) return;
    this.sentAt = now;
    this.sequence = (this.sequence + 1) >>> 0;
    this.socket.send(JSON.stringify({ probe: this.sequence }));
  }

  echoed(sequence: number) {
    if (this.sequence !== sequence || this.sentAt === undefined) return;
    this.ms = Math.round(performance.now() - this.sentAt);
    this.sentAt = undefined;
  }

  sample() {
    return { at: performance.now(), ms: this.ms, frames: this.frames, bytes: this.bytes, codec: this.format };
  }
}
