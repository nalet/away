import { Button, EmptyState, IconButton } from '@nalet/design-system';
import { ArrowLeftRight, Cable, Expand, Keyboard, Maximize, Minimize, Monitor, Server, Unplug } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';

import { pageOf, useMachines } from '../machines';
import type { Channel, Channels } from '../machines';
import type { ConsoleView } from '../place';
import { texts } from '../texts';
import { Serial } from './Serial';
import { BrowserSession } from './Session';
import { Presence, useSharing } from './Sharing';

const t = texts.console;
const channels: Channel[] = ['kvm', 'serial'];
const narrow = '(max-width: 820px), (max-height: 480px)';

type Props = { name: string; view: ConsoleView; go: (to: string) => void; opening?: string };

export function PhysicalConsole(props: Props) {
  const { name, view, go } = props;
  const [machines] = useMachines();
  useEffect(() => { document.title = `${name} · ${t.title} · ${texts.name}`; }, [name]);
  if (machines === 'asking') return <div className="fill" aria-busy="true" />;
  const ways = typeof machines === 'string' ? null : machines.find((one) => one.name === name)?.channels;
  if (!ways || (view !== 'both' && !ways[view])) {
    return <main className="stage">
      <EmptyState illustration="unknown" title={t.unavailable} actions={<Button onClick={() => go('/machines')}>{texts.views.machines}</Button>} />
    </main>;
  }
  return <Panes {...props} ways={ways} />;
}

// Keeping both components mounted when one pane is enlarged preserves its
// independent connection. Leaving a pane explicitly releases just that channel.
function Panes({ name, view, go, opening, ways }: Props & { ways: Channels }) {
  const [opened, setOpened] = useState(() => channels.filter((c) => ways[c] && (view === 'both' || c === view)));
  const [solo, setSolo] = useState<Channel | null>(null);
  const [small, setSmall] = useState(() => window.matchMedia(narrow).matches);
  const [mobile, setMobile] = useState<Channel>(opened[0]!);
  const [focus, setFocus] = useState<Channel | null>(null);
  const [running, setRunning] = useState({ kvm: '', serial: '' });
  const [full, setFull] = useState(!!document.fullscreenElement);
  const { grants, reclaim } = useSharing();
  const activeIds = useRef(running);
  activeIds.current = running;
  const update = useCallback((c: Channel, id: string) => {
    setRunning((all) => all[c] === id ? all : { ...all, [c]: id });
    if (!id) setFocus((before) => before === c ? null : before);
  }, []);
  const takeBack = useCallback(() => reclaim(...Object.values(activeIds.current)), [reclaim]);
  const current = opened.filter((c) => ways[c]);
  const only = current.length === 1 ? current[0] : small ? mobile : solo;
  const writer = grants.find((grant) => grant.state === 'control' && grant.session && Object.values(running).includes(grant.session));
  const end = () => go(pageOf(name));
  useEffect(() => {
    const query = window.matchMedia(narrow);
    const changed = () => { setSmall(query.matches); setFocus(null); setSolo(null); };
    const resized = () => setFull(!!document.fullscreenElement);
    // Keep the active terminal prompt and sharing controls above a phone keyboard.
    const viewport = window.visualViewport;
    const root = document.documentElement;
    const visible = () => {
      const y = viewport?.offsetTop ?? 0;
      const h = viewport?.height ?? window.innerHeight;
      root.style.setProperty('--console-top', `${y}px`);
      root.style.setProperty('--console-bottom', `${Math.max(0, window.innerHeight - h - y)}px`);
    };
    visible();
    viewport?.addEventListener('resize', visible);
    viewport?.addEventListener('scroll', visible);
    query.addEventListener('change', changed);
    document.addEventListener('fullscreenchange', resized);
    return () => {
      viewport?.removeEventListener('resize', visible);
      viewport?.removeEventListener('scroll', visible);
      root.style.removeProperty('--console-top');
      root.style.removeProperty('--console-bottom');
      query.removeEventListener('change', changed);
      document.removeEventListener('fullscreenchange', resized);
    };
  }, []);
  useEffect(() => { if (writer) setFocus(null); }, [writer?.id]);
  const choose = (c: Channel) => {
    if (!ways[c]) return;
    if (!current.includes(c)) setOpened([...current, c]);
    setMobile(c);
    if (solo !== c) setSolo(null);
    if (!running[c] || !ways[c].input) { setFocus(null); return; }
    takeBack();
    setFocus(c);
    const panel = document.getElementById(`area-${c}`);
    panel?.querySelector<HTMLElement>('canvas, textarea')?.focus({ preventScroll: true });
  };
  const leave = (c: Channel) => {
    const remaining = current.filter((one) => one !== c);
    if (!remaining[0]) return end();
    setOpened(remaining);
    setMobile(remaining[0]);
    setFocus(null);
    setSolo(null);
  };
  const fullscreen = full ? texts.session.unfill : texts.session.fill;
  return (
    <>
      <main className="physical-console">
        <header>
          <Server size={18} aria-hidden="true" />
          <h1>{name}</h1>
          {!small && ways.kvm && ways.serial && only && (
            <Button size="sm" leading={<ArrowLeftRight size={15} aria-hidden="true" />} onClick={() => { setOpened(channels); setSolo(null); }}>
              {t.both}
            </Button>
          )}
          {document.fullscreenEnabled && <IconButton label={fullscreen} title={fullscreen} variant="ghost"
            onClick={() => void (full ? document.exitFullscreen() : document.documentElement.requestFullscreen()).catch(() => undefined)}>
            {full ? <Minimize size={17} /> : <Maximize size={17} />}
          </IconButton>}
          <IconButton label={t.end} title={t.end} variant="ghost" onClick={end}><Unplug size={18} /></IconButton>
        </header>
        {small && <div className="console-switch" role="group" aria-label={t.switch}>
          {channels.map((c) => ways[c] && <button key={c} aria-pressed={only === c} onClick={() => choose(c)}>{t[c]}</button>)}
        </div>}
        <div className={only ? 'console-panes' : 'console-panes split'}>
          {channels.map((c) => {
            const machine = ways[c];
            if (!machine || !current.includes(c)) return null;
            const hidden = !!only && only !== c;
            const canType = machine.input === true;
            const active = !hidden && !!running[c] && canType && focus === c && !writer;
            const pane = { label: name, active, takeBack, update };
            const owns = writer?.session === running[c] && writer;
            const Icon = c === 'kvm' ? Monitor : Cable;
            return (
              <section key={machine.name} hidden={hidden} className={`console-channel${active ? ' input' : owns ? ' delegated' : ''}`} aria-label={t[c]}>
                <div className="channel-bar">
                  <button type="button" className="channel-focus" disabled={!running[c] || !canType} aria-pressed={active} onClick={() => choose(c)}>
                    <Icon size={16} aria-hidden="true" /><span>{t[c]}</span>
                    {running[c] && <span className="focus-status">
                      {canType && <Keyboard size={16} aria-hidden="true" />}
                      {owns ? texts.sharing.controls(owns.client) : !canType ? t.readOnly : active ? t.here : t.select}
                    </span>}
                  </button>
                  {!only && <IconButton label={t.only(t[c])} variant="ghost" size="sm" onClick={() => { setSolo(c); setFocus(null); }}><Expand size={15} /></IconButton>}
                  {current.length > 1 && <IconButton label={t.leave(t[c])} variant="ghost" size="sm" onClick={() => leave(c)}><Unplug size={15} /></IconButton>}
                </div>
                <div id={`area-${c}`} className="console-area">
                  {c === 'kvm' ? <BrowserSession name={machine.name} machine={machine} pane={pane} apps={false} starts={null}
                    opening={view === c ? opening : undefined} go={go} contact={null} />
                    : <Serial machine={machine.name} pane={pane} opening={view === c ? opening : undefined} />}
                  {c === 'kvm' && !active && running[c] && canType &&
                    <button className="console-select" aria-label={t.select} onClick={() => choose(c)} />}
                </div>
              </section>
            );
          })}
        </div>
      </main>
      <Presence sessions={Object.values(running)} />
    </>
  );
}
