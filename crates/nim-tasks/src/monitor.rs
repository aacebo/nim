use std::sync::Arc;

use arc_swap::ArcSwap;
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::{Cpu, Gpu, Memory, PCI, Snapshot};

pub struct SystemMonitor {
    guard: DropGuard,
    snapshot: Arc<ArcSwap<Snapshot>>,
    handle: tokio::task::JoinHandle<nim_error::Result<()>>,
}

impl SystemMonitor {
    pub fn start() -> Self {
        let token = CancellationToken::new();
        let cancellation = token.clone();
        let runtime = tokio::runtime::Handle::current();
        let snapshot = Arc::new(ArcSwap::from_pointee(Snapshot::default()));
        let handle = tokio::task::spawn_blocking({
            let snapshot = snapshot.clone();

            move || {
                runtime.block_on(async move {
                    let mut system = sysinfo::System::new()?;
                    let mut gpus = sysinfo::Gpus::new()?;
                    let mut interval =
                        tokio::time::interval(std::time::Duration::from_millis(500).max(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL));

                    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                    system.refresh_cpu_usage();
                    interval.tick().await;

                    loop {
                        tokio::select! {
                            biased;
                            _ = cancellation.cancelled() => break,
                            _ = interval.tick() => {
                                system.refresh_cpu_usage();
                                system.refresh_memory();
                                gpus.refresh(true);

                                snapshot.store(Snapshot {
                                    cpus: system.cpus().iter().map(|cpu| Cpu {
                                        vendor_id: cpu.vendor_id().to_string(),
                                        brand: cpu.brand().to_string(),
                                        name: cpu.name().to_string(),
                                        usage: cpu.usage(),
                                    }).collect(),
                                    gpus: gpus.iter().map(|gpu| Gpu {
                                        vendor: gpu.vendor().map(|v| v.to_string()),
                                        model: gpu.model().map(|v| v.to_string()),
                                        memory: Memory {
                                            free: match (gpu.total_memory(), gpu.used_memory()) {
                                                (Some(total), Some(used)) => total.saturating_sub(used),
                                                (Some(total), None) => total,
                                                _ => 0,
                                            },
                                            available: match (gpu.total_memory(), gpu.used_memory()) {
                                                (Some(total), Some(used)) => total.saturating_sub(used),
                                                (Some(total), None) => total,
                                                _ => 0,
                                            },
                                            total: gpu.total_memory().unwrap_or_default(),
                                        },
                                        pci: PCI {
                                            bus: gpu.pci().bus,
                                            device: gpu.pci().device,
                                            domain: gpu.pci().domain,
                                            function: gpu.pci().function,
                                        },
                                    }).collect(),
                                    memory: Memory {
                                        free: system.free_memory(),
                                        available: system.available_memory(),
                                        total: system.total_memory(),
                                    },
                                }.into());
                            }
                        }
                    }

                    Ok(())
                })
            }
        });

        Self {
            guard: token.drop_guard(),
            snapshot,
            handle,
        }
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.load_full()
    }

    pub async fn stop(self) -> nim_error::Result<()> {
        drop(self.guard);
        self.handle.await??;
        Ok(())
    }
}
