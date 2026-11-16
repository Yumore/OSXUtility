# fast_large_files

Optional Windows helper for accelerating large-file scans on NTFS drives.

The NTFS parser lives in `runtimes/app-fast-ntfs` and is called directly by the
unified Rust Windows scanner. The small executable in this directory preserves
the JSON-lines contract for the legacy Python UI, which keeps its filesystem
scanner fallback.

## Build

```powershell
cargo build --release --manifest-path tools/fast_large_files/Cargo.toml
```

The generated executable is:

```text
tools/fast_large_files/target/release/fast_large_files.exe
```

## Output contract

The helper prints JSON lines to stdout:

```json
{"size":123456789,"path":"C:\\path\\to\\file.bin"}
```

If the helper executable is missing, fails, or lacks permission to read the
NTFS volume, the Python application falls back to its original `os.scandir()`
scanner. The Rust UI calls the shared library and falls back to Rust directory
enumeration when MFT scanning is unavailable.

The helper rejects unsupported NTFS geometry and `$MFT` files larger than
256 MiB. It caps each run-list at 4,096 entries, result count at 2,000, and
serialized output at 16 MiB. Invalid, oversized, or unsupported metadata
returns a non-zero exit code so the Python caller can use the filesystem
scanner fallback.
