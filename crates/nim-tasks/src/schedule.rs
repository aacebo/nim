use crate::{Snapshot, SystemMonitor};

pub struct TaskScheduler {
    monitor: SystemMonitor,
}

impl TaskScheduler {
    pub fn new() -> Self {
        Self {
            monitor: SystemMonitor::start(),
        }
    }
}
