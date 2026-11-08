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
