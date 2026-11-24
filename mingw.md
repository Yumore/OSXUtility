根因已确认：`BuildRust.ps1` 要求项目本地存在 MinGW 的 gcc.exe，但 runtimes/toolchains/mingw/mingw64/bin 目录缺失。本机也没有可替用的 GCC/`windres`。

你选择手动安装后，可按以下步骤操作：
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
本次只完成了排查，没有安装工具链、修改代码或重新构建。



