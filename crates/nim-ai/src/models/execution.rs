#[cfg(any(target_os = "linux", target_os = "macos"))]
use burn::backend::{
    AutoGraphicsApi, Backend, CubeDevice, Dispatch, WgpuBackend, WgpuDevice, WgpuDeviceKind,
    wgpu::{RuntimeOptions, WgpuInitError, try_init_setup},
};
use burn::tensor::{
    DType, Device, DeviceType,
    quantization::{QuantScheme, QuantValue},
};

pub fn device() -> nim_error::Result<Option<DeviceType>> {
    match std::env::var("NIM_DEVICE") {
        Ok(value) => match value.as_str() {
            "auto" => Ok(None),
            "cpu" => Ok(Some(DeviceType::Cpu)),
            #[cfg(target_os = "linux")]
            "vulkan" => Ok(Some(DeviceType::Vulkan)),
            #[cfg(not(target_os = "linux"))]
            "vulkan" => Err(nim_error::Diagnostic::message("Vulkan is only supported on Linux")),
            #[cfg(target_os = "macos")]
            "metal" => Ok(Some(DeviceType::Metal)),
            #[cfg(not(target_os = "macos"))]
            "metal" => Err(nim_error::Diagnostic::message("Metal is only supported on macOS")),
            _ => Err(nim_error::Diagnostic::message(format!(
                "invalid NIM_DEVICE `{value}`; expected auto, cpu, vulkan, or metal"
            ))),
        },
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(err) => Err(nim_error::Diagnostic::message(format!("invalid NIM_DEVICE: {err}"))),
    }
}

pub fn precision() -> nim_error::Result<Option<DType>> {
    match std::env::var("NIM_MODEL_PRECISION") {
        Ok(value) => match value.as_str() {
            "auto" => Ok(None),
            "int4" => Ok(Some(DType::QFloat(QuantScheme::default().with_value(QuantValue::Q4S)))),
            "int8" => Ok(Some(DType::QFloat(QuantScheme::default().with_value(QuantValue::Q8S)))),
            "fp16" => Ok(Some(DType::F16)),
            "bf16" => Ok(Some(DType::BF16)),
            "fp32" => Ok(Some(DType::F32)),
            _ => Err(nim_error::Diagnostic::message(format!(
                "invalid NIM_MODEL_PRECISION `{value}`; expected auto, int4, int8, fp16, bf16, or fp32"
            ))),
        },
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(err) => Err(nim_error::Diagnostic::message(format!("invalid NIM_MODEL_PRECISION: {err}"))),
    }
}

pub async fn select_device(device: Option<DeviceType>, precision: Option<DType>) -> nim_error::Result<Device> {
    tokio::task::spawn_blocking(move || select_device_sync(device, precision))
        .await
        .map_err(|err| nim_error::Diagnostic::message(format!("device selection failed: {err}")))?
}

fn select_device_sync(device: Option<DeviceType>, precision: Option<DType>) -> nim_error::Result<Device> {
    let responsive = match std::env::var("NIM_GPU_MODE") {
        Ok(value) if value == "responsive" => true,
        Ok(value) if value == "throughput" => false,
        Ok(value) => {
            return Err(nim_error::Diagnostic::message(format!(
                "invalid NIM_GPU_MODE `{value}`; expected responsive or throughput"
            )));
        }
        Err(std::env::VarError::NotPresent) => cfg!(target_os = "linux"),
        Err(error) => return Err(nim_error::Diagnostic::message(format!("invalid NIM_GPU_MODE: {error}"))),
    };

    match device {
        None => match accelerated_device(responsive) {
            Ok(device) => Ok(device),
            Err(err) => {
                tracing::info!(reason = %err.source(), "accelerated device unavailable; using CPU");
                Ok(cpu_device(precision))
            }
        },
        Some(DeviceType::Cpu) => Ok(cpu_device(precision)),
        #[cfg(target_os = "linux")]
        Some(DeviceType::Vulkan) => select_vulkan(responsive),
        #[cfg(target_os = "macos")]
        Some(DeviceType::Metal) => select_metal(responsive),
        Some(device) => Err(nim_error::Diagnostic::message(format!(
            "unsupported device selection: {device:?}"
        ))),
    }
}

fn cpu_device(precision: Option<DType>) -> Device {
    if precision == Some(DType::BF16) {
        Device::flex()
    } else {
        Device::cpu()
    }
}

fn accelerated_device(responsive: bool) -> nim_error::Result<Device> {
    #[cfg(target_os = "linux")]
    return select_vulkan(responsive);

    #[cfg(target_os = "macos")]
    return select_metal(responsive);

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = responsive;
        Err(nim_error::Diagnostic::message("no accelerated backend for this platform"))
    }
}

#[cfg(target_os = "linux")]
fn select_vulkan(responsive: bool) -> nim_error::Result<Device> {
    select_gpu(WgpuBackend::Vulkan, "Vulkan", responsive)
}

#[cfg(target_os = "macos")]
fn select_metal(responsive: bool) -> nim_error::Result<Device> {
    if responsive {
        tracing::warn!("Metal queue priority is not controlled by responsive mode");
    }

    select_gpu(WgpuBackend::Metal, "Metal", false)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn select_gpu(backend: WgpuBackend, name: &str, low_priority: bool) -> nim_error::Result<Device> {
    static DEVICE: std::sync::Mutex<Option<(Device, bool)>> = std::sync::Mutex::new(None);

    let mut selected = DEVICE
        .lock()
        .map_err(|err| nim_error::Diagnostic::message(format!("{name} device lock failed: {err}")))?;

    if let Some((device, priority)) = &*selected {
        if *priority != low_priority {
            return Err(nim_error::Diagnostic::message(
                "GPU queue priority cannot be changed after initialization",
            ));
        }

        return Ok(device.clone());
    }

    let mut failures = Vec::new();

    for kind in [
        WgpuDeviceKind::DiscreteGpu(0),
        WgpuDeviceKind::IntegratedGpu(0),
        WgpuDeviceKind::VirtualGpu(0),
        WgpuDeviceKind::Other(0),
    ] {
        let seed = CubeDevice::Wgpu(WgpuDevice::new(kind).on(backend));
        let devices = match std::panic::catch_unwind(|| CubeDevice::enumerate(seed.to_id())) {
            Ok(devices) => devices,
            Err(err) => {
                failures.push(format!("device enumeration panicked: {}", panic_reason(err.as_ref())));
                continue;
            }
        };

        for id in devices {
            let CubeDevice::Wgpu(adapter) = CubeDevice::from_id(id) else {
                continue;
            };

            let device = Device::new(adapter.clone());
            let result = std::panic::catch_unwind(|| {
                let mut options = RuntimeOptions::try_default()?;
                options.low_priority = low_priority;
                try_init_setup::<AutoGraphicsApi>(&adapter, options).map(|_| ())
            });

            match result {
                Ok(Ok(())) => {
                    tracing::info!(target: "nim_ai::models", backend = name, runtime = %Dispatch::name(device.as_dispatch()), adapter = ?device.identity().map(|identity| identity.name), priority = if low_priority { "low" } else { "normal" }, "selected accelerated device");
                    *selected = Some((device.clone(), low_priority));
                    return Ok(device);
                }
                Ok(Err(err @ WgpuInitError::Registration { .. })) => {
                    if low_priority {
                        failures.push(format!("{err}; existing queue priority cannot be verified"));
                        continue;
                    }

                    let reused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| device.sync()));

                    match reused {
                        Ok(Ok(())) => {
                            tracing::info!(target: "nim_ai::models", backend = name, runtime = %Dispatch::name(device.as_dispatch()), adapter = ?device.identity().map(|identity| identity.name), "selected accelerated device");
                            *selected = Some((device.clone(), false));
                            return Ok(device);
                        }
                        Ok(Err(error)) => failures.push(format!("{err}; existing device failed: {error}")),
                        Err(error) => failures.push(format!("{err}; existing device panicked: {}", panic_reason(error.as_ref()))),
                    }
                }
                Ok(Err(err)) => failures.push(err.to_string()),
                Err(err) => failures.push(format!("device initialization panicked: {}", panic_reason(err.as_ref()))),
            }
        }
    }

    match failures.is_empty() {
        true => Err(nim_error::Diagnostic::message(format!("no {name} GPU devices found"))),
        false => Err(nim_error::Diagnostic::message(format!(
            "{name} initialization failed: {}",
            failures.join("; ")
        ))),
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn panic_reason(err: &(dyn std::any::Any + Send)) -> &str {
    err.downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| err.downcast_ref::<&str>().copied())
        .unwrap_or("unknown error")
}
