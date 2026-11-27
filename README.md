# Ake

把本地前端目录打成 **Windows 安装包** 和 **Android APK/AAB** 的本地工具。

不做 CI、不做 Electron、不要 GitHub Token。产物落在你的硬盘上。

> 状态：M0–M3 主要能力已验证。Windows 出 nsis/msi，Android 出签名 APK（默认只编 arm64）；
> 产物页可直接 `adb install -r`，没插手机时勾选「装到虚拟机」自动启动 AVD 并安装。

## 和 Pake 的关系

仓库简介里的 **`Ake = Pake--`** 说的是定位：同样基于 Tauri 2，Ake 做的是 Pake 的减法——只保留“出包”这一段。

一句话区分：**Pake 把网页变成桌面应用；Ake 把已经构建好的前端目录变成安装包。**

| | [Pake](https://github.com/tw93/Pake) | Ake |
| --- | --- | --- |
| 输入 | 一个网址（或内置的热门站点） | 本地已构建的前端目录（含 `index.html`） |
| 产物 | 轻量桌面应用，macOS / Windows / Linux | Windows 安装包（nsis）＋ Android 签名 APK/AAB |
| 构建位置 | 本地 CLI，也可交给 CI | 全本地：不要 GitHub Token，不推 Actions |
| 额外能力 | URL 抓取、多端适配、热门应用打包 | 构建门禁、失败诊断、构建历史、`adb` 装机、桌面化修饰开关 |
| 适合谁 | 想“给个网址就得到客户端” | 手上已经有 `dist/`，要安装包和手机包 |

Pake 在这个方向上做得更早、更完整；如果你要的是“网页一键变桌面应用”，直接用它更合适 ——
👉 **[tw93/Pake](https://github.com/tw93/Pake)**（友情链接）。
Ake 只补它没覆盖的那半段：把已经构建好的前端做成可分发、可安装、可回滚（历史＋日志）的包。

## 它解决什么

PakePlus 那条路要注册 GitHub Token、把构建推到 Actions 跑。Ake 把这一步拿回本地：

- 选一个已构建好的前端目录（含 `index.html`）→ 填名字/图标 → 点构建。目录可直接拖进窗口。
- 配置改动自动保存到 `%APPDATA%\Ake\projects\<id>\project.json`；侧栏可新建/删除项目。
- 也支持先跑一次你自己的 `pnpm build` 再打包。
- 构建前按「体检」门禁拦截：缺 JDK/NDK/SDK 时目标卡片显示原因并禁用构建。
- 受管 `cargo-tauri` 作为 **sidecar 随安装包分发**：机器上不需要 Node，也不需要联网下载 tauri-cli。
- 产物页：列出安装包、打开/复制路径、装到 USB 手机，或勾选虚拟机后自动启动 AVD 并安装。
- 设置页：代理三态、cargo/Gradle 镜像、默认产物目录、日志保留；工具链路径实测显示。
- 每次构建落一条历史（时间/耗时/退出码/产物）与完整日志到 `%LOCALAPPDATA%\Ake\data\logs`；「历史」页可回看、逐条删除（记录与日志一起删），失败时控制台给出「可能原因 + 怎么修」。
- 快捷键：`Ctrl+B` 构建、`Ctrl+L` 清屏、`Esc` 收控制台、`Ctrl+1..5` 切页。窗口无系统边框，标题栏与缩放自己画。
- 桌面化修饰给预设开关（禁用右键、拦截拖入文件、禁 Ctrl 缩放、禁选、隐藏滚动条），要写代码再展开自定义 JS/CSS（写成 `dist/ake-inject.*`，不内联）。

## 非目标

- ❌ CI / GitHub Actions / 云打包
- ❌ Electron
- ❌ iOS / macOS 目标。Tauri 要求 macOS + Xcode + 99$/年 Apple Developer 才能签名；
  Windows 上没有可行路径，所以不做，也不假装能做。

## 结构

```
crates/ake-core/   引擎：模型校验、增量工作区、tauri.conf 生成、子进程、签名、体检、产物
crates/ake-cli/    命令行：ake doctor / ake build / ake projects；与 GUI 共用设置与历史
src-tauri/         Ake 自己的 Tauri 2 壳（标准布局，与 ui/ 并列）
ui/                Svelte 5 + Tailwind 4
template/          内嵌 Tauri 2 目标模板（lib.rs 带 mobile entry）
examples/hello/    自检用前端
```

引擎与壳分离：GUI 出问题时 CLI 永远可用，这是刻意的。

## 用法（当前）

```bash
# 体检：Rust / MSVC / WebView2 / Android SDK / NDK / JDK17 / 受管 tauri-cli / crates 连通性
cargo run -p ake-cli -- doctor

# 构建
cargo run -p ake-cli -- build --project examples/hello/project.json --target windows
cargo run -p ake-cli -- build --project examples/hello/project.json --target android

# 工作区默认增量复用；要彻底重来加 --clean
cargo run -p ake-cli -- build --project examples/hello/project.json --target android --clean
```

每次构建会打印各阶段耗时，慢在哪一目了然。

CLI 与 GUI 读**同一份** `%LOCALAPPDATA%\Ake\data\settings.json`（代理三态、cargo/Gradle 镜像、
默认产物目录、日志保留），构建日志与历史记录也写同一个数据根——用 CLI 构建过的项目，
GUI 的「历史」页里直接能看到。命令行 flag（`--cargo-mirror` / `--proxy` / `--no-proxy` /
`--cargo-source`）只覆盖本次，不回写设置。

配了 cargo 镜像时，构建前会先做一次 ≤2s 的连通性探测（设代理就走 HTTP CONNECT），
不可达直接报「cargo 镜像 … 不可达」而不是让 cargo 重试到 60s。确知网络没问题但探测误判时，
设 `AKE_SKIP_NET_CHECK=1` 跳过。

## 已知环境坑（都已实测）

1. **系统代理**：cargo 走 Windows 系统代理，代理转发不稳时表现为
   "Failed to connect ... via 127.0.0.1" 的重试风暴。`ake doctor` 会探测代理是否可达；
   需要绕开时用 `ake build --no-proxy`。
2. **rustup toolchain 假健康**：`rustup toolchain list` 里有名字不代表 `cargo` 能用。
   Ake 的体检对每个 toolchain 真跑一次 `cargo -V`。
3. **npm 的 tauri cli 不是 exe**：`@tauri-apps/cli-win32-x64-msvc` 只是 napi `.node` 插件。
   要独立二进制只能用 GitHub Release 的 `cargo-tauri-<triple>.zip`。
4. **`tauri icon` 早于 `android init` 也能跑**：图标写到 `src-tauri/icons/{,android,ios}`。
5. **Android 构建需要符号链接权限**：tauri-cli 把 `.so` 软链接进 `jniLibs/`，Windows 默认禁止 →
   必须开「开发人员模式」或以管理员运行。`ake doctor` 会真建一个链接来探测。
6. **共享 `CARGO_TARGET_DIR`**：不共享的话每个项目都要重编 500 个 crate；Ake 默认走共享缓存。
7. **Gradle 代理/镜像**：用户级 `gradle.properties` 常残留已停用的代理；Ake 自带 `GRADLE_USER_HOME`，
   并把 Gradle 发行版与 Maven 依赖都指向国内镜像。

## 许可证

MIT
