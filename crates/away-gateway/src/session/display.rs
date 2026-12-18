//! There is at most one snapshot being packed per session and two batches in
//! transit. The browser's reader never has to wait for either packing or a
//! socket write to finish. The writer preserves the order of every message.
use super::*;
use crate::graphics::{self, Options};
use away_wire::Format;
use futures_util::Sink;
use std::future::Future;
use std::sync::atomic::AtomicU32;
use tokio::sync::mpsc;
use tokio::time::Instant;

type Pictures = Vec<(Area, Vec<u8>)>;

enum Delivery {
    Message(Message),
    Batch(u32, Pictures),
}

pub(super) struct Output(mpsc::Sender<Delivery>, Arc<AtomicU32>);

impl Output {
    pub(super) async fn tell(&self, what: ToBrowser<'_>) -> Result<(), ()> {
        if let ToBrowser::Probe(_) = what {
            // A measurement must never hold up input. A later probe can succeed.
            if self.0.capacity() <= ON_THEIR_WAY as usize {
                return Ok(());
            }
        }
        self.message(message(what)).await
    }

    pub(super) async fn message(&self, what: Message) -> Result<(), ()> {
        self.0.send(Delivery::Message(what)).await.map_err(|_| ())
    }
}

fn format(data: &[u8]) -> Format {
    match data {
        [0xff, 0xd8, ..] => Format::Jpeg,
        [0, 0, 0, 1, ..] => Format::H264,
        _ => Format::Png,
    }
}

pub(super) fn writer<S: Sink<Message> + Unpin>(mut sink: S) -> (Output, impl Future<Output = Result<(), S::Error>>) {
    // The extra slots are for small control messages. Flow limits the number of
    // whole pictures independently. A stalled browser cannot grow a write list.
    let (tx, mut rx) = mpsc::channel(16);
    let delivered = Arc::new(AtomicU32::new(0));
    let last = Arc::clone(&delivered);
    let send = async move {
        while let Some(item) = rx.recv().await {
            match item {
                Delivery::Message(what) => sink.send(what).await?,
                Delivery::Batch(number, pictures) => {
                    for (area, data) in pictures {
                        sink.feed(message(ToBrowser::Rectangle {
                            left: area.left as u16,
                            top: area.top as u16,
                            width: area.width as u16,
                            height: area.height as u16,
                            format: format(&data),
                            data: &data,
                        }))
                        .await?;
                    }
                    sink.send(message(ToBrowser::Drawn(number))).await?;
                    last.store(number, Ordering::Release);
                }
            }
        }
        Ok(())
    };
    (Output(tx, delivered), send)
}

/// Ignore duplicates and numbers outside the window, including across wrap.
/// Measure time through the browser's draw acknowledgement, not just encoding.
#[derive(Default)]
struct Flow {
    sent: u32,
    pending: VecDeque<(u32, Instant)>,
    slow: bool,
}

impl Flow {
    fn room(&self) -> bool {
        self.pending.len() < ON_THEIR_WAY as usize
    }

    fn send(&mut self, now: Instant) -> u32 {
        self.sent = self.sent.wrapping_add(1);
        self.pending.push_back((self.sent, now));
        self.sent
    }

    fn seen(&mut self, number: u32, now: Instant) {
        if let Some(i) = self.pending.iter().position(|(n, _)| *n == number) {
            let delay = now.duration_since(self.pending[i].1);
            self.pending.drain(..=i);
            // Hysteresis keeps a borderline connection from switching every frame.
            if delay >= Duration::from_millis(110) {
                self.slow = true;
            } else if delay < Duration::from_millis(60) {
                self.slow = false;
            }
        }
    }
}

const SETTLE: Duration = Duration::from_millis(425);

#[derive(Default)]
pub(super) struct Display {
    flow: Flow,
    options: Options,
    packing: Option<tokio::task::JoinHandle<Pictures>>,
    stale: bool,
    changed: Changed,
    restore: Changed,
    sharp_at: Option<Instant>,
}

impl Display {
    pub(super) fn redraw(&mut self, wide: usize, high: usize) {
        // Keep a running job until it completes. Repeated resizes must not build
        // up detached, memory-hungry encoders. Discard its old coordinates.
        self.stale = self.packing.is_some();
        self.changed = Changed::default();
        self.restore = Changed::default();
        self.sharp_at = None;
        self.change(Area { left: 0, top: 0, width: wide, height: high });
    }

    pub(super) fn negotiate(&mut self, jpeg: bool, h264: bool, wide: usize, high: usize) {
        // On a decoder failure the browser switches the codec off. Refresh even
        // on a completely idle desktop so a failed image cannot leave a hole.
        if (self.options.h264 && !h264) || (self.options.jpeg && !jpeg) {
            self.redraw(wide, high);
        }
        self.options = Options { jpeg, h264, pressured: false };
    }

    pub(super) fn seen(&mut self, number: u32, out: &Output) {
        // A guessed acknowledgement cannot release space for a queued image.
        if out.1.load(Ordering::Acquire).wrapping_sub(number) < ON_THEIR_WAY {
            self.flow.seen(number, Instant::now());
        }
    }

    pub(super) fn change(&mut self, area: Area) {
        self.changed.add(area);
    }

    pub(super) fn start(&mut self, picture: Pixels<'_>) {
        if self.packing.is_some() || !self.flow.room() {
            return;
        }
        // An area that changed before its deadline is already due for new
        // pixels. Sending a full PNG of it as well can swamp a slow connection.
        if !self.changed.is_empty() && !self.restore.is_empty() {
            self.restore.tiles.retain(|tile| !self.changed.tiles.contains(tile));
            if self.restore.is_empty() {
                self.sharp_at = None;
            }
        }
        let (areas, options) = if self.sharp_at.is_some_and(|at| at <= Instant::now()) {
            self.sharp_at = None;
            (self.restore.take(picture.width, picture.height), Options::default())
        } else if !self.changed.is_empty() {
            let options = Options { pressured: self.flow.slow || !self.flow.pending.is_empty(), ..self.options };
            (self.changed.take(picture.width, picture.height), options)
        } else {
            return;
        };
        self.packing = Some(graphics::pack(picture, areas, options));
    }

    // Cancel-safe. A read on either side can win the select while an encoder
    // runs. Its result stays in the handle for the next iteration.
    pub(super) async fn ready(&mut self) -> Result<Option<Pictures>, ()> {
        if let Some(job) = self.packing.as_mut() {
            let pictures = job.await.map_err(|_| ())?;
            self.packing = None;
            if std::mem::take(&mut self.stale) {
                return Ok(None);
            }
            if pictures.is_empty() {
                return Err(());
            }
            return Ok(Some(pictures));
        }
        if let Some(at) = self.sharp_at.filter(|_| self.flow.room()) {
            tokio::time::sleep_until(at).await;
            return Ok(None);
        }
        std::future::pending().await
    }

    pub(super) async fn send(&mut self, pictures: Pictures, out: &Output) -> Result<(), ()> {
        let now = Instant::now();
        for (area, data) in &pictures {
            if format(data) != Format::Png {
                self.restore.add(*area);
                self.sharp_at = Some(now + SETTLE);
            }
        }
        out.0.send(Delivery::Batch(self.flow.send(now), pictures)).await.map_err(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_tracks_only_outstanding_frames_and_survives_wrap() {
        let mut flow = Flow { sent: u32::MAX - 1, ..Default::default() };
        let now = Instant::now();
        assert_eq!(flow.send(now), u32::MAX);
        assert_eq!(flow.send(now), 0);
        assert!(!flow.room());
        flow.seen(2, now);
        assert!(!flow.room());
        flow.seen(0, now + Duration::from_millis(150));
        assert!(flow.room() && flow.slow);
        let n = flow.send(now);
        flow.seen(n, now + Duration::from_millis(10));
        assert!(!flow.slow);
    }

    #[tokio::test]
    async fn a_resize_or_decoder_failure_invalidates_work_in_flight() {
        let mut state = Display::default();
        state.negotiate(true, true, 128, 128);
        state.packing = Some(tokio::spawn(async { Vec::new() }));
        state.negotiate(true, false, 128, 128);
        assert!(state.ready().await.unwrap().is_none());
        assert_eq!(state.changed.take(128, 128), [Area { left: 0, top: 0, width: 128, height: 128 }]);
        state.packing = Some(tokio::spawn(async { Vec::new() }));
        state.redraw(64, 64);
        assert!(state.ready().await.unwrap().is_none());
        assert_eq!(state.changed.take(64, 64), [Area { left: 0, top: 0, width: 64, height: 64 }]);
    }

    #[tokio::test]
    async fn a_full_window_does_not_spend_its_next_slot_repairing_still_moving_pixels() {
        let mut display = Display::default();
        let (tx, _rx) = mpsc::channel(2);
        let out = Output(tx, Arc::default());
        let area = Area { left: 0, top: 0, width: 64, height: 64 };
        for _ in 0..2 {
            display.send(vec![(area, vec![0xff, 0xd8])], &out).await.unwrap();
        }
        display.sharp_at = Some(Instant::now());
        display.change(area);
        display.seen(1, &out);
        assert!(!display.flow.room());
        out.1.store(1, Ordering::Release);
        display.seen(1, &out);
        let pixels = vec![0; 64 * 64 * 4];
        display.start(Pixels { width: 64, height: 64, pixels: &pixels });
        assert!(display.changed.is_empty() && display.restore.is_empty());
        assert!(display.ready().await.unwrap().is_some());
    }

    #[tokio::test]
    async fn motion_is_repaired_exactly_when_another_region_is_active() {
        let mut state = Display::default();
        state.negotiate(true, false, 128, 128);
        let (out, mut rx) = mpsc::channel(2);
        let out = Output(out, Arc::default());
        let area = Area { left: 0, top: 0, width: 64, height: 64 };
        state.send(vec![(area, vec![0xff, 0xd8])], &out).await.unwrap();
        assert!(matches!(rx.recv().await, Some(Delivery::Batch(1, _))));
        state.sharp_at = Some(Instant::now());
        state.change(Area { left: 64, top: 64, ..area });
        let pixels = vec![100; 128 * 128 * 4];
        state.start(Pixels { pixels: &pixels, width: 128, height: 128 });
        let pictures = state.ready().await.unwrap().unwrap();
        assert_eq!(pictures[0].0, area);
        assert_eq!(format(&pictures[0].1), Format::Png);
        assert!(!state.changed.is_empty());
        assert!(state.restore.is_empty());
    }
}
