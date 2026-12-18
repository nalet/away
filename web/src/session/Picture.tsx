import { IconButton, Switch } from '@nalet/design-system';
import { MonitorCog } from 'lucide-react';
import { useEffect, useId, useState } from 'react';
import { texts } from '../texts';
import type { Graphics } from './graphics';

const t = texts.session.picture;

// The figures update independently of the canvas. When they are hidden the
// page sends no probes and runs no sampling timer.
export function Figures({ graphics, canvas, compact = false }: { graphics: Graphics; canvas: HTMLCanvasElement; compact?: boolean }) {
  const [reading, setReading] = useState(() => ({ ...graphics.sample(), fps: '—', rate: '—' }));
  useEffect(() => {
    let before = graphics.sample();
    graphics.probe();
    const timer = window.setInterval(() => {
      const now = graphics.sample();
      const seconds = (now.at - before.at) / 1000;
      if (seconds <= 0) return;
      const kbps = ((now.bytes - before.bytes) * 8) / (seconds * 1000);
      const rate = kbps < 1000 ? Math.round(kbps) + ' kbps' : (kbps / 1000).toFixed(1) + ' Mbps';
      const fps = Math.round((now.frames - before.frames) / seconds) + ' FPS';
      setReading({ ...now, fps, rate });
      before = now;
      graphics.probe();
    }, 1000);
    return () => window.clearInterval(timer);
  }, [graphics]);
  return (
    <dl className={compact ? 'figures pinned' : 'figures'} aria-label={t.figures}>
      <dt>{t.resolution}</dt><dd>{canvas.width} × {canvas.height}</dd>
      <dt>{t.codec}</dt><dd>{reading.codec ?? '—'}</dd>
      <dt>{t.drawn}</dt><dd>{reading.fps}</dd>
      <dt>{t.roundTrip}</dt><dd>{reading.ms === undefined ? '—' : reading.ms + ' ms'}</dd>
      <dt>{t.received}</dt><dd>{reading.rate}</dd>
    </dl>
  );
}

export function Picture({ graphics, canvas, open, toggle, resize, pinned, pin }: {
  graphics: Graphics;
  canvas: HTMLCanvasElement;
  open: boolean;
  toggle: (show: boolean) => void;
  resize: () => void;
  pinned: boolean;
  pin: (pinned: boolean) => void;
}) {
  const [smaller, setSmaller] = useState(graphics.smaller);
  const note = useId();
  return (
    <span
      className="menuof"
      onKeyDown={(event) => {
        if (event.key === 'Escape' && open) {
          event.stopPropagation();
          toggle(false);
          event.currentTarget.querySelector('button')?.focus();
        }
      }}
    >
      <IconButton variant="ghost" label={t.name} title={t.name} className={open ? 'is-open' : undefined} aria-expanded={open} onClick={() => toggle(!open)}>
        <MonitorCog size={16} aria-hidden="true" />
      </IconButton>
      {open && (
        <div className="sesspanel picture" role="group" aria-label={t.name}>
          <Switch label={t.performance} aria-describedby={note} checked={smaller} onChange={(event) => {
            const chosen = event.currentTarget.checked;
            setSmaller(chosen);
            graphics.choose(chosen);
            resize();
          }} />
          <p className="off" id={note}>{t.explain}</p>
          <Figures graphics={graphics} canvas={canvas} />
          <Switch label={t.keep} checked={pinned} onChange={(event) => pin(event.currentTarget.checked)} />
        </div>
      )}
    </span>
  );
}
