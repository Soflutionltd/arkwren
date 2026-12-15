//! The running processes, and ending one. A process is ended only if it
//! belongs to the person running this program, is not on the protected
//! list, and is still the very process that was shown: same number, same
//! start time, same name. It is asked to stop (SIGTERM on Unix); nothing
//! forces it.

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, Signal, System, UpdateKind};

/// One running process, as shown to the person.
#[derive(Debug, Clone, PartialEq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    /// Seconds since the Unix epoch. With `pid`, names this process alone.
    pub start_time: u64,
    /// Percent of one core, over the sampling interval.
    pub cpu: f32,
    /// Resident memory in bytes.
    pub memory: u64,
    /// Started by the person running this program.
    pub own: bool,
    /// Never ended here.
    pub protected: bool,
}

/// Processes the system or the session needs, by exact name. Ending them
/// logs the person out, breaks the desktop or loses data.
const PROTECTED: &[&str] = &[
    "kernel_task",
    "launchd",
    "WindowServer",
    "loginwindow",
    "Finder",
    "Dock",
    "SystemUIServer",
    "ControlCenter",
    "coreaudiod",
    "mds",
    "mds_stores",
    "systemd",
    "init",
    "Xorg",
    "Xwayland",
    "gnome-shell",
    "plasmashell",
    "kwin_wayland",
    "kwin_x11",
    "pipewire",
    "pulseaudio",
    "dbus-daemon",
    "System",
    "Registry",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "svchost.exe",
    "dwm.exe",
    "explorer.exe",
];

fn is_protected(name: &str, pid: u32, own_pid: u32) -> bool {
    pid <= 1 || pid == own_pid || PROTECTED.iter().any(|item| item.eq_ignore_ascii_case(name))
}

fn refreshed() -> Result<System, String> {
    let mut system = System::new().map_err(|error| error.to_string())?;
    let kind = ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_user(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    Ok(system)
}

/// The running processes, busiest first. CPU use needs two samples, taken
/// `sysinfo::MINIMUM_CPU_UPDATE_INTERVAL` apart.
pub fn list_processes() -> Result<Vec<ProcessInfo>, String> {
    let mut sampler = ProcessSampler::new()?;
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    sampler.sample()
}

/// Keep the previous CPU reading instead of sleeping on every UI tick.
pub struct ProcessSampler(System);

impl ProcessSampler {
    pub fn new() -> Result<Self, String> {
        refreshed().map(Self)
    }
    pub fn sample(&mut self) -> Result<Vec<ProcessInfo>, String> {
        let system = &mut self.0;
        let kind = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_user(UpdateKind::Always);
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        let own_pid = std::process::id();
        let own_user = system
            .process(Pid::from_u32(own_pid))
            .and_then(|process| process.user_id().cloned())
            .ok_or("the user running this program is unknown")?;
        let mut list: Vec<ProcessInfo> = system
            .processes()
            .iter()
            .map(|(pid, process)| {
                let name = process.name().to_string_lossy().into_owned();
                let pid = pid.as_u32();
                ProcessInfo {
                    protected: is_protected(&name, pid, own_pid),
                    own: process.user_id() == Some(&own_user),
                    pid,
                    name,
                    start_time: process.start_time(),
                    cpu: process.cpu_usage(),
                    memory: process.memory(),
                }
            })
            .collect();
        list.sort_by(|left, right| {
            right
                .cpu
                .total_cmp(&left.cpu)
                .then(right.memory.cmp(&left.memory))
        });
        Ok(list)
    }
}

/// Why a process was not asked to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndRefusal {
    /// It ended, or its number now names another process.
    NotTheSame,
    Protected,
    /// Another user's, or the system's.
    NotOwn,
    /// The system refused the signal, or it cannot be sent here.
    Failed,
}

/// Asks the process shown as (`pid`, `start_time`, `name`) to stop.
pub fn end_process(pid: u32, start_time: u64, name: &str) -> Result<(), EndRefusal> {
    let system = checked(pid, start_time, name)?;
    let process = system
        .process(Pid::from_u32(pid))
        .ok_or(EndRefusal::NotTheSame)?;
    match process.kill_with(Signal::Term) {
        Some(true) => Ok(()),
        _ => Err(EndRefusal::Failed),
    }
}

fn checked(pid: u32, start_time: u64, name: &str) -> Result<System, EndRefusal> {
    let system = refreshed().map_err(|_| EndRefusal::Failed)?;
    let process = system
        .process(Pid::from_u32(pid))
        .ok_or(EndRefusal::NotTheSame)?;
    if process.start_time() != start_time || process.name().to_string_lossy() != name {
        return Err(EndRefusal::NotTheSame);
    }
    let own_pid = std::process::id();
    if is_protected(name, pid, own_pid) {
        return Err(EndRefusal::Protected);
    }
    let own_user = system
        .process(Pid::from_u32(own_pid))
        .and_then(|process| process.user_id());
    if own_user.is_none() || process.user_id() != own_user {
        return Err(EndRefusal::NotOwn);
    }
    Ok(system)
}

#[cfg(target_os = "macos")]
fn regular_app(
    process: &ProcessInfo,
) -> Option<objc2::rc::Retained<objc2_app_kit::NSRunningApplication>> {
    use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication};
    if process.protected || !process.own || process.start_time == 0 {
        return None;
    }
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(
        process.pid.try_into().ok()?,
    )?;
    (app.activationPolicy() == NSApplicationActivationPolicy::Regular && !app.isTerminated())
        .then_some(app)
}

/// Only offer a normal AppKit quit, never a signal or a forced exit.
#[cfg(target_os = "macos")]
pub fn can_quit_app(process: &ProcessInfo) -> bool {
    regular_app(process).is_some()
}

#[cfg(target_os = "macos")]
pub fn request_app_quit(process: &ProcessInfo) -> Result<(), EndRefusal> {
    let app = regular_app(process).ok_or(EndRefusal::Protected)?;
    let _verified = checked(process.pid, process.start_time, &process.name)?;
    if !app.isTerminated() && app.terminate() {
        Ok(())
    } else {
        Err(EndRefusal::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_program_and_the_system_are_protected() {
        let list = list_processes().expect("processes");
        let me = list
            .iter()
            .find(|process| process.pid == std::process::id())
            .expect("this program");
        assert!(me.protected && me.own);
        assert_eq!(
            end_process(me.pid, me.start_time, &me.name),
            Err(EndRefusal::Protected)
        );
        assert!(is_protected("launchd", 400, 9));
        assert!(is_protected("anything", 1, 9));
    }
}
