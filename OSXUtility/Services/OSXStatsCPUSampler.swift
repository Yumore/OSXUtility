// Adapted from ysicing/XStats `CPUSampler.swift`.
// Copyright (C) 2026 ysicing
// https://github.com/ysicing/XStats
// SPDX-License-Identifier: AGPL-3.0-or-later

import Darwin
import Foundation

struct OSXStatsCPUSampler {
    private var previousTicks: [[UInt32]]?

    mutating func resetBaseline() {
        previousTicks = nil
    }

    mutating func sample(
        processorName: String,
        thermalCondition: SystemMetricsSnapshot.ThermalCondition
    ) -> SystemMetricsSnapshot.CPUDetails? {
        let host = mach_host_self()
        defer { mach_port_deallocate(mach_task_self_, host) }

        var processorCount: natural_t = 0
        var cpuInfo: processor_info_array_t?
        var infoCount: mach_msg_type_number_t = 0
        let result = host_processor_info(
            host,
            PROCESSOR_CPU_LOAD_INFO,
            &processorCount,
            &cpuInfo,
            &infoCount
        )
        guard result == KERN_SUCCESS, let cpuInfo else { return nil }
        defer {
            vm_deallocate(
                mach_task_self_,
                vm_address_t(bitPattern: cpuInfo),
                vm_size_t(Int(infoCount) * MemoryLayout<integer_t>.stride)
            )
        }

        let stateCount = Int(CPU_STATE_MAX)
        let currentTicks = (0..<Int(processorCount)).map { core in
            (0..<stateCount).map { state in
                UInt32(bitPattern: cpuInfo[core * stateCount + state])
            }
        }
        defer { previousTicks = currentTicks }
        guard let previousTicks, previousTicks.count == currentTicks.count else { return nil }

        var corePercentages: [Double] = []
        var userTicks: UInt64 = 0
        var systemTicks: UInt64 = 0
        var totalTicks: UInt64 = 0

        for (current, previous) in zip(currentTicks, previousTicks) {
            let coreUser = UInt64(current[Int(CPU_STATE_USER)] &- previous[Int(CPU_STATE_USER)])
            let coreNice = UInt64(current[Int(CPU_STATE_NICE)] &- previous[Int(CPU_STATE_NICE)])
            let coreSystem = UInt64(current[Int(CPU_STATE_SYSTEM)] &- previous[Int(CPU_STATE_SYSTEM)])
            let coreIdle = UInt64(current[Int(CPU_STATE_IDLE)] &- previous[Int(CPU_STATE_IDLE)])
            let coreActive = coreUser + coreNice + coreSystem
            let coreTotal = coreActive + coreIdle

            corePercentages.append(coreTotal == 0 ? 0 : Double(coreActive) / Double(coreTotal) * 100)
            userTicks += coreUser + coreNice
            systemTicks += coreSystem
            totalTicks += coreTotal
        }

        guard totalTicks > 0 else { return nil }
        return SystemMetricsSnapshot.CPUDetails(
            processorName: processorName,
            logicalCoreCount: Int(processorCount),
            userUsagePercent: Double(userTicks) / Double(totalTicks) * 100,
            systemUsagePercent: Double(systemTicks) / Double(totalTicks) * 100,
            perCoreUsagePercent: corePercentages,
            loadAverage: readLoadAverage(),
            thermalCondition: thermalCondition
        )
    }

    private func readLoadAverage() -> [Double] {
        var values = [Double](repeating: 0, count: 3)
        let count = values.withUnsafeMutableBufferPointer { buffer in
            guard let baseAddress = buffer.baseAddress else { return 0 }
            return Int(getloadavg(baseAddress, Int32(buffer.count)))
        }
        guard count > 0 else { return [] }
        return Array(values.prefix(count))
    }
}
