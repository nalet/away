// A grant belongs to one person, client and session. The person confirms
// each request or opts this browser into a specific serial policy.
import { Banner, Button, Checkbox, Field, Modal, Select } from '@nalet/design-system';
import { Eye, Keyboard, Pause, Unlink } from 'lucide-react';
import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';

import { consoleOf, desktopOf, programOf, viewAt } from '../place';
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
  standing?: boolean;
  program?: string;
  write: boolean;
  state: 'pending' | 'reading' | 'control' | 'paused';
  expires: number;
};

type Standing = { client: string; machines: string[]; policy: string };
type Status = { enabled: boolean; grants: Grant[]; standing?: Standing };

type Action = 'decline' | 'read' | 'write' | 'control' | 'takeover' | 'pause' | 'resume' | 'stop';
type Act = (grant: Grant, action: Action, seconds?: number, automatic?: () => boolean) => Promise<boolean>;

const t = texts.sharing;
const SharingContext = createContext<{
  grants: Grant[];
  stale: boolean;
  permission?: ReactNode;
  automatic?: boolean;
  act: Act;
  review: (id: string) => void;
  bound: (id: string, session: string) => void;
  reclaim: (...sessions: string[]) => void;
}>({ grants: [], stale: false, act: async () => false, review: () => {}, bound: () => {}, reclaim: () => {} });

export const useSharing = () => useContext(SharingContext);

// Only the server's opaque policy fingerprint is persisted. It binds the
// signed-in person, delegated client, thread and exact serial targets.
const preference = 'away.serial.approval';
function remembered(): string | null {
  try { return window.localStorage.getItem(preference); } catch { return null; }
}

async function status(signal?: AbortSignal): Promise<Status> {
  const timeout = AbortSignal.timeout(8000);
  const answer = await fetch('/api/mcp', {
    cache: 'no-store', headers: { accept: 'application/json' }, signal: signal ? AbortSignal.any([signal, timeout]) : timeout,
  });
  if (!answer.ok) throw Error();
  return answer.json();
}

async function change(id: string, action: Action, seconds?: number) {
  const params = new URLSearchParams({ id, action });
  if (seconds) params.set('seconds', String(seconds));
  const answer = await fetch(`/api/mcp?${params}`, { method: 'POST', headers: { 'x-away': '1' }, signal: AbortSignal.timeout(8000) });
  if (!answer.ok) throw Error();
}

function matches(grant: Grant, policy: Standing) {
  return grant.standing === true && grant.channel === 'serial' && !grant.program
    && grant.client === policy.client && policy.machines.includes(grant.machine);
}

function availableTab() {
  const view = viewAt(location.pathname);
  return (view === 'home' || view === 'sessions' || view === 'machines' || view === 'programs')
    && !document.querySelector('dialog[open], [aria-modal="true"]');
}

function eligible(grant: Grant, policy: Standing, grants: Grant[]) {
  if (grant.state !== 'pending' || grant.expires * 1000 <= Date.now() || !matches(grant, policy)) return false;
  if (grant.opening ? (!grant.write || grant.session || !availableTab()) : !grant.session) return false;
  // A new request cannot undo a pause or a takeover on an existing grant.
  return !grants.some((other) => other.state !== 'pending' && other.channel === 'serial'
    && other.machine === grant.machine && (other.client === grant.client || other.state === 'paused'));
}

async function destination(grant: Grant): Promise<string> {
  const { channel, machine, program } = grant;
  if (channel === 'rdp' || channel === 'vnc') return desktopOf(machine);
  if (channel === 'remoteapp' && program) return programOf(machine, program);
  if (channel === 'kvm' || channel === 'serial') {
    // Use the public label for navigation. The server checks the original entry
    // again when it binds the grant to the ticket.
    const response = await fetch('/api/machines', { cache: 'no-store', signal: AbortSignal.timeout(8000) });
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
  const [standing, setStanding] = useState<Standing>();
  const [saved, setSaved] = useState(remembered);
  const [reviewing, setReviewing] = useState<string | null>(null);
  const [revoking, setRevoking] = useState(false);
  const automatic = !!standing?.policy && saved === standing.policy;
  const tried = useRef(new Set<string>());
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
    const sync = (event: StorageEvent) => {
      if (!event.key || event.key === preference) {
        setSaved(remembered());
        setRefresh((n) => n + 1);
      }
    };
    window.addEventListener('storage', sync);
    return () => { alive.current = false; window.removeEventListener('storage', sync); };
  }, []);
  useEffect(() => {
    const stop = new AbortController();
    let next = 0;
    const poll = async () => {
      try {
        const data = await status(stop.signal);
        if (stop.signal.aborted) return;
        setStale(false);
        const policy = data.enabled && data.standing?.policy && data.standing.machines.length ? data.standing : undefined;
        setStanding(policy);
        setReviewing((shown) => shown === policy?.policy ? shown : null);
        setGrants(data.enabled ? data.grants : []);
        for (const id of tried.current) {
          if (!data.grants.some((one) => one.id === id && one.state === 'pending')) tried.current.delete(id);
        }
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

  const act: Act = useCallback(async (grant, action, seconds, stillAllowed) => {
    if (working.current.has(grant.id)) return false;
    working.current.add(grant.id);
    setError(false);
    try {
      const opens = action === 'write' && grant.opening;
      const path = opens ? await destination(grant) : null;
      if (!alive.current || (stillAllowed && !stillAllowed())) return false;
      await change(grant.id, action, seconds);
      // Recheck after the network round trip. A person may have started a
      // session in this tab or revoked approval in another while we waited.
      if (stillAllowed && (!alive.current || !stillAllowed())) {
        await change(grant.id, 'stop');
        return false;
      }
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

  // One tab at a time checks the current request with Away, then responds.
  // A queued copy of an old poll must never issue another grant or ticket.
  const blocked = useRef(false);
  blocked.current = stale || !!selected || reviewing !== null || revoking || !automatic;
  const path = location.pathname;
  useEffect(() => {
    if (!standing || blocked.current || !navigator.locks) return;
    const one = grants.find((g) => !tried.current.has(g.id) && eligible(g, standing, grants));
    if (!one) return;
    const permitted = () => alive.current && !blocked.current && remembered() === standing.policy
      && (!one.opening || (location.pathname === path && availableTab()));
    void navigator.locks.request(preference, { ifAvailable: true }, async (lock) => {
      if (!lock || !permitted() || tried.current.has(one.id)) return;
      const fresh = await status();
      const rule = fresh.standing;
      const request = fresh.grants.find((g) => g.id === one.id);
      if (!permitted() || !fresh.enabled || !rule || rule.policy !== standing.policy || !request
        || request.session !== one.session || request.opening !== one.opening || request.write !== one.write
        || request.machine !== one.machine || request.client !== one.client || !eligible(request, rule, fresh.grants)) return;
      tried.current.add(one.id);
      await act(request, request.write ? 'write' : 'read', 600, permitted);
    }).catch(() => setError(true));
  }, [act, automatic, grants, path, reviewing, selected, stale, standing, revoking]);

  const allow = () => {
    if (!standing || reviewing !== standing.policy || stale || !navigator.locks) return;
    try {
      window.localStorage.setItem(preference, standing.policy);
      setSaved(standing.policy);
      setReviewing(null);
      setError(false);
    } catch {
      setError(true);
    }
  };
  const revoke = async () => {
    if (!standing || revoking) return;
    setRevoking(true);
    setError(false);
    try {
      // Clear first. Even an unavailable server must not leave this browser
      // authorised for more requests. Stop matching active grants afterwards.
      try {
        if (window.localStorage.getItem(preference) === standing.policy) window.localStorage.removeItem(preference);
      } catch {
        // Still revoke live grants if the browser refuses access to storage.
        setError(true);
      }
      setSaved(null);
      setReviewing(null);
      const stop = async () => {
        const fresh = await status().catch(() => null);
        const active = (fresh?.grants ?? current.current).filter((g) => g.state !== 'pending' && matches(g, standing));
        const results = await Promise.allSettled(active.map((g) => change(g.id, 'stop')));
        if (!fresh || results.some((r) => r.status === 'rejected')) setError(true);
      };
      if (navigator.locks) await navigator.locks.request(preference, stop);
      else await stop();
    } catch {
      setError(true);
    } finally {
      setRevoking(false);
      setRefresh((n) => n + 1);
    }
  };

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
  const permission = standing && (
    <div className="serial-approval">
      <span><bdi>{standing.client}</bdi> · {automatic ? t.untilRevoked : t.approvalOff}</span>
      <Button size="sm" onClick={() => { setError(false); setReviewing(standing.policy); }}>{t.approvals}</Button>
      {automatic && <Button size="sm" disabled={revoking} onClick={() => void revoke()}>{t.revoke}</Button>}
    </div>
  );
  return (
    <SharingContext.Provider value={{ grants, stale, act, review: setAsked, bound, reclaim, permission, automatic }}>
      {children}
      {standing && reviewing === standing.policy && (
        <Modal open title={t.approvals} onClose={() => setReviewing(null)} footer={<>
          <Button variant="ghost" onClick={() => setReviewing(null)}>{t.cancel}</Button>
          {automatic ? <Button disabled={revoking} onClick={() => void revoke()}>{t.revoke}</Button>
            : <Button variant="primary" disabled={stale || revoking || !navigator.locks} onClick={allow}>{t.allowBrowser}</Button>}
        </>}>
          <div className="share-grant">
            <p>{t.approves}</p>
            <dl className="facts">
              <dt>{t.client}</dt><dd><bdi>{standing.client}</bdi></dd>
              <dt>{t.as}</dt><dd><bdi>{name}</bdi></dd>
              <dt>{t.targets}</dt><dd>{standing.machines.map((machine) => <div key={machine}><bdi>{machine}</bdi></div>)}</dd>
            </dl>
            <p>{t.renew}</p>
            <p>{t.remember}</p>
            {!navigator.locks && <p role="alert">{t.unsupported}</p>}
            {(error || stale) && <p role="alert">{t.failed}</p>}
          </div>
        </Modal>
      )}
      {pending[0] && !selected && !reviewing && !(standing && viewAt(path) === 'sessions') && (
        <div className="share-request" role="status">
          <span>{t.asks(pending[0].client, pending[0].machine)}</span>
          <Button size="sm" onClick={() => setAsked(pending[0]!.id)}>{t.review}</Button>
        </div>
      )}
      {selected && <Request key={selected.id} grant={selected} name={name} close={() => setAsked(null)} error={error} />}
      {error && !selected && !reviewing && <div className="share-failure"><Banner state="error">{t.failed}</Banner><Button size="sm" onClick={() => setError(false)}>{t.dismiss}</Button></div>}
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
  const { grants, permission, automatic } = useSharing();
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
  }, [visible.length, automatic]);
  if (!visible.length && !automatic) return null;
  return (
    <div className="sharing" ref={footer}>
      {visible.map((grant) => <GrantLine key={grant.id} grant={grant} />)}
      {automatic && permission}
    </div>
  );
}
