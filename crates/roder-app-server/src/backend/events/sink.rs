use super::*;

pub(in crate::backend) struct SessionEventSink<'a> {
    pub runtime: &'a Runtime,
    pub ephemeral: bool,
}

impl SessionEventSink<'_> {
    pub async fn emit(&self, event: RoderEvent) {
        if self.ephemeral {
            self.live(event);
        } else {
            self.runtime.emit(event).await;
        }
    }

    pub fn live(&self, event: RoderEvent) {
        self.runtime.bus.emit(event);
    }
}
