//! The health score on made-up states, and one real reading of the
//! machine, which only reads.

use base::{
    BatteryStatus, DiskStatus, HealthReason, MachineStatus, Sampler, Temperature, health_score,
};

fn calm() -> MachineStatus {
    MachineStatus {
        cpu_brand: "Example".to_string(),
        cpu: 12.0,
        cores: vec![10.0, 14.0],
        load: Some((1.0, 1.0, 1.0)),
        memory_total: 16_000,
        memory_available: 8_000,
        swap_total: 4_000,
        swap_used: 100,
        disks: vec![DiskStatus {
            name: "disk".to_string(),
            mount: "/".to_string(),
            total: 1_000,
            available: 500,
            removable: false,
        }],
        networks: Vec::new(),
        gpus: Vec::new(),
        temperatures: vec![Temperature {
            label: "cpu".to_string(),
            celsius: 50.0,
            critical: Some(105.0),
        }],
        batteries: vec![BatteryStatus {
            charge: 80.0,
            health: 95.0,
            state: "discharging",
            cycles: Some(120),
        }],
    }
}

#[test]
fn a_calm_machine_scores_full_marks() {
    assert_eq!(health_score(&calm()), (100, Vec::new()));
}

#[test]
fn each_problem_lowers_the_score_and_says_why() {
    let mut status = calm();
    status.memory_available = 800;
    status.swap_used = 3_000;
    status.disks[0].available = 50;
    status.temperatures[0].celsius = 95.0;
    status.cpu = 97.4;
    status.batteries[0].health = 70.0;
    let (score, reasons) = health_score(&status);
    assert_eq!(
        reasons,
        vec![
            HealthReason::MemoryNearlyFull {
                available_percent: 5
            },
            HealthReason::SwapHeavy { used_percent: 75 },
            HealthReason::DiskNearlyFull {
                mount: "/".to_string(),
                free_percent: 5
            },
            HealthReason::Hot {
                label: "cpu".to_string(),
                celsius: 95.0
            },
            HealthReason::BusyProcessor { percent: 97 },
            HealthReason::BatteryWorn { health_percent: 70 },
        ]
    );
    assert_eq!(score, 15);
}

#[test]
fn a_sensor_at_its_own_critical_mark_counts_as_hot() {
    let mut status = calm();
    status.temperatures[0].celsius = 80.0;
    status.temperatures[0].critical = Some(80.0);
    assert_eq!(health_score(&status).0, 85);
}

#[test]
fn two_mounts_of_one_space_count_once() {
    let mut status = calm();
    status.disks[0].available = 20;
    let mut data = status.disks[0].clone();
    data.mount = "/System/Volumes/Data".to_string();
    status.disks.push(data);
    assert_eq!(health_score(&status).0, 80);
}

#[test]
fn the_real_machine_can_be_read() {
    let mut sampler = Sampler::new().expect("sampler");
    std::thread::sleep(sysinfo_interval());
    let status = sampler.sample();
    assert!(status.memory_total > 0);
    assert!(!status.cores.is_empty());
    assert!(status.memory_available <= status.memory_total);
}

fn sysinfo_interval() -> std::time::Duration {
    std::time::Duration::from_millis(250)
}

#[test]
fn two_mounts_read_a_moment_apart_still_count_once() {
    // The figures a real machine gave: the same space, a few blocks apart.
    let mut status = calm();
    status.disks[0].total = 1_995_218_165_760;
    status.disks[0].available = 27_140_537_003;
    let mut data = status.disks[0].clone();
    data.mount = "/System/Volumes/Data".to_string();
    data.available = 27_140_532_907;
    status.disks.push(data);
    assert_eq!(health_score(&status).0, 80);

    // Another disk of the same size, with other free space, counts.
    status.disks[1].available = 10_000_000_000;
    assert_eq!(health_score(&status).0, 60);
}
