#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Snapshot {
    pub cpus: Vec<Cpu>,
    pub gpus: Vec<Gpu>,
    pub memory: Memory,
}

#[derive(Debug, Default, Copy, Clone, serde::Serialize)]
pub struct Memory {
    pub free: u64,
    pub available: u64,
    pub total: u64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Cpu {
    pub vendor_id: String,
    pub brand: String,
    pub name: String,
    pub usage: f32,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Gpu {
    pub pci: PCI,
    pub model: Option<String>,
    pub vendor: Option<String>,
    pub memory: Memory,
}

#[derive(Debug, Copy, Clone, serde::Serialize)]
pub struct PCI {
    pub domain: u32,
    pub bus: u32,
    pub device: u32,
    pub function: u32,
}
