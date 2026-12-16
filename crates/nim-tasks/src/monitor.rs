use std::sync::Arc;

use futures_util::Stream;
use tokio_stream::wrappers::ReceiverStream;

use crate::Snapshot;

pub struct SystemMonitor {
    system: arc_swap::ArcSwap<sysinfo::System>,
}

impl SystemMonitor {
    pub fn new() -> nim_error::Result<Self> {
        Ok(Self {
            system: arc_swap::ArcSwap::new(Arc::new(sysinfo::System::new()?)),
        })
    }

    pub fn start(&self) -> impl Stream<Item = Snapshot> {
        let (tx, rx) = tokio::sync::mpsc::channel(10);
        tokio::spawn(async move {});
        ReceiverStream::new(rx)
    }
}
