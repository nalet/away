import { Button, Spinner } from '@nalet/design-system';
import { Cable } from 'lucide-react';
import type { Channel } from '../machines';
import { texts } from '../texts';

export interface Pane {
  label: string;
  active: boolean;
  update: (channel: Channel, session: string) => void;
  takeBack: () => void;
}

export function ChannelStatus({ why, retry }: { why: string | null; retry: () => void }) {
  const t = texts.console;
  if (!why) return <div className="channel-status" role="status"><Spinner label={t.open} />{t.open}</div>;
  const messages: Record<string, string> = {
    busy: t.busy, unavailable: t.unavailable, disabled: t.disabled, 'another-identity': t.changed,
    ended: t.ended, disconnected: t.ended, gap: t.gap, uncertain: t.uncertain,
  };
  const problem = Object.hasOwn(messages, why) ? messages[why] : t.failed;
  return (
    <div className="channel-status">
      <Cable aria-hidden="true" />
      <p role="alert">{problem}</p>
      <Button onClick={retry}>{t.retry}</Button>
    </div>
  );
}
