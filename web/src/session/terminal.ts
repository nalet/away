// A bounded text screen for a serial port. Firmware commonly redraws menus
// with cursor and erase instructions. Unsupported escape strings, including
// clipboard, links and device inquiries, produce neither markup nor replies.
const WIDTH = 80;
const HEIGHT = 25;
const HISTORY = 500;
type Cell = { text: string; tone: number };
type Line = Cell[];
const blank = (): Line => [];
const clamp = (n: number, limit: number) => Math.max(0, Math.min(n, limit - 1));

export class SerialScreen {
  private lines = Array.from({ length: HEIGHT }, blank);
  private history: string[] = [];
  private row = 0;
  private column = 0;
  private saved = [0, 0] as [number, number];
  private tone = 0;
  private mode: 'print' | 'escape' | 'csi' | 'string' | 'end' | 'charset' = 'print';
  private sequence = '';
  private wrap = true;
  private show = true;
  private scrollTop = 0;
  private scrollEnd = HEIGHT - 1;
  applicationKeys = false;

  private scroll() {
    const removed = this.lines.splice(this.scrollTop, 1)[0]!;
    if (this.scrollTop === 0) {
      this.history.push(this.asText(removed).trimEnd());
      if (this.history.length > HISTORY) this.history.shift();
    }
    this.lines.splice(this.scrollEnd, 0, blank());
  }

  private next() {
    if (this.row === this.scrollEnd) this.scroll();
    else this.row = clamp(this.row + 1, HEIGHT);
  }

  private put(ch: string) {
    if (this.column >= WIDTH) {
      if (this.wrap) {
        this.column = 0;
        this.next();
      } else this.column = WIDTH - 1;
    }
    this.lines[this.row]![this.column++] = { text: ch, tone: this.tone };
  }

  private erase(from: number, to: number) {
    const line = this.lines[this.row]!;
    for (let x = from; x <= to && x < line.length; x++) delete line[x];
  }

  private cursor(code: string) {
    if (this.sequence.startsWith('?')) {
      const on = code === 'h';
      if (code !== 'l' && !on) return;
      if (this.sequence === '?1') this.applicationKeys = on;
      if (this.sequence === '?7') this.wrap = on;
      if (this.sequence === '?25') this.show = on;
      return;
    }
    if (!/^[0-9;]*$/.test(this.sequence)) return;
    const args = this.sequence.split(';').map((n) => Math.min(999, Number(n)));
    const n = args[0] || 1;
    const m = args[1] || 1;
    switch (code) {
      case 'H': case 'f': this.column = clamp(m - 1, WIDTH); this.row = clamp(n - 1, HEIGHT); break;
      case 'G': this.column = clamp(n - 1, WIDTH); break;
      case 'd': this.row = clamp(n - 1, HEIGHT); break;
      case 'A': this.row = clamp(this.row - n, HEIGHT); break;
      case 'B': this.row = clamp(this.row + n, HEIGHT); break;
      case 'C': this.column = clamp(this.column + n, WIDTH); break;
      case 'D': this.column = clamp(this.column - n, WIDTH); break;
      case 's': this.saved = [this.row, this.column]; break;
      case 'u': [this.row, this.column] = this.saved; break;
      case 'r':
        if (n < (args[1] || HEIGHT) && n <= HEIGHT) {
          this.scrollTop = n - 1;
          this.scrollEnd = clamp((args[1] || HEIGHT) - 1, HEIGHT);
          this.row = this.column = 0;
        }
        break;
      case 'J':
        if (args[0] === 3) { this.history = []; break; }
        if (args[0] === 2) this.lines = Array.from({ length: HEIGHT }, blank);
        else if (args[0] === 1) {
          this.erase(0, this.column);
          for (let i = 0; i < this.row; i++) this.lines[i] = blank();
        } else {
          this.erase(this.column, WIDTH - 1);
          for (let i = this.row + 1; i < HEIGHT; i++) this.lines[i] = blank();
        }
        break;
      case 'K': this.erase(args[0] ? 0 : this.column, args[0] === 1 ? this.column : WIDTH - 1); break;
      case 'P': this.lines[this.row]!.splice(this.column, n); break;
      case 'X': this.erase(this.column, this.column + n - 1); break;
      case 'm':
        for (const value of args) {
          if (value === 0 || value === 39) this.tone = 0;
          if (value === 7) this.tone = 8;
          if (value === 27 && this.tone === 8) this.tone = 0;
          if (value >= 30 && value <= 37) this.tone = value - 30;
          if (value >= 90 && value <= 97) this.tone = value - 90;
        }
        break;
    }
  }

  write(chunk: string) {
    for (const ch of chunk) {
      if (this.mode === 'string' || this.mode === 'end') {
        if (ch === '\x07' || ch === '\x9c' || (this.mode === 'end' && ch === '\\')) this.mode = 'print';
        else this.mode = ch === '\x1b' ? 'end' : 'string';
      } else if (ch === '\x1b') this.mode = 'escape';
      else if (this.mode === 'escape') {
        this.mode = 'print';
        if (ch === '[') { this.mode = 'csi'; this.sequence = ''; }
        else if (']P^_X'.includes(ch)) this.mode = 'string';
        else if ('()*+#%'.includes(ch)) this.mode = 'charset';
        else if (ch === '7') this.saved = [this.row, this.column];
        else if (ch === '8') [this.row, this.column] = this.saved;
        else if (ch === 'D') this.next();
        else if (ch === 'c') Object.assign(this, new SerialScreen());
      } else if (this.mode === 'charset') this.mode = 'print';
      else if (this.mode === 'csi') {
        if (ch >= '@' && ch <= '~') {
          if (this.sequence.length <= 64) this.cursor(ch);
          this.mode = 'print';
        } else if (this.sequence.length <= 64) this.sequence += ch;
      } else if (ch === '\r') this.column = 0;
      else if (ch === '\n') this.next();
      else if (ch === '\b') this.column = Math.max(0, this.column - 1);
      else if (ch === '\t') this.column = clamp(this.column + 8 - this.column % 8, WIDTH);
      else if (ch >= ' ' && (ch < '\x7f' || ch >= '\xa0')) this.put(ch);
    }
  }

  private asText(line: Line) {
    return Array.from(line, (cell) => cell?.text ?? ' ').join('');
  }

  // Text in history can be selected with the browser's normal controls.
  // On the screen, join neighbouring cells with the same colour.
  view() {
    const rows = this.lines.map((line, y) => {
      const runs: Cell[] = [];
      const cursor = this.show && y === this.row ? clamp(this.column, WIDTH) : -1;
      const end = Math.max(line.length, cursor + 1);
      for (let x = 0; x < end; x++) {
        const text = line[x]?.text ?? ' ';
        const tone = x === cursor ? 9 : line[x]?.tone ?? 0;
        const last = runs.at(-1);
        if (last && last.tone === tone) last.text += text;
        else runs.push({ text, tone });
      }
      return runs;
    });
    return { history: this.history.join('\n'), rows };
  }
}

const special: Record<string, string> = {
  Backspace: '\x7f', Enter: '\r', Tab: '\t', Escape: '\x1b',
  PageUp: '\x1b[5~', PageDown: '\x1b[6~', Insert: '\x1b[2~', Delete: '\x1b[3~',
  F1: '\x1bOP', F2: '\x1bOQ', F3: '\x1bOR', F4: '\x1bOS',
  F5: '\x1b[15~', F6: '\x1b[17~', F7: '\x1b[18~', F8: '\x1b[19~',
  F9: '\x1b[20~', F10: '\x1b[21~', F11: '\x1b[23~', F12: '\x1b[24~',
};
const directions: Record<string, string> = { ArrowUp: 'A', ArrowDown: 'B', ArrowRight: 'C', ArrowLeft: 'D', Home: 'H', End: 'F' };

export function serialKey(key: string, ctrl: boolean, alt: boolean, application: boolean) {
  const letter = Object.hasOwn(directions, key) ? directions[key] : null;
  if (letter) return '\x1b' + (application ? 'O' : '[') + letter;
  if (Object.hasOwn(special, key)) return special[key]!;
  if (Array.from(key).length !== 1) return '';
  if (ctrl) {
    const code = key.toUpperCase().charCodeAt(0);
    return key === ' ' ? '\0' : code >= 64 && code <= 95 ? String.fromCharCode(code - 64) : '';
  }
  return alt ? '\x1b' + key : key;
}
