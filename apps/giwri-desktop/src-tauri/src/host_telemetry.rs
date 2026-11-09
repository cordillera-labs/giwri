//! Read-only host resource telemetry for desktop instruments.
//!
//! The host reports measurements, not presentation-normalized channels. The
//! Hypillary owns the documented projection from these facts into its 0..100
//! visual controls. This keeps derived network activity out of the
//! authoritative host boundary.
//!
//! Worker count is deliberately absent until GIWRI exposes authoritative
//! execution-worker state. An absent value is materially different from zero.

use serde::Serialize;
#[cfg(target_os = "linux")]
use std::fs;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sysinfo::{Networks, System};

const MIN_SAMPLE_INTERVAL: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HostTelemetryProbe {
    pub available: bool,
    pub scope: &'static str,
    pub sampled_at_ms: u64,
    pub sample_interval_ms: u64,
    pub cpu_utilization_pct: Option<f32>,
    pub memory_total_bytes: Option<u64>,
    pub memory_available_bytes: Option<u64>,
    pub network_rx_bytes_per_sec: Option<u64>,
    pub network_tx_bytes_per_sec: Option<u64>,
    pub gpu_utilization_pct: Option<f32>,
    pub gpu_source: Option<&'static str>,
    pub workers: Option<u32>,
    pub message: Option<&'static str>,
}

pub(crate) struct HostTelemetrySampler {
    system: System,
    networks: Networks,
    last_sample: Instant,
}

impl HostTelemetrySampler {
    #[must_use]
    pub fn new() -> Self {
        Self {
            system: System::new_all(),
            networks: Networks::new_with_refreshed_list(),
            last_sample: Instant::now(),
        }
    }

    pub fn sample(&mut self) -> HostTelemetryProbe {
        if !sysinfo::IS_SUPPORTED_SYSTEM {
            return unavailable_probe("host resource telemetry is unsupported on this platform");
        }

        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.last_sample);
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        self.networks.refresh(true);
        self.last_sample = now;

        let elapsed_ms = u64::try_from(elapsed.as_millis())
            .unwrap_or(u64::MAX)
            .max(1);
        let cpu_ready = elapsed >= sysinfo::MINIMUM_CPU_UPDATE_INTERVAL;

        let rx_delta = self.networks.values().fold(0_u64, |total, network| {
            total.saturating_add(network.received())
        });
        let tx_delta = self.networks.values().fold(0_u64, |total, network| {
            total.saturating_add(network.transmitted())
        });

        let network_ready = elapsed >= MIN_SAMPLE_INTERVAL;
        let received_per_sec = network_ready.then(|| rx_delta.saturating_mul(1_000) / elapsed_ms);
        let transmitted_per_sec =
            network_ready.then(|| tx_delta.saturating_mul(1_000) / elapsed_ms);

        let total_memory = self.system.total_memory();
        let available_memory = self.system.available_memory();
        let memory_ready = total_memory > 0;

        let (gpu_utilization_pct, gpu_source) = host_gpu_utilization();

        HostTelemetryProbe {
            available: true,
            scope: "host",
            sampled_at_ms: unix_epoch_millis(),
            sample_interval_ms: elapsed_ms,
            cpu_utilization_pct: cpu_ready
                .then(|| self.system.global_cpu_usage().clamp(0.0, 100.0)),
            memory_total_bytes: memory_ready.then_some(total_memory),
            memory_available_bytes: memory_ready.then_some(available_memory.min(total_memory)),
            network_rx_bytes_per_sec: received_per_sec,
            network_tx_bytes_per_sec: transmitted_per_sec,
            gpu_utilization_pct,
            gpu_source,
            workers: None,
            message: None,
        }
    }
}

impl Default for HostTelemetrySampler {
    fn default() -> Self {
        Self::new()
    }
}

// Tauri's command macro hands managed State to a command by value; a
// reference is not a valid command argument.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn host_telemetry_probe(
    state: tauri::State<'_, Mutex<HostTelemetrySampler>>,
) -> HostTelemetryProbe {
    match state.lock() {
        Ok(mut sampler) => sampler.sample(),
        Err(_) => unavailable_probe("host telemetry sampler state is unavailable"),
    }
}

fn unavailable_probe(message: &'static str) -> HostTelemetryProbe {
    HostTelemetryProbe {
        available: false,
        scope: "host",
        sampled_at_ms: unix_epoch_millis(),
        sample_interval_ms: 0,
        cpu_utilization_pct: None,
        memory_total_bytes: None,
        memory_available_bytes: None,
        network_rx_bytes_per_sec: None,
        network_tx_bytes_per_sec: None,
        gpu_utilization_pct: None,
        gpu_source: None,
        workers: None,
        message: Some(message),
    }
}

fn unix_epoch_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| u64::try_from(duration.as_millis()).ok())
        .unwrap_or(0)
}

#[cfg(target_os = "linux")]
fn host_gpu_utilization() -> (Option<f32>, Option<&'static str>) {
    let Ok(cards) = fs::read_dir("/sys/class/drm") else {
        return (None, None);
    };

    let mut maximum: Option<f32> = None;
    for card in cards.flatten() {
        let name = card.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }

        let busy_path = card.path().join("device/gpu_busy_percent");
        let Ok(raw) = fs::read_to_string(busy_path) else {
            continue;
        };
        let Ok(value) = raw.trim().parse::<f32>() else {
            continue;
        };
        let value = value.clamp(0.0, 100.0);
        maximum = Some(maximum.map_or(value, |current| current.max(value)));
    }

    (maximum, maximum.map(|_| "linux-drm/gpu_busy_percent"))
}

#[cfg(not(target_os = "linux"))]
fn host_gpu_utilization() -> (Option<f32>, Option<&'static str>) {
    (None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_probe_never_fabricates_resource_values() {
        let probe = unavailable_probe("test");
        assert!(!probe.available);
        assert_eq!(probe.scope, "host");
        assert_eq!(probe.cpu_utilization_pct, None);
        assert_eq!(probe.memory_total_bytes, None);
        assert_eq!(probe.memory_available_bytes, None);
        assert_eq!(probe.network_rx_bytes_per_sec, None);
        assert_eq!(probe.network_tx_bytes_per_sec, None);
        assert_eq!(probe.gpu_utilization_pct, None);
        assert_eq!(probe.workers, None);
    }

    #[test]
    fn worker_channel_is_explicitly_unbound() {
        let probe = HostTelemetrySampler::new().sample();
        assert_eq!(probe.workers, None);
    }
}
