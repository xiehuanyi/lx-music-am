# Agent Note: 单实例保护避免重复启动播放器

Status: implemented

## Problem

桌面壳此前没有任何单实例限制：重复点击快捷方式会各自启动完整应用，产生多个托盘图标、多个音频服务，并同时读写同一个用户数据目录（`app.lxmusicam.desktop`）。用户报告本机能同时打开两个客户端。

## Decision

在 `src-tauri/Cargo.toml` 引入官方插件 `tauri-plugin-single-instance = "2"`，并在 `src-tauri/src/lib.rs` 的 `tauri::Builder::default()` 中**首个**注册：

```rust
.plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
    show_main(app);
}))
```

插件在 Windows 上以应用 identifier 生成命名互斥体与隐藏消息窗口；第二个实例启动时把参数交给已运行实例并立即退出。已运行实例收到回调后调用现有 `show_main`（`unminimize` + `show` + `set_focus`），因此主窗口 hide 到托盘时再次启动会把窗口重新显示出来。`show_main` 是已有函数，未新增窗口逻辑。

插件按 identifier 互斥且未启用 `semver` feature，同一应用的不同版本也共享同一把锁。

## Alternatives considered

- **只约束后续版本 / 提醒用户不要双开** — 零改动，但缺陷仍在、多实例仍会写同一数据目录，被否。
- **在应用数据目录用文件锁自行实现** — 不引入插件依赖，但需要处理崩溃后的陈锁、跨平台差异与第二实例传参，官方插件已提供命名互斥体与消息转发，被否。
- **启用 `semver` feature 允许不同版本并存** — 方便新旧版本并行调试，但会让旧安装版与新版的混开继续发生，与修复目标相悖，被否。

## Consequences

- **收益**：再次启动不会产生第二个进程/托盘/音频服务；主窗口隐藏时从快捷方式启动也能唤回窗口。
- **代价与已知上限**：此前的旧版本没有注册互斥体，**若旧版本仍在运行**，升级后启动的新版本无法感知它（两者可短暂并存）；把旧实例完全退出后再启动新版即可恢复单实例。测试验证用临时 `TAURI_CONFIG` identifier 隔离数据目录，不写入真实用户数据。

## Verification

- `cargo check --manifest-path src-tauri/Cargo.toml` 通过（解析到 `tauri-plugin-single-instance v2.5.5`）。
- 以隔离 identifier 构建 release 后真实启动：第一个实例启动后，第二个实例 169ms 内退出且 `ExitCode = 0`，测试 exe 进程数保持 1；向主窗口发 `WM_CLOSE` 使其 hide 到托盘后再启动，第三个实例同样退出且第一个窗口恢复可见（`IsWindowVisible = true`）。
- 隔离测试数据目录已移入回收站，测试后重建正常 identifier 的 release 产物。
