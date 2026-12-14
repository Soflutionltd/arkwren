//! The state of the computer, read only: processor, graphics card, memory
//! and swap, disks, network, temperatures, battery, and a health score that
//! says what lowered it. Nothing here changes anything.

use std::time::Instant;

use starship_battery::units::ratio::percent;
use sysinfo::{Components, Disks, Gpus, Networks, System};

#[derive(Debug, Clone, PartialEq)]
pub struct DiskStatus {
    pub name: String,
    pub mount: String,
    pub total: u64,
    pub available: u64,
    pub removable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NetworkStatus {
    pub name: String,
    /// Bytes per second over the last sampling interval.
    pub received_per_second: u64,
    pub sent_per_second: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GpuStatus {
    pub model: String,
    pub usage: Option<f32>,
    pub memory_total: Option<u64>,
    pub memory_used: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Temperature {
    pub label: String,
    pub celsius: f32,
    pub critical: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BatteryStatus {
    /// Charge, 0 to 100.
    pub charge: f32,
    /// What the battery can still hold compared with new, 0 to 100.
    pub health: f32,
    /// `charging`, `discharging`, `full`, `empty`, `paused` or `unknown`.
    pub state: &'static str,
    pub cycles: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MachineStatus {
    pub cpu_brand: String,
    /// Percent of all cores together.
    pub cpu: f32,
    /// Percent of each core.
    pub cores: Vec<f32>,
    /// One, five and fifteen minutes, where the system gives it.
    pub load: Option<(f64, f64, f64)>,
    pub memory_total: u64,
    pub memory_available: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub disks: Vec<DiskStatus>,
    pub networks: Vec<NetworkStatus>,
    pub gpus: Vec<GpuStatus>,
    pub temperatures: Vec<Temperature>,
    pub batteries: Vec<BatteryStatus>,
}

/// What lowered the health score, and by how much.
#[derive(Debug, Clone, PartialEq)]
pub enum HealthReason {
    MemoryNearlyFull { available_percent: u8 },
    SwapHeavy { used_percent: u8 },
    DiskNearlyFull { mount: String, free_percent: u8 },
    Hot { label: String, celsius: f32 },
    BusyProcessor { percent: u8 },
    BatteryWorn { health_percent: u8 },
}

impl HealthReason {
    pub fn penalty(&self) -> u8 {
        match self {
            Self::MemoryNearlyFull { .. } | Self::DiskNearlyFull { .. } => 20,
            Self::Hot { .. } => 15,
            Self::SwapHeavy { .. } | Self::BusyProcessor { .. } | Self::BatteryWorn { .. } => 10,
        }
    }
}

fn share(part: u64, whole: u64) -> Option<u8> {
    if whole == 0 {
        return None;
    }
    let value = (u128::from(part) * 100 / u128::from(whole)).min(100);
    u8::try_from(value).ok()
}

fn whole_percent(value: f32) -> u8 {
    // Held to 0..=100 first, so the cast cannot wrap.
    value.clamp(0.0, 100.0).round() as u8
}

/// The score out of 100 and each reason that lowered it. The thresholds are
/// plain: under 10 % of memory or of a disk free, more than half of the swap
/// used, a sensor at 90 °C or at its critical mark, the processor above 90 %,
/// a battery under 80 % of its new capacity.
pub fn health_score(status: &MachineStatus) -> (u8, Vec<HealthReason>) {
    let mut reasons = Vec::new();
    if let Some(available) = share(status.memory_available, status.memory_total)
        && available < 10
    {
        reasons.push(HealthReason::MemoryNearlyFull {
            available_percent: available,
        });
    }
    if let Some(used) = share(status.swap_used, status.swap_total)
        && used > 50
    {
        reasons.push(HealthReason::SwapHeavy { used_percent: used });
    }
    // Two mounts of one space (macOS shows the system volume and its data
    // volume) count once.
    // Their free space is read a moment apart, so it may differ by a few
    // blocks: up to a thousandth of the disk still means the same space.
    let mut spaces_seen: Vec<(u64, u64)> = Vec::new();
    for disk in &status.disks {
        let same_space = |&(total, available): &(u64, u64)| {
            total == disk.total && available.abs_diff(disk.available) <= disk.total / 1000
        };
        if spaces_seen.iter().any(same_space) {
            continue;
        }
        spaces_seen.push((disk.total, disk.available));
        if let Some(free) = share(disk.available, disk.total)
            && free < 10
        {
            reasons.push(HealthReason::DiskNearlyFull {
                mount: disk.mount.clone(),
                free_percent: free,
            });
        }
    }
    for sensor in &status.temperatures {
        let limit = sensor.critical.unwrap_or(90.0).min(90.0);
        if sensor.celsius >= limit {
            reasons.push(HealthReason::Hot {
                label: sensor.label.clone(),
                celsius: sensor.celsius,
            });
        }
    }
    if status.cpu > 90.0 {
        reasons.push(HealthReason::BusyProcessor {
            percent: whole_percent(status.cpu),
        });
    }
    for battery in &status.batteries {
        if battery.health < 80.0 {
            reasons.push(HealthReason::BatteryWorn {
                health_percent: whole_percent(battery.health),
            });
        }
    }
    let lost: u32 = reasons
        .iter()
        .map(|reason| u32::from(reason.penalty()))
        .sum();
    let score = 100u32.saturating_sub(lost);
    (u8::try_from(score).unwrap_or(0), reasons)
}

/// Keeps what is needed between two samples, so rates and processor use
/// cover the time in between.
pub struct Sampler {
    system: System,
    disks: Disks,
    networks: Networks,
    components: Components,
    gpus: Option<Gpus>,
    last: Instant,
}

impl Sampler {
    /// Takes a first reading; wait at least
    /// `sysinfo::MINIMUM_CPU_UPDATE_INTERVAL` before `sample`.
    pub fn new() -> Result<Self, String> {
        let mut system = System::new().map_err(|error| error.to_string())?;
        system.refresh_cpu_all();
        system.refresh_memory();
        Ok(Self {
            system,
            disks: Disks::new_with_refreshed_list().map_err(|error| error.to_string())?,
            networks: Networks::new_with_refreshed_list().map_err(|error| error.to_string())?,
            components: Components::new_with_refreshed_list().map_err(|error| error.to_string())?,
            // A machine whose graphics card cannot be read still has a status.
            gpus: Gpus::new_with_refreshed_list().ok(),
            last: Instant::now(),
        })
    }

    pub fn sample(&mut self) -> MachineStatus {
        self.system.refresh_cpu_all();
        self.system.refresh_memory();
        self.disks.refresh(true);
        self.networks.refresh(true);
        self.components.refresh(true);
        if let Some(gpus) = self.gpus.as_mut() {
            gpus.refresh(true);
        }
        let seconds = self.last.elapsed().as_secs_f64().max(0.001);
        self.last = Instant::now();
        // A float-to-integer cast saturates; the interval is never zero.
        let per_second = |bytes: u64| -> u64 { (bytes as f64 / seconds) as u64 };
        let mut disks: Vec<DiskStatus> = self
            .disks
            .iter()
            .map(|disk| DiskStatus {
                name: disk.name().to_string_lossy().into_owned(),
                mount: disk.mount_point().to_string_lossy().into_owned(),
                total: disk.total_space(),
                available: disk.available_space(),
                removable: disk.is_removable(),
            })
            .collect();
        disks.sort_by(|a, b| a.mount.cmp(&b.mount));
        let mut networks: Vec<NetworkStatus> = self
            .networks
            .iter()
            .map(|(name, data)| NetworkStatus {
                name: name.to_string_lossy().into_owned(),
                received_per_second: per_second(data.received()),
                sent_per_second: per_second(data.transmitted()),
            })
            .collect();
        networks.sort_by(|a, b| a.name.cmp(&b.name));
        let gpus = self.gpus.as_ref().map_or_else(Vec::new, |gpus| {
            gpus.into_iter()
                .map(|gpu| GpuStatus {
                    model: gpu.model().unwrap_or("").to_string(),
                    usage: gpu.usage(),
                    memory_total: gpu.total_memory(),
                    memory_used: gpu.used_memory(),
                })
                .collect()
        });
        let temperatures = self
            .components
            .iter()
            .filter_map(|component| {
                component.temperature().map(|celsius| Temperature {
                    label: component.label().to_string(),
                    celsius,
                    critical: component.critical(),
                })
            })
            .collect();
        MachineStatus {
            cpu_brand: self
                .system
                .cpus()
                .first()
                .map(|cpu| cpu.brand().to_string())
                .unwrap_or_default(),
            cpu: self.system.global_cpu_usage(),
            cores: self.system.cpus().iter().map(sysinfo::Cpu::usage).collect(),
            load: System::load_average()
                .ok()
                .map(|load| (load.one, load.five, load.fifteen)),
            memory_total: self.system.total_memory(),
            memory_available: self.system.available_memory(),
            swap_total: self.system.total_swap(),
            swap_used: self.system.used_swap(),
            disks,
            networks,
            gpus,
            temperatures,
            batteries: batteries(),
        }
    }
}

/// The batteries the system reports; none on a desktop computer.
fn batteries() -> Vec<BatteryStatus> {
    let Ok(manager) = starship_battery::Manager::new() else {
        return Vec::new();
    };
    let Ok(list) = manager.batteries() else {
        return Vec::new();
    };
    list.filter_map(Result::ok)
        .map(|battery| BatteryStatus {
            charge: battery.state_of_charge().get::<percent>(),
            health: battery.state_of_health().get::<percent>(),
            state: match battery.state() {
                starship_battery::State::Charging => "charging",
                starship_battery::State::Discharging => "discharging",
                starship_battery::State::Full => "full",
                starship_battery::State::Empty => "empty",
                starship_battery::State::Paused => "paused",
                starship_battery::State::Unknown => "unknown",
            },
            cycles: battery.cycle_count(),
        })
        .collect()
}
