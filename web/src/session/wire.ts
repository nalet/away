// The session's messages between the browser and the gateway, as the pages read and
// write them. The gateway's side is crates/away-wire, and both are tried against the
// examples in crates/away-wire/fixtures/messages.json.

export type Step = 'reaching' | 'checking' | 'signing-in' | 'first-picture';

// What the gateway says as text.
export type Said =
  | { step: Step }
  | { asks: { again: boolean; instead?: boolean; only?: 'password' } }
  | { desktop: { width: number; height: number; keys?: 'written' } }
  | { graphics: true }
  | { probe: number }
  | { drawn: number }
  | { failed: { step: Step; why: string; details: string } }
  | { ended: string }
  // the windows of the programs; where the machine shows a desktop it says nothing of, as
  // the one on which Windows asks whether a program may change it, the whole picture shows
  | { windows: WindowOf[]; in_front: number | null; whole?: true }
  | { clipboard: { to: boolean; from: boolean; pictures?: boolean } }
  | { copied: string }
  // the formatting of the text that was copied on the machine, written as a page of the web is
  | { formatted: string }
  // the files that were copied on the machine, and what became of the one that was asked for
  | { files: { name: string; size?: number; folder?: boolean }[] }
  | { file: 'whole' | 'failed' }
  // the machine pastes a file the person copied, and wants a piece of it
  | { wants: { file: number; from: number; length: number } }
  | { started: { program: string; ok: boolean; details?: string } }
  | { tray: TrayOf[] }
  // the machine hid its pointer, or gave it the usual arrow
  | { pointer: 'none' | 'usual' };

// An icon of the tray: the window it is of, its number among that window's icons, and
// what it says when the pointer rests on it.
export interface TrayOf {
  window: number;
  icon: number;
  tip: string;
}

// A window of a program: what names it, its title, how it shows, whether it is a window
// of its own that a list names, and the parts of it that can be seen, each by its left,
// top, right and bottom edge on the desktop.
export interface WindowOf {
  id: number;
  title: string;
  shown: 'as-it-is' | 'maximized' | 'minimized' | 'hidden';
  listed: boolean;
  seen: [number, number, number, number][];
}

// Each rectangle carries an independent image, even when encoded as H.264.
export interface Rectangle {
  left: number;
  top: number;
  width: number;
  height: number;
  codec: 'PNG' | 'JPEG' | 'H.264';
  data: Uint8Array<ArrayBuffer>;
}

export function readSaid(text: string): Said | null {
  try {
    const said: unknown = JSON.parse(text);
    return typeof said === 'object' && said !== null ? (said as Said) : null;
  } catch {
    return null;
  }
}

export function readRectangle(bytes: ArrayBuffer): Rectangle | null {
  const view = new DataView(bytes);
  if (bytes.byteLength <= 10 || view.getUint8(0) !== 1) return null;
  const codec = (['PNG', 'JPEG', 'H.264'] as const)[view.getUint8(9) - 1];
  if (!codec) return null;
  return { left: view.getUint16(1), top: view.getUint16(3), width: view.getUint16(5), height: view.getUint16(7), codec, data: new Uint8Array(bytes, 10) };
}

// The icon of a window of a program: the window, and the icon as a PNG picture.
export interface IconOf {
  window: number;
  png: Uint8Array<ArrayBuffer>;
}

export function readIcon(bytes: ArrayBuffer): IconOf | null {
  const view = new DataView(bytes);
  if (bytes.byteLength < 6 || view.getUint8(0) !== 2) return null;
  return { window: view.getUint32(1), png: new Uint8Array(bytes, 5) };
}

// A shape the machine gave its pointer: the point of it that is where the pointer is,
// from its left edge and from its top, and the shape as a PNG picture.
export interface PointerShape {
  x: number;
  y: number;
  png: Uint8Array<ArrayBuffer>;
}

export function readPointer(bytes: ArrayBuffer): PointerShape | null {
  const view = new DataView(bytes);
  if (bytes.byteLength < 6 || view.getUint8(0) !== 6) return null;
  return { x: view.getUint16(1), y: view.getUint16(3), png: new Uint8Array(bytes, 5) };
}

// The picture of an icon of the tray: the icon, and the picture as a PNG picture.
export interface TrayPictureOf {
  window: number;
  icon: number;
  png: Uint8Array<ArrayBuffer>;
}

export function readTrayPicture(bytes: ArrayBuffer): TrayPictureOf | null {
  const view = new DataView(bytes);
  if (bytes.byteLength < 10 || view.getUint8(0) !== 3) return null;
  return { window: view.getUint32(1), icon: view.getUint32(5), png: new Uint8Array(bytes, 9) };
}

// What a person does with an icon of the tray: chooses it, or asks for its menu.
export function trayDoes(window: number, icon: number, does: 'choose' | 'menu'): string {
  return JSON.stringify({ tray: { window, icon, does } });
}

// The person asks for another program of the machine, in the session that runs: by the
// name Away gives it.
export function start(program: string): string {
  return JSON.stringify({ start: program });
}

// The window's size as the page measures it, and how many dots the device shows for a
// hundred of the page's: the machine's desktop has the device's dots. A phone's window
// says it is one: its desktop has room, which two fingers zoom into.
export function begins(ticket: string, width: number, height: number, layout: number, scale: number, phone = false): string {
  return JSON.stringify({ ticket, width, height, layout, scale, ...(phone ? { phone } : {}) });
}

// The window has another size now, or is on another screen: as the page measures it,
// and how many dots the device shows for a hundred of the page's.
export function sized(width: number, height: number, scale: number, phone = false): string {
  return JSON.stringify({ sized: { width, height, scale, ...(phone ? { phone } : {}) } });
}

// The most that goes to the gateway at once: a message to it is short, and what is
// longer goes in pieces of this size.
const MOST = 48 * 1024;

// The person copied this text on their own device: with its formatting, written as a
// page of the web is, where it has some. Where that is longer than a message to the
// gateway is, the message goes in pieces.
export function copied(text: string, formatted?: string): (string | Uint8Array<ArrayBuffer>)[] {
  const message = JSON.stringify(formatted === undefined ? { copied: text } : { copied: text, formatted });
  return new TextEncoder().encode(message).byteLength <= MOST ? [message] : copiedLong(message);
}

// The message that says what text the person copied, where it is longer than a message
// to the gateway is: it goes in pieces, as a picture does.
export function copiedLong(message: string): Uint8Array<ArrayBuffer>[] {
  return inPieces(0x12, new TextEncoder().encode(message));
}

// The person copied this picture on their own device: a PNG picture. A message to the
// gateway is short, so it goes in pieces, each of which says whether it is the first
// and whether it is the last.
export function copiedPicture(png: Uint8Array): Uint8Array<ArrayBuffer>[] {
  return inPieces(0x10, png);
}

// What the machine wanted of a file the person copied, as it pastes it: in pieces too.
export function ofTheirFile(bytes: Uint8Array): Uint8Array<ArrayBuffer>[] {
  return inPieces(0x11, bytes);
}

// Bytes of one kind in pieces that fit a message: each says its kind, and whether it is
// the first and whether it is the last. Nothing at all is one piece, which is both.
function inPieces(kind: number, whole: Uint8Array): Uint8Array<ArrayBuffer>[] {
  const pieces: Uint8Array<ArrayBuffer>[] = [];
  for (let at = 0; at < whole.byteLength || at === 0; at += MOST) {
    const piece = whole.subarray(at, at + MOST);
    const bytes = new Uint8Array(2 + piece.byteLength);
    bytes[0] = kind;
    bytes[1] = (at === 0 ? 1 : 0) | (at + MOST >= whole.byteLength ? 2 : 0);
    bytes.set(piece, 2);
    pieces.push(bytes);
  }
  return pieces;
}

// The person copied these files on their own device, for the machine to paste: their
// names and their sizes. None: they took them back.
export function gives(files: { name: string; size: number }[]): string {
  return JSON.stringify({ gives: files });
}

// The person's device has nothing to give of what the machine wanted.
export function givesNothing(): string {
  return JSON.stringify({ gives: 'nothing' });
}

// A piece of the file that was asked for: the pieces come in their order.
export function readPieceOfAFile(bytes: ArrayBuffer): Uint8Array<ArrayBuffer> | null {
  if (bytes.byteLength < 1 || new DataView(bytes).getUint8(0) !== 5) return null;
  return new Uint8Array(bytes.slice(1));
}

// The person asks for a file that was copied on the machine, by its place among those
// that were listed, or gives up on the one they asked for.
export function file(at: number | 'none'): string {
  return JSON.stringify({ file: at });
}

// A picture that was copied on the machine: a PNG picture.
export function readCopiedPicture(bytes: ArrayBuffer): Uint8Array<ArrayBuffer> | null {
  if (bytes.byteLength < 2 || new DataView(bytes).getUint8(0) !== 4) return null;
  return new Uint8Array(bytes.slice(1));
}

export function credentials(name: string, password: string): string {
  return JSON.stringify({ name, password });
}

export function seen(number: number): string {
  return JSON.stringify({ seen: number });
}

export function leaves(): string {
  return JSON.stringify({ leaves: true });
}

// What a person does with a window of a program as a whole.
export function windowDoes(id: number, does: 'front' | 'minimize' | 'maximize' | 'restore' | 'close'): string {
  return JSON.stringify({ window: id, does });
}

// One thing a person did with the keys or the pointer. A button is numbered as a
// browser numbers it: 0 the main one, 1 the middle, 2 the second, 3 back, 4 forward.
export type Did =
  | { moved: { x: number; y: number } }
  | { button: { button: number; down: boolean; x: number; y: number } }
  | { wheel: { by: number; sideways: boolean; x: number; y: number } }
  | { key: { code: number; extended: boolean; down: boolean } }
  | { character: { unit: number; down: boolean } }
  | { locks: { scroll: boolean; num: boolean; caps: boolean } }
  // a key by what it writes or does, as X11 numbers such keys: for a machine that is told so
  | { written: { sym: number; down: boolean } };

export function did(events: Did[]): Uint8Array<ArrayBuffer> {
  const bytes: number[] = [];
  const pair = (number: number) => bytes.push((number >> 8) & 0xff, number & 0xff);
  for (const event of events) {
    if ('moved' in event) {
      bytes.push(1);
      pair(event.moved.x);
      pair(event.moved.y);
    } else if ('button' in event) {
      bytes.push(2, event.button.button, event.button.down ? 1 : 0);
      pair(event.button.x);
      pair(event.button.y);
    } else if ('wheel' in event) {
      bytes.push(3);
      pair(event.wheel.by & 0xffff);
      bytes.push(event.wheel.sideways ? 1 : 0);
      pair(event.wheel.x);
      pair(event.wheel.y);
    } else if ('key' in event) {
      bytes.push(4, event.key.code, event.key.extended ? 1 : 0, event.key.down ? 1 : 0);
    } else if ('character' in event) {
      bytes.push(5);
      pair(event.character.unit);
      bytes.push(event.character.down ? 1 : 0);
    } else if ('written' in event) {
      const sym = event.written.sym;
      bytes.push(7, (sym >>> 24) & 0xff, (sym >>> 16) & 0xff, (sym >>> 8) & 0xff, sym & 0xff, event.written.down ? 1 : 0);
    } else {
      bytes.push(6, (event.locks.scroll ? 1 : 0) | (event.locks.num ? 2 : 0) | (event.locks.caps ? 4 : 0));
    }
  }
  return new Uint8Array(bytes);
}
