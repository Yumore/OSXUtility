# Windows 构建工具链（2026-12-20）

默认读取 `runtimes/toolchains/mingw/mingw64/bin`。也可用 `scripts/BuildRust.ps1 -Action Release -MinGWBinDirectory C:\mingw64\bin`，或向当前构建进程提供绝对路径 `OSXUTILITY_MINGW_BIN`。请选用可信工具目录。启动脚本检查同目录 gcc.exe、windres.exe 和 x86_64-w64-mingw32 目标，编排器和发行工具继承这两个可执行文件的位置。

Validate 检查工作区。Release 只编译。BuildMain 部署主程序，FinalizeRelease 处理发行阶段。运行前确认本地 Rust GNU 工具链和 Cargo 配置可用。

## 旧版工具链手动安装示例

1. 从 WinLibs 官方发布页下载https://github.com/brechtsanders/winlibs_mingw/releases/tag/16.2.0posix-23.1.3-14.0.0-msvcrt-r3工具链。Rust 文档 WinLibs 发布说明
2. 用 7-Zip 将压缩包解压到：
   Y:\workspace\Library\OSXUtility\runtimes\toolchains\mingw
   确认最终路径是：
   Y:\workspace\Library\OSXUtility\runtimes\toolchains\mingw\mingw64\bin\gcc.exe
3. 在 PowerShell 校验 SHA256 和所需工具：
   $archive = 'D:\Temp\winlibs-x86_64-posix-seh-gcc-16.2.0-mingw-w64msvcrt-14.0.0-r3.7z'
   $expected = 'e74df1e528fe6506646edb1c1b06de3e9a78fbb79b45dad6e284161bba4138fb'
   (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
   Test-Path 'Y:\workspace\Library\OSXUtility\runtimes\toolchains\mingw\mingw64\bin\gcc.exe'
   Test-Path 'Y:\workspace\Library\OSXUtility\runtimes\toolchains\mingw\mingw64\bin\windres.exe'
   SHA256 应与 $expected 一致，两个 Test-Path 都应返回 True。
4. 回到工程目录，在 Git Bash 运行：
   bash ./scripts/build-release.sh windows
