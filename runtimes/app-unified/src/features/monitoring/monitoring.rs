use sysinfo::{Disks, Networks, ProcessesToUpdate, System, MINIMUM_CPU_UPDATE_INTERVAL};

pub struct Snapshot {
    pub cpu_percent: f32,
    pub used_memory: u64,
    pub total_memory: u64,
    pub process_count: usize,
    pub processes: Vec<ProcessRow>,
    pub disks: Vec<DiskRow>,
    pub networks: Vec<NetworkRow>,
}

pub struct DiskRow {
    pub mount: String,
    pub total: u64,
    pub available: u64,
}

pub struct NetworkRow {
    pub name: String,
    pub received: u64,
    pub transmitted: u64,
    pub receive_rate: Option<f64>,
    pub transmit_rate: Option<f64>,
}

pub struct ProcessRow {
    pub pid: String,
    pub name: String,
    pub cpu_percent: f32,
    pub memory: u64,
}

pub fn sample() -> Result<Snapshot, String> {
    let mut system = System::new_all().map_err(|error| error.to_string())?;
    std::thread::sleep(MINIMUM_CPU_UPDATE_INTERVAL);
    system.refresh_cpu_usage();
    system.refresh_memory();
    system.refresh_processes(ProcessesToUpdate::All, true);
    let mut processes = system
        .processes()
        .iter()
        .map(|(pid, process)| ProcessRow {
            pid: pid.to_string(),
            name: process.name().to_string_lossy().into_owned(),
            cpu_percent: process.cpu_usage(),
            memory: process.memory(),
        })
        .collect::<Vec<_>>();
    let process_count = processes.len();
    processes.sort_by(|left, right| {
        right
            .cpu_percent
            .total_cmp(&left.cpu_percent)
            .then(right.memory.cmp(&left.memory))
    });
    processes.truncate(30);
    let mut disks = Disks::new_with_refreshed_list()
        .map(|disks| {
            disks
                .iter()
                .filter(|disk| disk.total_space() > 0)
                .map(|disk| DiskRow {
                    mount: disk.mount_point().display().to_string(),
                    total: disk.total_space(),
                    available: disk.available_space(),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    disks.sort_by(|left, right| left.mount.cmp(&right.mount));
    disks.truncate(8);
    let mut networks = Networks::new_with_refreshed_list()
        .map(|networks| {
            networks
                .iter()
                .map(|(name, network)| NetworkRow {
                    name: name.to_string_lossy().into_owned(),
                    received: network.total_received(),
                    transmitted: network.total_transmitted(),
                    receive_rate: None,
                    transmit_rate: None,
                })
                .filter(|row| row.received > 0 || row.transmitted > 0)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    networks.sort_by(|left, right| {
        right
            .received
            .saturating_add(right.transmitted)
            .cmp(&left.received.saturating_add(left.transmitted))
            .then(left.name.cmp(&right.name))
    });
    networks.truncate(8);
    Ok(Snapshot {
        cpu_percent: system.global_cpu_usage(),
        used_memory: system.used_memory(),
        total_memory: system.total_memory(),
        process_count,
        processes,
        disks,
        networks,
    })
}

pub fn apply_network_rates(current: &mut Snapshot, previous: &Snapshot, elapsed_seconds: f64) {
    if !elapsed_seconds.is_finite() || !(1.0..=15.0).contains(&elapsed_seconds) {
        return;
    }
    for row in &mut current.networks {
        let Some(before) = previous.networks.iter().find(|old| old.name == row.name) else {
            continue;
        };
        row.receive_rate = row
            .received
            .checked_sub(before.received)
            .map(|bytes| bytes as f64 / elapsed_seconds);
        row.transmit_rate = row
            .transmitted
            .checked_sub(before.transmitted)
            .map(|bytes| bytes as f64 / elapsed_seconds);
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_network_rates, NetworkRow, Snapshot};

    fn snapshot(received: u64, transmitted: u64) -> Snapshot {
        Snapshot {
            cpu_percent: 0.0,
            used_memory: 0,
            total_memory: 0,
            process_count: 0,
            processes: Vec::new(),
            disks: Vec::new(),
            networks: vec![NetworkRow {
                name: "eth0".to_owned(),
                received,
                transmitted,
                receive_rate: None,
                transmit_rate: None,
            }],
        }
    }

    #[test]
    fn calculates_network_rates_and_skips_reset_counters() {
        let previous = snapshot(1000, 3000);
        let mut current = snapshot(3000, 1000);
        apply_network_rates(&mut current, &previous, 2.0);
        assert_eq!(current.networks[0].receive_rate, Some(1000.0));
        assert_eq!(current.networks[0].transmit_rate, None);
        let mut too_soon = snapshot(4000, 4000);
        apply_network_rates(&mut too_soon, &current, 0.5);
        assert_eq!(too_soon.networks[0].receive_rate, None);
        apply_network_rates(&mut too_soon, &current, 60.0);
        assert_eq!(too_soon.networks[0].receive_rate, None);
    }
}
