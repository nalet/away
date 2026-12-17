import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { KeyboardEvent } from 'react';

import { texts } from '../texts';
import { ChannelStatus } from './ChannelStatus';
import type { Pane } from './ChannelStatus';
import { SerialScreen, serialKey } from './terminal';
import { useSharing } from './Sharing';
import { begins, leaves } from './wire';

const t = texts.console;
// A soft keyboard may only tell the page how it has changed a field.
// Leave one character to be deleted so Backspace works at an empty prompt.
const placeholder = '\u00a0';

// A serial channel owns its socket and screen. No input is replayed and
// nothing that arrives over the socket is ever sent back to the controller.
export function Serial({ pane, machine, opening }: { pane: Pane; machine: string; opening?: string }) {
  const [attempt, setAttempt] = useState(0);
  const [state, setState] = useState<string | null>(null);
  const [view, setView] = useState<ReturnType<SerialScreen['view']> | null>(null);
  const [warn, setWarn] = useState(false);
  const [ctrl, setCtrl] = useState(false);
  const socket = useRef<WebSocket | null>(null);
  const keyboard = useRef<HTMLTextAreaElement>(null);
  const display = useRef<HTMLDivElement>(null);
  const { bound } = useSharing();
  const [screen] = useState(() => new SerialScreen());
  const follow = useRef(true);
  const { update, active } = pane;

  useEffect(() => {
    const stop = new AbortController();
    let drawing = 0;
    let ended = false;
    const finish = (why: string) => {
      if (ended) return;
      ended = true;
      update('serial', '');
      window.cancelAnimationFrame(drawing);
      socket.current?.close();
      socket.current = null;
      setState(why);
    };
    const begin = async () => {
      if (stop.signal.aborted) return;
      const params = new URLSearchParams({ machine });
      if (opening && !attempt) params.set('mcp', opening);
      const response = await fetch(`/api/sessions?${params}`, { method: 'POST', headers: { 'x-away': '1' }, signal: stop.signal });
      if (!response.ok) return finish('unavailable');
      const { ticket, session } = (await response.json()) as { ticket: string; session: string };
      if (ended || stop.signal.aborted) return;
      if (opening && !attempt) bound(opening, session);
      const ws = new WebSocket(`${location.protocol === 'https:' ? 'wss:' : 'ws:'}//${location.host}/session`);
      socket.current = ws;
      let ready = false;
      ws.onopen = () => { if (!ended) ws.send(begins(ticket, 800, 500, 0, 100)); };
      ws.onclose = () => finish(ready ? 'gap' : 'unavailable');
      ws.onmessage = ({ data }) => {
        if (ended || typeof data !== 'string') return;
        let message;
        try { message = JSON.parse(data); } catch { return finish('unavailable'); }
        if (message?.failed) return finish(message.failed.why || 'unavailable');
        if (message?.ended) return finish(message.ended === 'machine' ? 'gap' : message.ended);
        if (message?.asks) return finish('unavailable');
        if (message?.serial === 'ready') {
          ready = true;
          setState('ready');
          update('serial', session);
        } else if (ready && typeof message?.output === 'string') {
          screen.write(message.output);
          if (!drawing) drawing = window.requestAnimationFrame(() => {
            drawing = 0;
            setView(screen.view());
          });
        }
      };
    };
    setState(null);
    setView(null);
    setWarn(false);
    screen.write('\x1bc');
    follow.current = true;
    Promise.resolve().then(begin).catch(() => finish('unavailable'));
    return () => {
      ended = true;
      stop.abort();
      window.cancelAnimationFrame(drawing);
      if (socket.current?.readyState === WebSocket.OPEN) socket.current.send(leaves());
      socket.current?.close();
      socket.current = null;
      update('serial', '');
    };
  }, [machine, opening, attempt, update, bound, screen]);

  useLayoutEffect(() => {
    const field = keyboard.current;
    if (active && state === 'ready' && field) {
      field.focus({ preventScroll: true });
      field.setSelectionRange(placeholder.length, placeholder.length);
    } else setCtrl(false);
  }, [active, state]);
  useLayoutEffect(() => {
    const root = display.current;
    const cursor = root?.querySelector<HTMLElement>('.term-c9');
    if (root && cursor && follow.current) {
      const box = root.getBoundingClientRect();
      const caret = cursor.getBoundingClientRect();
      if (caret.bottom > box.bottom || caret.top < box.top || caret.left < box.left || caret.right > box.right)
        cursor.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    }
  }, [view, active]);

  if (state !== 'ready') return <ChannelStatus why={state} retry={() => setAttempt((n) => n + 1)} />;
  const send = (text: string) => {
    if (!text || !active || socket.current?.readyState !== WebSocket.OPEN) return;
    setWarn(false);
    setCtrl(false);
    pane.takeBack();
    follow.current = true;
    socket.current.send(JSON.stringify({ input: text }));
  };
  const key = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.nativeEvent.isComposing || event.key === 'Process' || event.metaKey || event.getModifierState('AltGraph')) return;
    // Shift+Tab leaves the field. Ctrl+Shift+C/V are the browser's copy/paste.
    if (event.shiftKey && event.key === 'Tab') return;
    if (event.ctrlKey && (event.key.toLowerCase() === 'v' || (event.shiftKey && event.key.toLowerCase() === 'c'))) return;
    const chunk = serialKey(event.key, event.ctrlKey || ctrl, event.altKey, screen.applicationKeys);
    if (chunk) {
      event.preventDefault();
      send(chunk);
    }
  };
  const typed = (text: string) => {
    if (new TextEncoder().encode(text).length > 4096 || /[\x00-\x1f\x7f-\x9f]/.test(text)) {
      setWarn(true);
      return;
    }
    send(ctrl ? serialKey(text, true, false, screen.applicationKeys) : text);
  };
  return (
    <div className="serial">
      <div className="serial-rows" ref={display} role="region" aria-label={t.terminal(pane.label)}
        tabIndex={active ? -1 : 0} onWheel={(event) => { follow.current = event.deltaY >= 0; }}
        onPointerUp={() => { if (active && !window.getSelection()?.toString()) keyboard.current?.focus({ preventScroll: true }); }}>
        {!view && <span role="status">{t.waiting}</span>}
        {view && <pre>{view.history && view.history + '\n'}{view.rows.map((row, n) => (
          <div key={n}>{row.map((run, i) => <span key={i} className={`term-c${run.tone}`}>{run.text}</span>)}</div>
        ))}</pre>}
      </div>
      {active && <>
        <textarea aria-label={t.terminal(pane.label)} autoComplete="off" spellCheck={false} autoCapitalize="none" autoCorrect="off"
          defaultValue={placeholder} ref={keyboard} className="serial-input" onKeyDown={key}
          onPaste={(event) => { event.preventDefault(); typed(event.clipboardData.getData('text/plain')); }}
          onChange={(event) => {
            if ((event.nativeEvent as InputEvent).isComposing) return;
            const field = event.target;
            const value = field.value;
            const text = value.startsWith(placeholder) ? value.slice(placeholder.length) : value;
            field.value = placeholder;
            field.setSelectionRange(placeholder.length, placeholder.length);
            if (!value) send('\x7f');
            else if (text === '\n') send('\r');
            else typed(text);
          }} />
        {warn && <div className="serial-warning" role="alert">{t.paste}</div>}
        <div className="serial-keys" role="group" aria-label={t.extra}>
          {['Escape', 'Tab', 'Ctrl', 'ArrowLeft', 'ArrowUp', 'ArrowDown', 'ArrowRight', 'Backspace', 'Enter'].map((name, i) =>
            <button type="button" key={name} aria-label={name === 'Escape' ? 'Esc (Escape)' : name} aria-pressed={name === 'Ctrl' ? ctrl : undefined}
              onPointerDown={(event) => event.preventDefault()} onClick={() => {
                if (name === 'Ctrl') setCtrl(!ctrl);
                else send(serialKey(name, ctrl, false, screen.applicationKeys));
                keyboard.current?.focus({ preventScroll: true });
              }}>{['esc', 'tab', 'ctrl', '←', '↑', '↓', '→', '⌫', '↵'][i]}</button>)}
        </div>
      </>}
    </div>
  );
}
