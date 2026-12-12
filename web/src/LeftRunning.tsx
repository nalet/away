// What a person left running on the machines of a farm: each session that is still open
// there, named for what it is, the programs in windows of their own or a desktop, with
// the programs that run in it. A click picks it up where it was left.
import { Chevron } from '@nalet/design-system';
import { AppWindow, Monitor } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';

import type { Program } from './machines';
import { desktopOf, inPlace, pickUpOf } from './place';
import { texts } from './texts';

// A session open on a machine of a farm, as the server says it: the farm, the machine of
// Away's through which it is picked up, whether it holds programs, whether it is in use
// on another device, since when it is as it is, in seconds since 1970, and the programs
// that run in it.
export interface Left {
  farm: string;
  machine: string;
  picks_up: boolean;
  in_use: boolean;
  since: number | null;
  programs: Program[];
}

// What the person left running, where it is asked for: asked when the page opens, and
// again when its window is looked at again. Nothing while it is being asked, and none
// where the server doesn't answer.
export function useLeftRunning(asked = true): Left[] | null {
  const [left, setLeft] = useState<Left[] | null>(null);
  const ask = useCallback(() => {
    fetch('/api/sessions', { headers: { accept: 'application/json' }, cache: 'no-store' })
      .then((answer) => (answer.ok ? (answer.json() as Promise<{ sessions: Left[] }>) : { sessions: [] }))
      .then(
        (answer) => setLeft(answer.sessions),
        () => setLeft((before) => before ?? []),
      );
  }, []);
  useEffect(() => {
    if (!asked) return;
    ask();
    window.addEventListener('focus', ask);
    return () => window.removeEventListener('focus', ask);
  }, [ask, asked]);
  return asked ? left : [];
}

// A moment as people read it: the time of day where it is today, and the day with it
// where it is not.
function when(seconds: number): string {
  const at = new Date(seconds * 1000);
  const today = at.toDateString() === new Date().toDateString();
  return today
    ? at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
    : at.toLocaleString([], { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
}

// The sessions left running, as cards: nothing where there are none.
export function LeftRunning({ left, go }: { left: Left[]; go: (to: string) => void }) {
  if (left.length === 0) return null;
  const t = texts.leftRunning;
  return (
    <section className="grp" aria-labelledby="left-running">
      <h2 className="gh" id="left-running">
        <Chevron size={14} aria-hidden="true" />
        {t.title} <span className="n">{left.length}</span>
      </h2>
      <ul className="mgrid">
        {left.map((session, nth) => {
          // programs in windows of their own are picked up as they were left; a desktop
          // is opened, and the farm gives back the one that was left
          const to = session.picks_up ? pickUpOf(session.machine) : desktopOf(session.machine);
          const what = session.picks_up ? t.apps : t.desktop;
          const Icon = session.picks_up ? AppWindow : Monitor;
          // a farm that is called what the card is says nothing more
          const farm = session.farm.toLowerCase() === what.toLowerCase() ? null : session.farm;
          const state = session.in_use ? t.inUse : session.since !== null ? t.leftAt(when(session.since)) : null;
          return (
            <li key={`${session.farm} ${session.machine} ${nth}`}>
              <a className="m left" href={to} onClick={inPlace(go, to)}>
                <Icon size={22} aria-hidden="true" />
                <span className="main">
                  <span className="name">{what}</span>
                  <span className="sub">{[farm, state].filter(Boolean).join(' · ')}</span>
                  {session.programs.length > 0 && (
                    <span className="running">
                      {session.programs.map((program) =>
                        program.icon ? <img key={program.name} src={program.icon} alt="" title={program.name} width={16} height={16} /> : null,
                      )}
                      <span className="names">{session.programs.map((program) => program.name).join(', ')}</span>
                    </span>
                  )}
                </span>
              </a>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
