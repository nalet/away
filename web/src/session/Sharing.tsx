// A grant belongs to one person, client and session. Requesting it never
// opens a machine. The only path to a new opening is the person's confirmation.
import { Banner, Button, Checkbox, Field, Modal, Select } from '@nalet/design-system';
import { Eye, Keyboard, Pause, Unlink } from 'lucide-react';
import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';

import { consoleOf, desktopOf, programOf } from '../place';
import { groupedConsoles } from '../machines';
import type { Machine } from '../machines';
import { texts } from '../texts';

type Grant = {
  id: string;
  machine: string;
  channel: 'kvm' | 'serial' | 'rdp' | 'vnc' | 'remoteapp';
  client: string;
  session?: string;
  opening: boolean;
  program?: string;
  write: boolean;
  state: 'pending' | 'reading' | 'control' | 'paused';
  expires: number;
};

type Action = 'decline' | 'read' | 'write' | 'control' | 'takeover' | 'pause' | 'resume' | 'stop';
type Act = (grant: Grant, action: Action, seconds?: number) => Promise<boolean>;

const t = texts.sharing;
const SharingContext = createContext<{
  grants: Grant[];
  stale: boolean;
  act: Act;
  review: (id: string) => void;
  bound: (id: string, session: string) => void;
  reclaim: (...sessions: string[]) => void;
}>({ grants: [], stale: false, act: async () => false, review: () => {}, bound: () => {}, reclaim: () => {} });

export const useSharing = () => useContext(SharingContext);

async function destination(grant: Grant): Promise<string> {
  const { channel, machine, program } = grant;
  if (channel === 'rdp' || channel === 'vnc') return desktopOf(machine);
  if (channel === 'remoteapp' && program) return programOf(machine, program);
  if (channel === 'kvm' || channel === 'serial') {
    // Use the public label for navigation. The server checks the original entry
    // again when it binds the grant to the ticket.
    const response = await fetch('/api/machines', { cache: 'no-store' });
    if (!response.ok) throw Error();
    const { machines } = (await response.json()) as { machines: Machine[] };
    const target = groupedConsoles(machines).find((one) => one.channels?.[channel]?.name === machine);
    if (target?.channels?.[channel]?.input === true) return consoleOf(target.name, channel);
  }
  throw Error();
}

export function Sharing({ name, go, children }: {
  name: string;
  go: (to: string, instead?: boolean, opening?: string) => void;
  children: ReactNode;
}) {
  const [grants, setGrants] = useState<Grant[]>([]);
  const [asked, setAsked] = useState<string | null>(null);
  const [stale, setStale] = useState(false);
  const [error, setError] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const pending = grants.filter((grant) => grant.state === 'pending');
  const selected = pending.find((grant) => grant.id === asked);
  const working = useRef(new Set<string>());
  const current = useRef(grants);
  current.current = grants;
  const alive = useRef(false);
  useEffect(() => {
    alive.current = true;
    return () => { alive.current = false; };
  }, []);
  useEffect(() => {
    const stop = new AbortController();
    let next = 0;
    const poll = async () => {
      try {
        const answer = await fetch('/api/mcp', {
          cache: 'no-store', headers: { accept: 'application/json' }, signal: AbortSignal.any([stop.signal, AbortSignal.timeout(8000)]),
        });
        if (!answer.ok) throw Error();
        const data = (await answer.json()) as { enabled: boolean; grants: Grant[] };
        if (stop.signal.aborted) return;
        setStale(false);
        setGrants(data.enabled ? data.grants : []);
        if (!data.enabled) return;
      } catch {
        if (stop.signal.aborted) return;
        // A lost reply is never evidence that sharing stopped.
        setStale(true);
      }
      next = window.setTimeout(poll, 2000);
    };
    void poll();
    return () => {
      stop.abort();
      window.clearTimeout(next);
    };
  }, [refresh]);

  const act: Act = useCallback(async (grant, action, seconds) => {
    if (working.current.has(grant.id)) return false;
    working.current.add(grant.id);
    setError(false);
    try {
      const opens = action === 'write' && grant.opening;
      const path = opens ? await destination(grant) : null;
      if (!alive.current) return false;
      const params = new URLSearchParams({ id: grant.id, action });
      if (seconds) params.set('seconds', String(seconds));
      const answer = await fetch(`/api/mcp?${params}`, { method: 'POST', headers: { 'x-away': '1' }, signal: AbortSignal.timeout(8000) });
      if (!answer.ok) throw Error();
      if (path && alive.current) go(path, false, grant.id);
      return true;
    } catch {
      setError(true);
      return false;
    } finally {
      working.current.delete(grant.id);
      setRefresh((n) => n + 1);
    }
  }, [go]);

  // An opening is bound only when the server hands out its ticket. Refresh
  // immediately so the person sees the controlling client on the first picture.
  const bound = useCallback((id: string, session: string) => {
    setGrants((before) => before.map((one) => one.id === id ? { ...one, session, state: 'control' } : one));
    setRefresh((n) => n + 1);
  }, []);

  // The gateway arbitrates input itself. Also reclaim the other channel in
  // a split view, even when it has a different ticket.
  const reclaim = useCallback((...sessions: string[]) => {
    for (const grant of current.current) {
      if (grant.state === 'control' && grant.session && sessions.includes(grant.session)) void act(grant, 'takeover');
    }
  }, [act]);
  return (
    <SharingContext.Provider value={{ grants, stale, act, review: setAsked, bound, reclaim }}>
      {children}
      {pending[0] && !selected && (
        <div className="share-request" role="status">
          <span>{t.asks(pending[0].client, pending[0].machine)}</span>
          <Button size="sm" onClick={() => setAsked(pending[0]!.id)}>{t.review}</Button>
        </div>
      )}
      {selected && <Request key={selected.id} grant={selected} name={name} close={() => setAsked(null)} error={error} />}
      {error && !selected && <div className="share-failure"><Banner state="error">{t.failed}</Banner><Button size="sm" onClick={() => setError(false)}>{t.dismiss}</Button></div>}
    </SharingContext.Provider>
  );
}

function Request({ grant, name, close, error }: { grant: Grant; name: string; close: () => void; error: boolean }) {
  const { act, stale } = useSharing();
  const [write, setWrite] = useState(false);
  const [seconds, setSeconds] = useState('600');
  const [busy, setBusy] = useState(false);
  const respond = async (action: 'decline' | 'read' | 'write') => {
    if (busy) return;
    setBusy(true);
    if (await act(grant, action, action === 'decline' ? undefined : Number(seconds))) close();
    setBusy(false);
  };
  const terminal = grant.channel === 'serial';
  return (
    <Modal open title={grant.opening ? t.openTitle : t.attachTitle} onClose={() => void respond('decline')}
      footer={<>
        <Button variant="ghost" disabled={busy} onClick={() => void respond('decline')}>{t.decline}</Button>
        <Button variant="primary" disabled={busy || stale || (grant.opening && !write)}
          onClick={() => void respond(write ? 'write' : 'read')}>{grant.opening ? t.allowOpen : write ? t.allowWrite : t.allowRead}</Button>
      </>}>
      <div className="share-grant">
        <p>{grant.opening ? t.opens : t.attaches}</p>
        <dl className="facts">
          <dt>{t.client}</dt><dd><bdi>{grant.client}</bdi></dd>
          <dt>{t.destination}</dt><dd><bdi>{grant.machine}</bdi> · {t.channels[grant.channel]}</dd>
          {grant.program && <><dt>{t.program}</dt><dd><bdi>{grant.program}</bdi></dd></>}
          {grant.session && <><dt>{t.session}</dt><dd><bdi>{grant.session}</bdi></dd></>}
          <dt>{t.as}</dt><dd>{name}</dd>
        </dl>
        <Field label={t.duration}>
          <Select value={seconds} onChange={(e) => setSeconds(e.target.value)}>
            {[60, 300, 600, 900].map((n) => <option key={n} value={n}>{t.minutes(n / 60)}</option>)}
          </Select>
        </Field>
        <div><Checkbox label={t.read} checked disabled /><p>{terminal ? t.readText : grant.channel === 'remoteapp' ? t.readPrograms : t.readScreen}</p></div>
        {grant.write && <div>
          <Checkbox label={t.write} checked={write} onChange={(e) => setWrite(e.target.checked)} />
          <p>{terminal ? t.writeText : t.writeScreen}</p>
        </div>}
        {(error || stale) && <p role="alert">{t.failed}</p>}
      </div>
    </Modal>
  );
}

export function GrantLine({ grant }: { grant: Grant }) {
  const { act, review, stale } = useSharing();
  const { state, write, expires, client, channel, machine } = grant;
  const controls = state === 'control';
  const Icon = controls ? Keyboard : state === 'paused' ? Pause : Eye;
  const left = Math.max(0, Math.ceil((expires * 1000 - Date.now()) / 60_000));
  return (
    <div className={controls ? 'grant-line controls' : 'grant-line'}>
      <Icon size={18} aria-hidden="true" />
      <div className="grant-facts">
        <strong><bdi>{client}</bdi> (AI) · {t.channels[channel]} · <bdi>{machine}</bdi></strong>
        <span role="status">{t.status[state]} · {state !== 'pending' && <>{write ? t.readWrite : t.read} · </>}{stale || !left ? t.checking : t.left(left)}</span>
      </div>
      <div className="grant-actions">
        {state === 'pending' ? <Button size="sm" onClick={() => review(grant.id)}>{t.review}</Button> : <>
          {controls && <Button size="sm" variant="primary" onClick={() => void act(grant, 'takeover')}>{t.takeBack}</Button>}
          {state === 'reading' && write && <Button size="sm" disabled={stale} onClick={() => void act(grant, 'control')}>{t.give}</Button>}
          <Button size="sm" variant="ghost" disabled={stale && state === 'paused'} onClick={() => void act(grant, state === 'paused' ? 'resume' : 'pause')}>
            {state === 'paused' ? t.resume : t.pause}
          </Button>
          <Button size="sm" leading={<Unlink size={14} aria-hidden="true" />} onClick={() => void act(grant, 'stop')}>{t.stop}</Button>
        </>}
      </div>
    </div>
  );
}

// Keep the client visible outside the machine's pixels. The canvas, pointer
// mapping and the touchpad all use the remaining room even on a phone.
export function Presence({ sessions }: { sessions: string[] }) {
  const { grants } = useSharing();
  const footer = useRef<HTMLDivElement>(null);
  const visible = grants.filter((grant) => grant.state !== 'pending' && grant.session && sessions.includes(grant.session));
  useLayoutEffect(() => {
    const bar = footer.current;
    if (!bar) return;
    const root = document.documentElement;
    const size = () => root.style.setProperty('--share-height', `${bar.offsetHeight}px`);
    const observer = new ResizeObserver(size);
    observer.observe(bar);
    size();
    return () => {
      observer.disconnect();
      root.style.removeProperty('--share-height');
    };
  }, [visible.length]);
  if (!visible.length) return null;
  return <div className="sharing" ref={footer}>{visible.map((grant) => <GrantLine key={grant.id} grant={grant} />)}</div>;
}
