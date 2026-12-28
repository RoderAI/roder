use super::*;
use roder_api::events::EventEnvelope;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

pub(super) enum Wait {
    Poll(Duration),
    NativeIdle(Duration),
}

impl<C: AppClient> TuiApp<C> {
    pub(super) fn input_wait(&mut self, terminal: bool, next_tick: Instant, now: Instant) -> Wait {
        let wait = self.input_wait_without_scroll(terminal, next_tick, now);
        match (wait, self.next_scroll_frame(now)) {
            (Wait::Poll(wait), Some(frame)) => Wait::Poll(wait.min(frame)),
            (Wait::NativeIdle(wait), Some(frame)) => Wait::NativeIdle(wait.min(frame)),
            (wait, None) => wait,
        }
    }

    fn input_wait_without_scroll(&self, terminal: bool, next_tick: Instant, now: Instant) -> Wait {
        if !terminal && self.resume_history.pending.is_some() {
            // Deliver prefetched pages promptly even when a thread is otherwise idle.
            return Wait::Poll(Duration::from_millis(8));
        }
        if self.claude_menu.is_some() {
            return Wait::Poll(IDLE_POLL_TIMEOUT.min(Duration::from_millis(100)));
        }
        if terminal {
            let wait = if self.is_ui_live() {
                self.animation_poll_timeout(next_tick, now)
            } else {
                IDLE_POLL_TIMEOUT
            };
            let video = self.timeline.next_video_frame_in(now);
            return Wait::Poll(video.map_or(wait, |video| wait.min(video)));
        }
        if self.is_ui_live() || self.native_models.loading {
            // While streaming, batch events at the existing frame cadence.
            return Wait::Poll(Duration::from_millis(30));
        }
        // Background jobs complete independently of the event stream. Keep
        // polling their handles until delivery, even on a quiet connection.
        if !self.pending_turn_requests.is_empty()
            || self.native_models.login.is_some()
            || self.prompt_admission.awaiting_receipt()
            || self.source_copy.is_pending()
            || !self.remote_panel.is_attached()
        {
            return Wait::NativeIdle(IDLE_POLL_TIMEOUT);
        }
        Wait::NativeIdle(self.desktop_queue.time_until_refresh(now))
    }
}

impl Wait {
    pub(super) async fn next(
        self,
        surface: &mut surface::Surface<'_>,
        rx: &mut impl AppEventReceiver,
        events_open: &mut bool,
    ) -> anyhow::Result<(surface::Input, Option<Result<EventEnvelope, TryRecvError>>)> {
        let timeout = match self {
            Self::NativeIdle(timeout) if *events_open => timeout,
            Self::Poll(timeout) | Self::NativeIdle(timeout) => {
                return Ok((surface.input(timeout).await?, None));
            }
        };
        // Give keystrokes priority over a busy stream. The caller drains the
        // rest of the batch after handling input or the first received event.
        tokio::select! {
            biased;
            input = surface.input(timeout) => Ok((input?, None)),
            event = rx.recv() => {
                let first = event.map_err(|err| match err {
                    RecvError::Lagged(count) => TryRecvError::Lagged(count),
                    RecvError::Closed => {
                        // A closed receiver is permanently ready. Avoid a hot loop.
                        *events_open = false;
                        TryRecvError::Closed
                    }
                });
                Ok((surface::Input::Idle, Some(first)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::Event;
    use roder_api::events::{RoderEvent, RuntimeStarted};
    use roder_core::bus::EventBus;
    use surface::{Input, NativeSurface, Surface};

    fn emit(bus: &EventBus) -> u64 {
        bus.emit(RoderEvent::RuntimeStarted(RuntimeStarted {
            timestamp: time::OffsetDateTime::UNIX_EPOCH,
        }))
        .seq
    }

    #[tokio::test]
    async fn input_wins_without_consuming_ready_server_events() {
        let (mut host, port) = NativeSurface::new();
        let mut surface = Surface::Native(&mut host);
        let bus = EventBus::new(4);
        let mut rx = bus.subscribe();
        let mut open = true;
        let first = emit(&bus);
        let second = emit(&bus);
        port.input
            .send(NativeInput::Event(Event::Resize(80, 20)))
            .unwrap();
        let (input, pending) = Wait::NativeIdle(Duration::from_secs(1))
            .next(&mut surface, &mut rx, &mut open)
            .await
            .unwrap();
        assert!(matches!(input, Input::Event(Event::Resize(80, 20))));
        assert_eq!(surface.width().unwrap(), 80);
        assert!(pending.is_none());
        let (input, pending) = Wait::NativeIdle(Duration::from_secs(1))
            .next(&mut surface, &mut rx, &mut open)
            .await
            .unwrap();
        assert!(matches!(input, Input::Idle));
        assert_eq!(pending.unwrap().unwrap().seq, first);
        assert_eq!(rx.try_recv().unwrap().seq, second);
        assert!(open);
    }

    #[tokio::test]
    async fn lag_is_reported_and_closed_stream_stops_waking_idle_tabs() {
        let (mut host, port) = NativeSurface::new();
        let mut surface = Surface::Native(&mut host);
        let bus = EventBus::new(1);
        let mut rx = bus.subscribe();
        let mut open = true;
        emit(&bus);
        let last = emit(&bus);
        let (_, pending) = Wait::NativeIdle(Duration::from_secs(1))
            .next(&mut surface, &mut rx, &mut open)
            .await
            .unwrap();
        assert!(matches!(pending, Some(Err(TryRecvError::Lagged(1)))));
        assert_eq!(rx.try_recv().unwrap().seq, last);
        assert!(open);
        drop(bus);
        let (_, pending) = Wait::NativeIdle(Duration::from_secs(1))
            .next(&mut surface, &mut rx, &mut open)
            .await
            .unwrap();
        assert!(matches!(pending, Some(Err(TryRecvError::Closed))));
        assert!(!open);
        let (input, pending) = Wait::NativeIdle(Duration::from_millis(1))
            .next(&mut surface, &mut rx, &mut open)
            .await
            .unwrap();
        assert!(matches!(input, Input::Idle));
        assert!(pending.is_none());
        drop(port);
        let (input, _) = Wait::NativeIdle(Duration::from_secs(1))
            .next(&mut surface, &mut rx, &mut open)
            .await
            .unwrap();
        assert!(matches!(input, Input::Closed));
    }
}
