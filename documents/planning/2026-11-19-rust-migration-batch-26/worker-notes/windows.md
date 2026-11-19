# Windows Kudu CPU Temperature Parity

## Result

Implemented one read-only provider parity fix in `runtimes/app-platform-windows/src/features/monitoring/windows_kudu_performance_sensors.rs`: ignore temperature readings equal to `0`, matching the pinned Kudu Windows service. Zero is treated as an unavailable/invalid sensor sample by upstream, and previously could be averaged into CPU temperature or reported as the maximum CPU temperature by Rust.

## Source comparison

- The pinned upstream source is in `scripts/kudu/upstream/src/main/services/perf-windows-temperatures.ts`. `collectWindowsCpuTemperatures()` reads only `Cpu` hardware and temperature sensors parented to those CPU identifiers (`:7-28`). Its parser accepts only finite values with `Value > 0` and `< 150` (`:31-42`), then uses package/Tctl/Tdie/CPU-die readings for the primary average (`:43-50`).
- Rust performs the same hardware-type, parent, sensor-type, finite, and upper-bound filtering in `collect_temperature_namespace()`. Its prior `(0.0..150.0).contains(&value)` admitted `0.0`; it now checks `value > 0.0 && value < 150.0` at `runtimes/app-platform-windows/src/features/monitoring/windows_kudu_performance_sensors.rs:198`.
- The Windows `KuduPerformanceMonitorProvider::temperatures()` delegates to this collector at `runtimes/app-platform-windows/src/features/monitoring/kudu_performance_monitor.rs:191-195`. The old `app-ui` keeps Kudu temperature state at `runtimes/app-ui/src/app.rs:1426-1429`, polls it around `:10496-10581`, and renders CPU/GPU temperature around `:21382-21385`; a search found no `KuduPerformanceMonitorProvider` use in `app-unified`, so this fix does not migrate that older UI into Material.
- This is read-only sensor collection; it does not start or install a hardware monitor or driver and does not require an operation confirmation.

## Validation

- `rustfmt --edition 2021 --check runtimes/app-platform-windows/src/features/monitoring/windows_kudu_performance_sensors.rs`: passed.
- `git diff --check`: passed.
- No tests, builds, Windows target compilation, sensor reads, runtime checks, or UI checks were run. The provider fix is source-reviewed only.

## Remaining gap

The Kudu performance monitoring Material route is still absent from `app-unified`; the current provider is used by the older Rust UI/CLI path. A separate UI integration slice is required before claiming this feature is migrated to the unified Material app.
