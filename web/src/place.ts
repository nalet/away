// Where in Away the browser is. Every view has an address of its own, so a link, a
// reload and the back button lead to it.
import { useCallback, useEffect, useState } from 'react';
import type { MouseEvent } from 'react';

export type View = 'home' | 'programs' | 'machines' | 'sessions' | 'administration' | 'settings';

export const addressOf: Record<View, string> = {
  home: '/',
  programs: '/programs',
  machines: '/machines',
  sessions: '/sessions',
  administration: '/administration',
  settings: '/settings',
};

// What Away says about itself: a page of the settings, with an address of its own.
export const ABOUT = '/settings/about';

export function viewAt(path: string): View | null {
  if (path === ABOUT) return 'settings';
  // a machine's page is a page of the machines, and the rules are a page of the administration
  if (/^\/machines\/[^/]+$/.test(path)) return 'machines';
  if (path === '/administration/rules' || path === '/administration/farms' || path === '/administration/passwords') return 'administration';
  const found = (Object.keys(addressOf) as View[]).find((view) => addressOf[view] === path);
  return found ?? null;
}

export type ConsoleView = 'kvm' | 'serial' | 'both';

export function consoleOf(name: string, view: ConsoleView = 'both'): string {
  return `/machines/${encodeURIComponent(name)}/console${view === 'both' ? '' : `/${view}`}`;
}

export function consoleAt(path: string): { machine: string; view: ConsoleView } | null {
  const [, machine, channel] = /^\/machines\/([^/]+)\/console(?:\/(kvm|serial))?$/.exec(path) ?? [];
  if (!machine) return null;
  try {
    return { machine: decodeURIComponent(machine), view: channel === 'kvm' || channel === 'serial' ? channel : 'both' };
  } catch {
    return null;
  }
}

// Where a machine's desktop is open.
export function desktopOf(name: string, method?: string): string {
  return `/machines/${encodeURIComponent(name)}/desktop${method ? `/${encodeURIComponent(method)}` : ''}`;
}

// Where a machine's programs are open: one session holds all of them, whichever opened
// it, and has one address. Reloading it, or a link to it, picks the session up as it is.
export function appsOf(machine: string): string {
  return `/machines/${encodeURIComponent(machine)}/apps`;
}

// The way to a program of a machine, as a link names it: it opens the session of the
// machine's programs and starts the program there. The address gives way to the
// session's own at once, and the program goes along with it, out of sight.
export function programOf(machine: string, program: string): string {
  return `/machines/${encodeURIComponent(machine)}/programs/${encodeURIComponent(program)}`;
}

// What a page's address opens, where it opens something: a machine's desktop, or the
// session of its programs.
export function sessionAt(path: string): { machine: string; apps: boolean; method?: string } | null {
  const [, machine, method, apps] = /^\/machines\/([^/]+)\/(?:desktop(?:\/(themselves|restricted-admin-sso))?|(apps))$/.exec(path) ?? [];
  if (!machine) return null;
  try {
    return { machine: decodeURIComponent(machine), apps: Boolean(apps), ...(method ? { method } : {}) };
  } catch {
    return null;
  }
}

// Where the browser is, and the program the session of programs there is to start, where
// the way there asked for one.
export interface Place {
  path: string;
  starts: string | null;
  // A single opening approved in this tab. A link or reload cannot reuse it.
  opening?: string;
}

// The place as the browser has it. An address that names a program, and the one that
// picked up what was left running before, give way to the session's own address: the
// program goes along in the browser's history, where neither a link nor a bookmark
// takes it.
function here(): Place {
  const path = window.location.pathname;
  const [, machine, named] = /^\/machines\/([^/]+)\/(?:programs\/([^/]+)|left-running)$/.exec(path) ?? [];
  if (machine) {
    let starts: string | null = null;
    try {
      starts = named ? decodeURIComponent(named) : null;
    } catch {
      starts = null;
    }
    const to = `/machines/${machine}/apps`;
    window.history.replaceState(starts === null ? null : { starts }, '', to + window.location.search);
    return { path: to, starts };
  }
  const starts = (window.history.state as { starts?: unknown } | null)?.starts;
  return { path, starts: typeof starts === 'string' ? starts : null };
}

// The program is no longer to be started where the browser comes back to this place: a
// reload, or the way forward to it again, picks up the session as it is.
export function started() {
  if ((window.history.state as { starts?: unknown } | null)?.starts !== undefined) window.history.replaceState(null, '', window.location.href);
}

// The address to come back to after signing in: the way to the program, where one is
// to be started, since nothing of the history goes along.
export function comeBackTo(place: Place): string {
  const session = sessionAt(place.path);
  const to = session?.apps && place.starts !== null ? programOf(session.machine, place.starts) : place.path;
  return to + window.location.search;
}

// Where the browser is, and the way to another place. Going instead leaves no step for
// the back button to come back to.
export function usePlace(): [Place, (to: string, instead?: boolean, opening?: string) => void] {
  const [place, setPlace] = useState(here);
  useEffect(() => {
    const moved = () => setPlace(here());
    window.addEventListener('popstate', moved);
    return () => window.removeEventListener('popstate', moved);
  }, []);
  const go = useCallback((to: string, instead?: boolean, opening?: string) => {
    if (instead) window.history.replaceState(null, '', to);
    else window.history.pushState(null, '', to);
    setPlace({ ...here(), opening });
  }, []);
  return [place, go];
}

// A link inside Away changes the view without loading the page anew. A click that asks
// for a new tab or a new window is left to the browser.
export function inPlace(go: (to: string) => void, to: string) {
  return (event: MouseEvent<HTMLAnchorElement>) => {
    if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    go(to);
  };
}
