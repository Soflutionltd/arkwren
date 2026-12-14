//! `status`: the state of the computer, once or again every few seconds.
//! Read only.

use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::{Value, json};

use super::{Context, Done, Failure, OK, interrupt_flag, print_json};
use crate::args::StatusArgs;
use crate::text::Lang;

fn reason_text(lang: Lang, reason: &base::HealthReason) -> String {
    match (lang, reason) {
        (Lang::En, base::HealthReason::MemoryNearlyFull { available_percent }) => {
            format!("memory nearly full ({available_percent} % free)")
        }
        (Lang::Fr, base::HealthReason::MemoryNearlyFull { available_percent }) => {
            format!("mémoire presque pleine ({available_percent} % libre)")
        }
        (Lang::En, base::HealthReason::SwapHeavy { used_percent }) => {
            format!("swap heavily used ({used_percent} %)")
        }
        (Lang::Fr, base::HealthReason::SwapHeavy { used_percent }) => {
            format!("mémoire d'échange très utilisée ({used_percent} %)")
        }
        (
            Lang::En,
            base::HealthReason::DiskNearlyFull {
                mount,
                free_percent,
            },
        ) => {
            format!("disk {mount} nearly full ({free_percent} % free)")
        }
        (
            Lang::Fr,
            base::HealthReason::DiskNearlyFull {
                mount,
                free_percent,
            },
        ) => {
            format!("disque {mount} presque plein ({free_percent} % libre)")
        }
        (Lang::En, base::HealthReason::Hot { label, celsius }) => {
            format!("{label} is hot ({celsius:.0} °C)")
        }
        (Lang::Fr, base::HealthReason::Hot { label, celsius }) => {
            format!("{label} chauffe ({celsius:.0} °C)")
        }
        (Lang::En, base::HealthReason::BusyProcessor { percent }) => {
            format!("processor busy ({percent} %)")
        }
        (Lang::Fr, base::HealthReason::BusyProcessor { percent }) => {
            format!("processeur très occupé ({percent} %)")
        }
        (Lang::En, base::HealthReason::BatteryWorn { health_percent }) => {
            format!("battery worn ({health_percent} % of its new capacity)")
        }
        (Lang::Fr, base::HealthReason::BatteryWorn { health_percent }) => {
            format!("batterie usée ({health_percent} % de sa capacité neuve)")
        }
    }
}

fn describe(
    lang: Lang,
    status: &base::MachineStatus,
    heavy: &[base::ProcessInfo],
) -> (Value, Vec<String>) {
    let (score, reasons) = base::health_score(status);
    let reasons_text: Vec<String> = reasons
        .iter()
        .map(|reason| reason_text(lang, reason))
        .collect();
    let mut text = vec![match lang {
        Lang::En => format!("Health {score}/100"),
        Lang::Fr => format!("Santé {score}/100"),
    }];
    text.extend(reasons_text.iter().map(|line| format!("  - {line}")));
    text.push(match lang {
        Lang::En => format!(
            "Processor {:.0} % ({}, {} cores)",
            status.cpu,
            status.cpu_brand,
            status.cores.len()
        ),
        Lang::Fr => format!(
            "Processeur {:.0} % ({}, {} cœurs)",
            status.cpu,
            status.cpu_brand,
            status.cores.len()
        ),
    });
    let used = status.memory_total.saturating_sub(status.memory_available);
    text.push(match lang {
        Lang::En => format!(
            "Memory {} used of {}, swap {} of {}",
            lang.size(used),
            lang.size(status.memory_total),
            lang.size(status.swap_used),
            lang.size(status.swap_total)
        ),
        Lang::Fr => format!(
            "Mémoire {} utilisés sur {}, échange {} sur {}",
            lang.size(used),
            lang.size(status.memory_total),
            lang.size(status.swap_used),
            lang.size(status.swap_total)
        ),
    });
    for disk in &status.disks {
        text.push(match lang {
            Lang::En => format!(
                "Disk {} {} free of {}",
                disk.mount,
                lang.size(disk.available),
                lang.size(disk.total)
            ),
            Lang::Fr => format!(
                "Disque {} {} libres sur {}",
                disk.mount,
                lang.size(disk.available),
                lang.size(disk.total)
            ),
        });
    }
    for gpu in &status.gpus {
        let usage = gpu
            .usage
            .map_or_else(String::new, |usage| format!(" {usage:.0} %"));
        text.push(match lang {
            Lang::En => format!("Graphics {}{usage}", gpu.model),
            Lang::Fr => format!("Carte graphique {}{usage}", gpu.model),
        });
    }
    let busy: Vec<&base::NetworkStatus> = status
        .networks
        .iter()
        .filter(|network| network.received_per_second + network.sent_per_second > 0)
        .collect();
    for network in &busy {
        text.push(match lang {
            Lang::En => format!(
                "Network {} in {}/s, out {}/s",
                network.name,
                lang.size(network.received_per_second),
                lang.size(network.sent_per_second)
            ),
            Lang::Fr => format!(
                "Réseau {} reçu {}/s, envoyé {}/s",
                network.name,
                lang.size(network.received_per_second),
                lang.size(network.sent_per_second)
            ),
        });
    }
    if let Some(hottest) = status
        .temperatures
        .iter()
        .max_by(|a, b| a.celsius.total_cmp(&b.celsius))
    {
        text.push(match lang {
            Lang::En => format!("Hottest sensor {} {:.0} °C", hottest.label, hottest.celsius),
            Lang::Fr => format!(
                "Capteur le plus chaud {} {:.0} °C",
                hottest.label, hottest.celsius
            ),
        });
    }
    for battery in &status.batteries {
        text.push(match lang {
            Lang::En => format!(
                "Battery {:.0} % ({}), health {:.0} %",
                battery.charge, battery.state, battery.health
            ),
            Lang::Fr => format!(
                "Batterie {:.0} % ({}), santé {:.0} %",
                battery.charge, battery.state, battery.health
            ),
        });
    }
    for process in heavy {
        text.push(match lang {
            Lang::En => format!(
                "  busy: {} ({:.0} %, {})",
                process.name,
                process.cpu,
                lang.size(process.memory)
            ),
            Lang::Fr => format!(
                "  actif : {} ({:.0} %, {})",
                process.name,
                process.cpu,
                lang.size(process.memory)
            ),
        });
    }
    let value = json!({
        "score": score,
        "reasons": reasons_text,
        "cpu": {"percent": status.cpu, "brand": status.cpu_brand, "cores": status.cores, "load": status.load.map(|(one, five, fifteen)| [one, five, fifteen])},
        "memory": {"total": status.memory_total, "available": status.memory_available, "swapTotal": status.swap_total, "swapUsed": status.swap_used},
        "disks": status.disks.iter().map(|disk| json!({"name": disk.name, "mount": disk.mount, "total": disk.total, "available": disk.available, "removable": disk.removable})).collect::<Vec<_>>(),
        "networks": status.networks.iter().map(|network| json!({"name": network.name, "receivedPerSecond": network.received_per_second, "sentPerSecond": network.sent_per_second})).collect::<Vec<_>>(),
        "gpus": status.gpus.iter().map(|gpu| json!({"model": gpu.model, "usage": gpu.usage, "memoryTotal": gpu.memory_total, "memoryUsed": gpu.memory_used})).collect::<Vec<_>>(),
        "temperatures": status.temperatures.iter().map(|sensor| json!({"label": sensor.label, "celsius": sensor.celsius, "critical": sensor.critical})).collect::<Vec<_>>(),
        "batteries": status.batteries.iter().map(|battery| json!({"charge": battery.charge, "health": battery.health, "state": battery.state, "cycles": battery.cycles})).collect::<Vec<_>>(),
        "busiest": heavy.iter().map(|process| json!({"pid": process.pid, "name": process.name, "cpu": process.cpu, "memory": process.memory})).collect::<Vec<_>>(),
    });
    (value, text)
}

fn busiest() -> Result<Vec<base::ProcessInfo>, Failure> {
    let mut list = base::list_processes().map_err(Failure::Error)?;
    list.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
    Ok(list.into_iter().take(5).collect())
}

pub(super) fn status(context: &Context, args: &StatusArgs, json: bool) -> Result<Done, Failure> {
    let lang = context.lang;
    let mut sampler = base::Sampler::new().map_err(Failure::Error)?;
    let heavy = busiest()?;
    let Some(seconds) = args.watch else {
        let (value, text) = describe(lang, &sampler.sample(), &heavy);
        return Ok(Done {
            code: OK,
            json: value,
            text,
        });
    };
    let interrupt = interrupt_flag()?;
    let pause = Duration::from_secs(seconds.clamp(1, 3600));
    let mut heavy = heavy;
    let mut samples = 0u64;
    while !interrupt.load(Ordering::SeqCst) {
        let (value, text) = describe(lang, &sampler.sample(), &heavy);
        if json {
            print_json("status", true, value);
        } else {
            println!("{}", text.join("\n"));
            println!();
        }
        samples += 1;
        if args.count.is_some_and(|count| samples >= count) {
            break;
        }
        let started = std::time::Instant::now();
        while started.elapsed() < pause && !interrupt.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(100));
        }
        heavy = busiest()?;
    }
    Ok(Done {
        code: OK,
        json: json!({ "samples": samples }),
        text: vec![match lang {
            Lang::En => format!("{samples} readings."),
            Lang::Fr => format!("{samples} relevés."),
        }],
    })
}
