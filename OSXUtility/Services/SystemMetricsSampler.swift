import Darwin
import Foundation
import IOKit
import MachO

actor SystemMetricsSampler {
    private var previousCPUTicks: (idle: UInt64, total: UInt64)?
    private var previousNetworkCounters: (received: UInt64, sent: UInt64, time: Date)?
    private var previousSwapCounters: (ins: UInt64, outs: UInt64, time: Date)?

    func resetBaselines() {
        previousCPUTicks = nil
        previousNetworkCounters = nil
        previousSwapCounters = nil
    }

    func sample(metrics: Set<MenuBarMetric>, includeDetailedMemory: Bool = false) -> SystemMetricsSnapshot {
        var snapshot = SystemMetricsSnapshot()

        if metrics.contains(.cpu) {
            snapshot.cpuUsage = readCPUUsage()
        } else {
            previousCPUTicks = nil
        }

        if metrics.contains(.memory) || includeDetailedMemory {
            if let memory = readMemoryStatistics(includeSwapRates: includeDetailedMemory) {
                snapshot.memoryUsage = memory.menuBarUsagePercent
                if includeDetailedMemory {
                    snapshot.memoryTotalBytes = memory.totalBytes
                    snapshot.memoryUsedBytes = memory.usedBytes
                    snapshot.memoryFreeBytes = memory.freeBytes
                    snapshot.memoryActiveBytes = memory.activeBytes
                    snapshot.memoryWiredBytes = memory.wiredBytes
                    snapshot.memoryCompressedBytes = memory.compressedBytes
                    snapshot.memoryPressure = memory.pressure
                    snapshot.swapInBytesPerSecond = memory.swapInBytesPerSecond
                    snapshot.swapOutBytesPerSecond = memory.swapOutBytesPerSecond
                }
            }
        } else {
            previousSwapCounters = nil
        }

        if metrics.contains(.storage) {
            snapshot.storageUsage = readStorageUsage()
        }

        if metrics.contains(.network) {
            let rates = readNetworkRates()
            snapshot.networkUploadBytesPerSecond = rates?.sent
            snapshot.networkDownloadBytesPerSecond = rates?.received
        } else {
            previousNetworkCounters = nil
        }

        if !metrics.isDisjoint(with: [.gpu, .sensor, .fan]) {
            let acceleratorStats = readAcceleratorStats()
            if metrics.contains(.gpu) {
                snapshot.gpuUsage = acceleratorStats.compactMap(\.utilization).max()
            }
            if metrics.contains(.sensor) {
                snapshot.temperatureCelsius = acceleratorStats.compactMap(\.temperature).max()
            }
            if metrics.contains(.fan) {
                snapshot.fanSpeedRPM = acceleratorStats.compactMap(\.fanSpeedRPM).max()
            }
        }

        return snapshot
    }

    private func readCPUUsage() -> Double? {
        var load = host_cpu_load_info_data_t()
        var count = mach_msg_type_number_t(
            MemoryLayout<host_cpu_load_info_data_t>.size / MemoryLayout<integer_t>.size
        )
        let result = withUnsafeMutablePointer(to: &load) { pointer in
            pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics(mach_host_self(), HOST_CPU_LOAD_INFO, $0, &count)
            }
        }
        guard result == KERN_SUCCESS else { return nil }

        let user = UInt64(load.cpu_ticks.0)
        let system = UInt64(load.cpu_ticks.1)
        let idle = UInt64(load.cpu_ticks.2)
        let nice = UInt64(load.cpu_ticks.3)
        let total = user + system + idle + nice

        defer { previousCPUTicks = (idle, total) }
        guard let previousCPUTicks else { return nil }

        let totalDelta = total &- previousCPUTicks.total
        let idleDelta = idle &- previousCPUTicks.idle
        guard totalDelta > 0 else { return nil }
        let activeDelta = totalDelta > idleDelta ? totalDelta - idleDelta : 0
        return min(100, Double(activeDelta) / Double(totalDelta) * 100)
    }

    private func readMemoryStatistics(includeSwapRates: Bool) -> MemoryStatistics? {
        var statistics = vm_statistics64_data_t()
        var count = mach_msg_type_number_t(
            MemoryLayout<vm_statistics64_data_t>.size / MemoryLayout<integer_t>.size
        )
        let result = withUnsafeMutablePointer(to: &statistics) { pointer in
            pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics64(mach_host_self(), HOST_VM_INFO64, $0, &count)
            }
        }
        guard result == KERN_SUCCESS else { return nil }

        var pageSize: vm_size_t = 0
        guard host_page_size(mach_host_self(), &pageSize) == KERN_SUCCESS, pageSize > 0 else { return nil }
        let totalBytes = ProcessInfo.processInfo.physicalMemory
        guard totalBytes > 0 else { return nil }

        let pageSizeBytes = UInt64(pageSize)
        let activeBytes = UInt64(statistics.active_count) * pageSizeBytes
        let wiredBytes = UInt64(statistics.wire_count) * pageSizeBytes
        let compressedBytes = UInt64(statistics.compressor_page_count) * pageSizeBytes
        let menuBarUsedBytes = min(totalBytes, activeBytes + wiredBytes + compressedBytes)
        let freePages = UInt64(statistics.free_count) + UInt64(statistics.speculative_count)
        let freeBytes = min(totalBytes, freePages * pageSizeBytes)
        let usedBytes = totalBytes - freeBytes
        let swapRates = includeSwapRates
            ? swapActivityRates(statistics: statistics, pageSizeBytes: pageSizeBytes)
            : (input: nil, output: nil)
        if !includeSwapRates { previousSwapCounters = nil }

        return MemoryStatistics(
            totalBytes: totalBytes,
            usedBytes: usedBytes,
            freeBytes: freeBytes,
            activeBytes: activeBytes,
            wiredBytes: wiredBytes,
            compressedBytes: compressedBytes,
            menuBarUsagePercent: Double(menuBarUsedBytes) / Double(totalBytes) * 100,
            pressure: includeSwapRates ? readMemoryPressure() : nil,
            swapInBytesPerSecond: swapRates.input,
            swapOutBytesPerSecond: swapRates.output
        )
    }

    private func swapActivityRates(
        statistics: vm_statistics64_data_t,
        pageSizeBytes: UInt64
    ) -> (input: Double?, output: Double?) {
        let now = Date()
        let current = (ins: UInt64(statistics.swapins), outs: UInt64(statistics.swapouts), time: now)
        defer { previousSwapCounters = current }
        guard let previousSwapCounters else { return (0, 0) }
        let elapsed = now.timeIntervalSince(previousSwapCounters.time)
        guard elapsed > 0,
              current.ins >= previousSwapCounters.ins,
              current.outs >= previousSwapCounters.outs else {
            return (0, 0)
        }

        return (
            input: Double(current.ins - previousSwapCounters.ins) * Double(pageSizeBytes) / elapsed,
            output: Double(current.outs - previousSwapCounters.outs) * Double(pageSizeBytes) / elapsed
        )
    }

    private func readMemoryPressure() -> SystemMetricsSnapshot.MemoryPressure? {
        var level: Int32 = 0
        var size = MemoryLayout<Int32>.size
        guard sysctlbyname("kern.memorystatus_vm_pressure_level", &level, &size, nil, 0) == 0 else {
            return nil
        }

        switch level {
        case 1: return .normal
        case 2: return .warning
        case 4: return .critical
        default: return .normal
        }
    }

    private struct MemoryStatistics {
        let totalBytes: UInt64
        let usedBytes: UInt64
        let freeBytes: UInt64
        let activeBytes: UInt64
        let wiredBytes: UInt64
        let compressedBytes: UInt64
        let menuBarUsagePercent: Double
        let pressure: SystemMetricsSnapshot.MemoryPressure?
        let swapInBytesPerSecond: Double?
        let swapOutBytesPerSecond: Double?
    }

    private func readStorageUsage() -> Double? {
        let keys: Set<URLResourceKey> = [.volumeTotalCapacityKey, .volumeAvailableCapacityForImportantUsageKey]
        guard let values = try? URL(fileURLWithPath: "/").resourceValues(forKeys: keys),
              let totalCapacity = values.volumeTotalCapacity,
              let available = values.volumeAvailableCapacityForImportantUsage,
              totalCapacity > 0 else {
            return nil
        }
        let total = Int64(totalCapacity)
        let used = max(0, total - available)
        return min(100, Double(used) / Double(total) * 100)
    }

    private func readNetworkRates() -> (received: Double, sent: Double)? {
        guard let counters = readNetworkCounters() else { return nil }
        let now = Date()
        defer { previousNetworkCounters = (counters.received, counters.sent, now) }
        guard let previousNetworkCounters else { return nil }

        let elapsed = now.timeIntervalSince(previousNetworkCounters.time)
        guard elapsed > 0 else { return nil }
        return (
            received: Double(counters.received &- previousNetworkCounters.received) / elapsed,
            sent: Double(counters.sent &- previousNetworkCounters.sent) / elapsed
        )
    }

    private func readNetworkCounters() -> (received: UInt64, sent: UInt64)? {
        var firstInterface: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&firstInterface) == 0, let firstInterface else { return nil }
        defer { freeifaddrs(firstInterface) }

        var received: UInt64 = 0
        var sent: UInt64 = 0
        var current: UnsafeMutablePointer<ifaddrs>? = firstInterface

        while let interfacePointer = current {
            let interface = interfacePointer.pointee
            current = interface.ifa_next
            guard let address = interface.ifa_addr,
                  Int32(address.pointee.sa_family) == AF_LINK,
                  interface.ifa_flags & UInt32(IFF_LOOPBACK) == 0,
                  let dataPointer = interface.ifa_data else {
                continue
            }

            let name = String(cString: interface.ifa_name)
            guard !Self.isVirtualNetworkInterface(name) else { continue }
            let data = dataPointer.assumingMemoryBound(to: if_data.self).pointee
            received &+= UInt64(data.ifi_ibytes)
            sent &+= UInt64(data.ifi_obytes)
        }

        return (received, sent)
    }

    private static func isVirtualNetworkInterface(_ name: String) -> Bool {
        ["lo", "awdl", "llw", "utun", "bridge", "gif", "stf", "p2p"].contains {
            name.hasPrefix($0)
        }
    }

    private func readAcceleratorStats() -> [AcceleratorStats] {
        var iterator: io_iterator_t = IO_OBJECT_NULL
        guard let matching = IOServiceMatching("IOAccelerator"),
              IOServiceGetMatchingServices(kIOMainPortDefault, matching, &iterator) == KERN_SUCCESS else {
            return []
        }
        defer { IOObjectRelease(iterator) }

        var results: [AcceleratorStats] = []
        var service = IOIteratorNext(iterator)
        while service != IO_OBJECT_NULL {
            if let statistics = performanceStatistics(for: service) {
                results.append(statistics)
            }
            IOObjectRelease(service)
            service = IOIteratorNext(iterator)
        }
        return results
    }

    private func performanceStatistics(for service: io_service_t) -> AcceleratorStats? {
        var unmanagedProperties: Unmanaged<CFMutableDictionary>?
        guard IORegistryEntryCreateCFProperties(
            service,
            &unmanagedProperties,
            kCFAllocatorDefault,
            0
        ) == KERN_SUCCESS,
              let properties = unmanagedProperties?.takeRetainedValue() as? NSDictionary,
              let performance = properties["PerformanceStatistics"] as? NSDictionary else {
            return nil
        }

        return AcceleratorStats(
            utilization: Self.number(in: performance, matching: ["GPU Activity(%)", "GPU Core Utilization %", "Device Utilization %"]),
            temperature: Self.number(in: performance, matching: ["Temperature(C)", "Temperature (C)"]),
            fanSpeedRPM: Self.number(in: performance, matching: ["Fan Speed(RPM)", "Fan Speed (RPM)"])
        )
    }

    private static func number(in dictionary: NSDictionary, matching keys: [String]) -> Double? {
        for key in keys {
            if let value = dictionary[key] as? NSNumber {
                return value.doubleValue
            }
        }
        return nil
    }

    private struct AcceleratorStats {
        let utilization: Double?
        let temperature: Double?
        let fanSpeedRPM: Double?
    }
}
