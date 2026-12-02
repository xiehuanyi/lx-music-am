# 洛雪音乐 AM

用 Rust + Tauri 2 重写的洛雪音乐（LX Music）桌面客户端，界面按 Apple Music（macOS「音乐」）的样子做，支持 macOS、Windows、Linux。不用 Electron：系统自带的 WebView 负责画界面，Rust 负责其余一切。Linux 安装包 5 MB。

![](art/icon-1024.png)

## 有什么

- **主页**：三张大榜单卡片（前三名歌曲）、最近播放、热门歌单、更多榜单。
- **搜索**：酷我 / 酷狗 / QQ音乐 / 网易云 / 咪咕 五个平台切换，联想词、热搜、搜索历史，滚动自动加载。
- **歌单广场、排行榜**：分类标签、排序、封面网格；歌单与榜单详情页（大封面、播放、随机播放、收藏为自己的播放列表）。
- **资料库**：我喜欢的音乐、最近播放、自建播放列表（右键歌曲添加，双击标题重命名）。
- **播放**：顶部 LCD 播放条（封面、标题、细进度条、音质标记）；全屏播放页是由封面取色、缓慢流动的背景，暂停时封面缩小；歌词逐字点亮、下方几行错开跟上、远处行模糊，点击某行跳转，支持翻译和罗马音；作词作曲等信息挪到歌词最后。
- **侧栏歌词 / 待播清单**、右键菜单、深浅色跟随系统、键盘快捷键（空格播放暂停，⌘/Ctrl+←→ 切歌，⌘/Ctrl+F 搜索，Esc 收起播放页）。

## 下载

到 Releases 页面下载对应系统的安装包（由 GitHub Actions 在三个系统上分别构建，均未签名）：

| 系统 | 文件 | 首次打开 |
| --- | --- | --- |
| macOS Apple Silicon | `*_aarch64.dmg` | 提示“已损坏/无法验证”时运行 `xattr -cr "/Applications/LX Music AM.app"` |
| macOS Intel | `*_x64.dmg` | 同上 |
| Windows 10/11 | `*_x64-setup.exe` 或 `*.msi` | SmartScreen 点“更多信息 → 仍要运行”；需要 WebView2（一般已自带） |
| Linux | `.deb` / `.rpm` / `.AppImage` | 播放 AAC/M4A 需 `gstreamer1.0-libav` |

三个系统的外观略有不同：macOS 使用系统红绿灯和半透明侧栏；Windows 在右上角放最小化/最大化/关闭按钮；Linux 使用界面自绘的红绿灯。

## 播放链接从哪来

本应用**不带任何音乐资源**。和洛雪音乐一样，播放链接由你自己导入的**自定义源脚本**提供：在「设置 → 自定义源」里从文件或链接导入，选中的是首选源。可以导入多个；未选中的会预热成备用源。播放时先向首选源要链接（每个音质最多等 30 秒）；拿不到能播放的链接时，同时问其余的源，先用一小段试读确认链接真的能出声，用最先通过的那个。都不行时，再换别的平台上的同一首歌（时长相差 5 秒以内才算同一首）。听过的音频会在后台缓存到本地（最多约 2 GB），同一首歌第二次播放不再走网络。

脚本运行在 Rust 内置的 QuickJS 沙盒里（`crates/lx-userapi`），提供与洛雪桌面版 v2 相同的 `globalThis.lx` 接口：`request`、`send/on`、`utils.crypto`（AES、RSA、MD5，输出与 Node 逐字节一致）、`utils.buffer`、`utils.zlib`、定时器、`Buffer`。沙盒没有文件系统，联网只能走 `lx.request`；单段脚本运行超过 10 秒会被中断。

## 结构

```
crates/lx-core      数据结构（与 LX v2 的 MusicInfo 一致）、HTTP 客户端、工具函数
crates/lx-kw|kg|tx|wy|mg  五个平台：搜索、联想、热搜、歌词（含逐字/翻译/罗马音解密）、封面、榜单、歌单
crates/lx-userapi   自定义源 QuickJS 沙盒
crates/lx-service   统一的 call(cmd, args) 命令层、自定义源管理、本地存储、封面缓存
crates/lx-devbridge 仅开发用：把命令层开在 127.0.0.1:1431，让界面能在普通浏览器里调试
src-tauri           Tauri 外壳：一个 `call` 命令 + `lximg://` 封面协议
src                 Vue 3 界面
```

数据保存在系统应用数据目录（Linux `~/.local/share/app.lxmusicam.desktop/`，macOS `~/Library/Application Support/app.lxmusicam.desktop/`，Windows `%APPDATA%\app.lxmusicam.desktop\`），歌单、设置、待播清单都是 JSON 文件。

## 运行与构建

Linux 构建需要 WebKitGTK 开发包（Ubuntu 24.04）：

```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev build-essential
```

播放 AAC / M4A（例如 QQ音乐的 128k）还需要 `gstreamer1.0-libav`；MP3、FLAC 用系统自带的 GStreamer 插件即可。

```bash
npm install
npm run tauri dev          # 开发
npm run tauri build        # 打包当前系统的安装包
```

如果 `tauri build` 报 “Too many open files”（机器上 inotify 实例用完了），可以绕开 CLI：

```bash
npm run build && cargo build --release -p lx-music-am --features tauri/custom-protocol
./scripts/package-deb.sh   # 生成 target/release/bundle/deb/lx-music-am_0.1.0_amd64.deb
```

在普通浏览器里调界面：一个终端运行 `npm run bridge`，另一个运行 `npm run dev`，打开 http://127.0.0.1:1420 。Vite 如果报 EMFILE，可以用 `VITE_POLL=1 npm run dev`。

测试：`cargo test -p lx-core -p lx-userapi` 跑离线部分；`cargo test -p lx-kw`（以及 kg/tx/wy/mg）会直接请求各平台接口。

三平台安装包由 `.github/workflows/build.yml` 构建：在 Actions 页面点 “Run workflow”，或推送 `v*` 标签；产物会挂在一个草稿 Release 上，确认后再发布。macOS 只能在 Mac 上构建，所以本地 Linux 机器只能出 Linux 包。

浏览器预览其他系统的窗口样式：`http://127.0.0.1:1420/?platform=windows`（或 `mac`、`linux`）。

## 说明

- 搜索、榜单、歌单、歌词的接口逻辑移植自 [lx-music-desktop](https://github.com/lyswhut/lx-music-desktop)（Apache-2.0），见 `NOTICE`。
- 界面风格参考 Apple Music，图标、文字和代码均为原创，与 Apple 无关。
- 请只导入你有权使用的自定义源，遵守所在地区的法律和各平台条款。
