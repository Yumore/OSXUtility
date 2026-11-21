# macOS Release 启动崩溃修复（winit delegate 冲突）

**日期：2026-11-21**

## 现象

刚打包并安装到 `/Applications/OSXUtility.app` 的 Release 应用一启动就退出。系统在
`~/Library/Logs/DiagnosticReports/osxutility-unified-2026-11-21-1848*.ips` 留下两份崩溃报告：

- `EXC_CRASH` / `SIGABRT`，`asi` 仅显示 `abort() called`；
- 主线程栈为 `NSApplication run` → `NSPersistentUIRestorer promptToIgnorePersistentStateWithCrashHistory`
  → `NSAlert runModal` → 主程序 `abort`。

GUI 启动会吞掉 stderr，直接在终端运行 Mach-O 二进制才拿到真实错误：

```
thread 'main' panicked at winit-0.30.13/src/platform_impl/macos/app_state.rs:182:13:
tried to get a delegate that was not the one Winit has registered
...
thread 'main' panicked at core/src/panicking.rs:225:5:
panic in a function that cannot unwind
thread caused non-unwinding panic. aborting.
```

退出码 `134`。这是每次启动必现的确定性崩溃，与「上次崩溃后是否恢复窗口」弹窗无关。

## 根因

`run_application()` 的 macOS 分支先 `EventLoop::build()`，再调用
`finder_uninstall::install_application_delegate()`。旧实现为了接收 Finder 卸载 URL
（`osxutility://uninstall`）和归档文件打开事件，用自定义 `FinderApplicationDelegate`
**替换**了 `NSApplication.delegate`，并把 winit 的 delegate 存进 ivar，仅转发
`applicationDidFinishLaunching:` / `applicationWillTerminate:`。

winit 0.30.13 在 `ApplicationDelegate::get()` 中强校验当前 delegate 必须是自己注册的
`WinitApplicationDelegate` 实例，否则 panic。而该调用发生在 AppKit 的 `extern "C"`
回调里，panic 无法 unwind，直接 `abort()`。

固定版本的 winit delegate 只实现两个生命周期方法，没有 `application:openURLs:` /
`openFile:` / `openFiles:`，也没有 `open_urls` 事件，因此不能简单把功能迁移到 winit。

## 修复

不再替换 delegate **对象**，改为把三个可选的 `NSApplicationDelegate` 打开事件处理方法
挂到 winit 已有 delegate 的**类**上：

- `FinderApplicationDelegate` 退化为纯「方法载体」：`type Ivars = ()`，不再实例化，
  删除 `new()` 与两个生命周期转发方法（winit 现在直接收到这些通知）。
- `install_application_delegate()` 返回 `Result<(), String>`，通过 `objc2_legacy::ffi`
  的 `object_getClass` / `class_getInstanceMethod` / `method_getImplementation` /
  `method_getTypeEncoding` / `class_addMethod`，把三个 IMP 连同 `declare_class!`
  生成的精确 ObjC 类型编码安装到 winit 的 delegate 类。
- 三个处理函数体完全不变，Finder 卸载 URL 与归档打开行为保持原样；它们不读取
  `self`/ivar，因此收到 winit delegate 实例作为 `self` 是安全的。
- 若未来 winit 自己实现了某个 selector，则跳过而不覆盖；安装后用
  `class_getInstanceMethod` 复查，失败即显式报错。
- `main.rs` 移除 `_finder_delegate` 保活绑定（对象现在由 winit/AppKit 持有）。

改动文件仅：
`runtimes/app-unified/src/features/applications/finder_uninstall.rs`、
`runtimes/app-unified/src/main.rs`。没有新增依赖。

## 验证

| 项目 | 修复前 | 修复后 |
|------|--------|--------|
| 终端直接运行（限时 12s） | `134` SIGABRT，三次 delegate panic | `124` 超时但进程存活，0 panic |
| `cargo check --locked --offline -p app-unified --bin osxutility-unified` | — | 通过 |
| 定向 `rustfmt --edition 2021 --check` / `git diff --check` | — | 通过 |

`main.rs` 整文件 rustfmt 存在历史格式漂移，未做全文件重排，仅复核改动行。
终端启动会额外打印一条无害的 menu bar 登录项迁移提示（旧登录项不存在）。

## 边界

- 终端启动验证不等于 GUI / Finder Sync 扩展 / 真实 `osxutility://` 分发 / 归档打开 /
  Windows / Linux / 公证验证。
- Release 包仍为 ad-hoc 签名，打包器提示依赖许可证文件不全（`LOCAL PREVIEW ONLY`），
  不可对外分发。

详见 `documents/planning/2026-11-21-rust-migration-batch-134-macos-launch-delegate-crash/`。
