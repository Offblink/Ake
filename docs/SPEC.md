# Ake —— 本地 Tauri 2 打包器（Spec v0.3）

> 把本地前端目录打成桌面端和 Android 安装包的**本地**工具。不做 CI、不做 Electron、不要 GitHub Token。
> **自身就是纯 Tauri 2 应用（Rust + Svelte 5）**，不依赖任何第三方 Python 绑定。

- 仓库：`C:\Users\37549\Desktop\Vibe Coding\useful\Ake`
- 包名 / 命令：**`ake`**
- 状态：**架构已改为纯 Tauri 2，进入 M0 验证**

---

## 0. 已确认决策

| 决策点 | 结论 |
| --- | --- |
| 目标平台 | **Windows（nsis/msi）+ Android（apk/aab）**；iOS/macOS 不做（§2.4） |
| 自身技术栈 | **纯 Tauri 2.12.6（Rust）+ Svelte 5 + Tailwind 4** |
| 架构 | 引擎/壳分离，但**两者都在 Rust**：`ake-core` 库 + `ake-cli` 无 GUI + `ake-app` Tauri 壳 |
| 输入形态 | 静态目录 + 可选构建前命令 |
| 前端库 | Svelte 5 + Tailwind 4；不引 Effect、htmx（§3） |
| 主题 | 深/浅/跟随系统三态，令牌延用 MonaHub |
| 项目落位 | `Desktop\Vibe Coding\useful\Ake` |

---

## 1. 为什么放弃 Python 绑定（调研存档）

### 1.1 pytauri 与 pytaurix 是两个库

| | pytauri | pytaurix |
| --- | --- | --- |
| 仓库 | `pytauri/pytauri`（WSH032） | `ECLTeam/PyTauriX` |
| Star | 1438 | 1 |
| 最新版本 | 0.8.0（2025-09-01） | 0.1.0a2（2026-11） |
| 最近提交 | 2025-09-10（**停更 14 个月**） | 2026-11-15（活跃） |
| Tauri 基线 | 2.x（文档停在 0.8.0） | 2.12.1 + PyO3 0.29.3 |
| 血统 | 原创 | 曾有 PyTauri 运行时兼容层，0.1.0a1 移除；NOTICE 声明无代码拷贝 |
| 自身打包 | 有（tauri-cli standalone / Cython / `pytauri-wheel`） | **无**（"正式打包发布待验收"） |
| 平台证据 | 三平台 CI | Windows 真实桌面验收；Linux/mac 仅构建通过；移动 ❌ |

### 1.2 否决理由（三条，按权重）

1. **Ake 自身的分发无解**。PyTauriX 没有打包发布路径，Ake 只能 `uv run` + 快捷方式；而 Ake 的产品卖点就是"给你一个安装包"，自己却发不出安装包。
2. **alpha 依赖换不来能力**。Ake 需要的能力（静态资源窗口、命令、Channel、对话框、单实例、窗口状态）在 Tauri 官方 API 里是原生的；PyTauriX 只是把这些搬到 Python，代价是一个 1 star、单消费方、只有 Windows 证据的库。
3. **两个世界**。壳是 Python、产物是 Rust，包名/版本/环境变量要在两套生态里对齐，Doctor 要同时理解 Python 与 Rust。

**保留的教训**：`pytaurix` 的「能力矩阵 + 逐条证据」文档文化值得抄——Ake 的 Doctor 就按那个标准写（每条检查都注明"凭什么算过"）。

---

## 2. 产品定义

### 2.1 一句话

选目录 → 填几个字段 → 点构建 → 拿到安装包。全程离线本地。

### 2.2 做

- 项目 CRUD（`project.json`）、最近项目、拖目录即新建。
- 配置：应用名、identifier、版本、前端目录、**构建前命令**、图标源图（1024² PNG）、窗口参数、注入 JS/CSS、capabilities 白名单、单实例。
- 目标：**Windows**（nsis/msi）、**Android**（apk/aab）。
- 实时日志（ANSI 剥离显示、原文落盘）、取消（Job Object 杀进程树）、失败模式识别。
- 产物：扫描、打开所在目录、复制路径、`adb install -r` 一键装机（M3，**已实现**）。
- **Doctor**：每条检查带"当前值 + 修复命令"。
- **受管工具链**：`cargo-tauri.exe` 作为 Tauri **sidecar** 随 Ake 分发，用户机器不需要 Node / 全局 tauri-cli（M4，**已实现**，见 §9.3）。
- 镜像/代理设置（crates.io、npm、gradle），写入构建目录。
- 构建历史。
- 深/浅/跟随系统三态主题（§7.4）。

### 2.3 不做

CI / GitHub Actions / Electron / 云打包 / 账号 / 代码编辑 / 在 Windows 上模拟 iOS。

### 2.4 关于 iOS / macOS

放弃实现，不是暂缓。Tauri 官方 sign/ios 要求 macOS + Xcode + 99$/年 Apple Developer；`tauri ios build` 在 Windows 上无路径。UI 不出现这两张卡片；README 说明原因。

---

## 3. 前端技术选型

| 项目 | 版本 | 结论 | 理由 |
| --- | --- | --- | --- |
| Svelte | 5.59.2 | ✅ | 编译期、无 VDOM、runes 够用；Vite 8 一等公民；SPA 模式不用 SvelteKit |
| Tailwind CSS | 4.3.5 | ✅ | v4 CSS-first 零配置 + `@tailwindcss/vite`；greenfield 无 v3 迁移债 |
| Effect | 4.1.6 | ❌ | 效应系统针对前端业务图；Ake 的复杂度在进程编排（Rust 侧），前端只是表单 + 日志 |
| htmx | 2.0.11 | ❌ | 需服务端渲染 HTML + HTTP 端点；Tauri 是静态资源 + IPC，方向相反 |

---

## 4. 架构

### 4.1 Cargo workspace

```
Ake/
├─ Cargo.toml                # [workspace] members = crates/*
├─ crates/
│  ├─ ake-core/              # 库：无 GUI 依赖，可单测
│  │  ├─ model.rs            # Project / Target / BuildResult (serde)
│  │  ├─ workspace.rs        # 工作区、模板拷贝、dist 覆盖
│  │  ├─ prebuild.rs         # 构建前命令
│  │  ├─ conf.rs             # tauri.conf.json 生成 + identifier 校验
│  │  ├─ icons.rs            # 调 sidecar: tauri icon
│  │  ├─ adb.rs              # adb devices / install -r（装机）
│  │  ├─ artifacts.rs        # 产物目录扫描（产物页）
│  │  ├─ runner.rs           # 子进程 + 流式日志 + Job Object 取消
│  │  ├─ doctor.rs           # 体检项
│  │  ├─ artifacts.rs
│  │  └─ targets/{windows,android}.rs
│  └─ ake-cli/               # bin：ake doctor / ake build（无 GUI，验收靠它）
├─ src-tauri/                # Tauri 2 壳（标准布局：与 ui/ 并列，beforeDevCommand 的 cwd 就是仓库根）
│  ├─ src/                   # commands → core 调用 + Channel 日志
│  ├─ tauri.conf.json
│  └─ capabilities/
├─ ui/                       # Svelte 5 + TS + Tailwind 4
├─ template/                 # 内嵌 Tauri 2 目标模板
├─ examples/hello/           # 自检前端
└─ docs/SPEC.md
```

### 4.2 数据流

```mermaid
flowchart LR
    UI["Svelte 5<br/>表单 + 日志"] -->|invoke| APP["ake-app<br/>Tauri 2 commands"]
    CLI["ake-cli<br/>headless"] --> CORE
    APP --> CORE["ake-core"]
    CORE -->|Channel 流式行| APP
    APP -->|emit/Channel| UI
    CORE --> SIDE["sidecar<br/>cargo-tauri.exe"]
    SIDE --> OUT["产物<br/>nsis / apk"]
```

- 日志通道用 `tauri::ipc::Channel<String>`，按 50ms 批量 flush（避免高频 IPC）。
- 取消：Windows **Job Object**（`AssignProcessToJobObject` + `TerminateJobObject`），POSIX 进程组 SIGTERM→SIGKILL。
- 前端不碰文件系统：全部走 command；`fs`/`dialog`/`opener` 插件只做选目录、开产物目录。

### 4.3 自举

Ake 用 sidecar 里的 `cargo-tauri` 构建目标项目；Ake 自身的安装包也由同一个二进制产出。
注意：构建 Ake 新版本时产物不能原地覆盖正在运行的 exe → `target-dir` 指到独立目录，产物写 `dist/release/`。

---

## 5. 构建流水线

| 阶段 | Windows | Android |
| --- | --- | --- |
| 门禁 | rustc/cargo 可用 + MSVC `link.exe` + WebView2 | Windows 门禁 + `ANDROID_HOME` + NDK + 4 个 rust target + JDK 17 + keystore（release） |
| 工作区 | 复制模板 → 替换占位符 → 覆盖 `dist/` | 同左 |
| 构建前命令 | 可选，在用户的源目录里跑 | 同左 |
| 图标 | `cargo-tauri icon`（生成 desktop + android/ios 资源） | 同左 |
| 初始化 | — | `cargo-tauri android init --ci`（幂等） |
| 构建 | `cargo-tauri build --bundles nsis,msi` | `cargo-tauri android build --apk/--aab` |
| 产物 | `target/release/bundle/{nsis,msi}/**` | `gen/android/app/build/outputs/apk/**/*.apk` |

**env 契约**：`JAVA_HOME`(17)、`ANDROID_HOME`、`NDK_HOME`、`PATH`(cargo + node)、`TAURI_SIGNING_*`(无)。
**cargo 源**：由 Ake 写入工作区 `.cargo/config.toml`（默认 crates.io 直连；用户可切镜像）。
配了镜像时，构建前先做一次 ≤2s 的 TCP 探测（设了代理就走 `CONNECT`）：不可达立即失败并给出原因，
不再让 cargo 自己重试到 60s；`AKE_SKIP_NET_CHECK=1` 可跳过预检。GUI 与 CLI 共用这套设置与预检。

### 5.1 M0 实测记录（2026-11-27，本机）

| 事实 | 值 |
| --- | --- |
| **Windows 打包** | ✅ 成功：`Hello Ake_0.1.0_x64-setup.exe`，**1.07 MiB**；装出的 exe 能启动，WebView 正确渲染 `dist/index.html` |
| **Android 打包** | ⛔ **被系统权限卡住**：tauri-cli 把 `libhello_lib.so` **软链接**进 `gen/android/app/src/main/jniLibs/arm64-v8a/`，Windows 默认禁止建符号链接 → `Creation symbolic link is not allowed for this system`。需开启「开发人员模式」或管理员运行。**不是代码问题，是环境前提** |
| 编译耗时 | 首次 release 构建（LTO + codegen-units=1）约 12–15 分钟；Android 的 `cargo build --target aarch64-linux-android` 单独 3m56s |
| Node / pnpm | 22.16.0 / 11.3.0 |
| Rust | 1.97.0-nightly 可编译；**stable / 1.92 / 1.95.0 三个 toolchain 的 cargo 组件损坏**（`cargo.exe ... not applicable`）→ Doctor 用 `rustup run <tc> cargo -V` 真跑，已捕获 |
| MSVC | 14.44.35207 ✅ |
| WebView2 | ✅ |
| Android SDK | `C:\Android\AndroidSDK`：platforms 34/36/37、build-tools 36.0.0 |
| NDK | **已装 `ndk;29.0.14206865`**（dl.google.com 直连可用），`tauri android init` 直接认 |
| android rust targets | 已装 4 个 |
| 受管 tauri-cli | `cargo-tauri.exe 2.12.6`（GitHub Release `tauri-cli-v2.12.6` 的 `cargo-tauri-x86_64-pc-windows-msvc.zip`，8MB） |
| **npm 包的坑** | `@tauri-apps/cli-win32-x64-msvc` 只是 napi `.node` 插件（8MB），**不是独立 exe**；要独立二进制只能走 GitHub Release |
| **cargo 代理的坑** | 系统代理是 `127.0.0.1:7892`（在线），但某个时刻代理转发不通，cargo 报 `Failed to connect ... via 127.0.0.1` 并重试数分钟后失败——**表现像配置错误，实为链路瞬时故障**。Ake 默认继承系统代理，`--no-proxy` 可绕开，Doctor 探测代理可达性 |
| **cargo 镜像的坑** | 全局 `~/.cargo/config.toml` 指向 `mirrors.ustc.edu.cn`，当时不可达 → 全部源失败。Ake 必须构建前探测源可达性 |
| **Gradle 代理的坑** | 用户级 `C:\Android\gradle\gradle.properties` 硬编码 `systemProp.https.proxyHost=127.0.0.1:7897`（无进程监听）→ Gradle 下载发行版与依赖全部 `Connection refused`。已就地改为 7892 并验证（Java 经 7892 访问 services.gradle.org = 200）。**Ake 另用自己的 `GRADLE_USER_HOME`，不继承任何用户配置** |
| **gradle 发行版下载** | `services.gradle.org` 不可达 → 自动把 `gradle-wrapper.properties` 的 distributionUrl 改写到 `mirrors.cloud.tencent.com/gradle`（保留版本号） |
| **Maven 依赖** | `init.d/ake-mirrors.gradle` 注入阿里云 google/public 镜像，官方源兜底 |
| **single-instance 是桌面专属** | 模板里必须 `#[cfg(all(feature = "single-instance", desktop))]`，否则 Android 编译期报 `not found in tauri_plugin_single_instance` |
| `tauri icon` 产出 | `icons/{32x32...,icon.ico,icon.icns}` + `icons/android/mipmap-*` + `icons/ios/*`；**`android init` 之前就能生成** |
| 前端构建 | Svelte 5 + Tailwind 4 + Vite 8：`dist` 合计 64KB JS(25KB gzip) + 16KB CSS |

---

## 6. 数据模型

```jsonc
// %APPDATA%\Ake\projects\<id>\project.json
{
  "id": "prj_01hz...",
  "name": "我的应用",
  "identifier": "com.offblink.myapp",
  "version": "0.1.0",
  "sourceDir": "C:/Users/37549/Desktop/demo/dist",
  "preBuild": { "enabled": true, "command": "pnpm build", "cwd": "C:/Users/37549/Desktop/demo" },
  "iconSource": "C:/Users/37549/Desktop/demo/icon.png",
  "window": { "width": 1200, "height": 800, "resizable": true, "decorations": true, "transparent": false },
  "inject": { "js": "", "css": "", "presets": ["no-context-menu", "no-select"] },
  "capabilities": ["core:default", "dialog:default", "opener:default"],
  "singleInstance": true,
  "artifactDir": "C:/Users/37549/Desktop/ake-out",
  "cargoSource": "crates-io",
  "targets": {
    "windows": { "bundles": ["nsis"] },                       // msi 由 WiX 生成，慢一个数量级
    "android": { "output": "apk", "abis": ["aarch64"] }       // 默认只编 arm64
  }
}
```

`capabilities` 白名单枚举；identifier 在保存时校验（Android 包名 ≥2 段、不以数字开头、`[a-z0-9_]`）。

跨项目设置单独一份（`%LOCALAPPDATA%\Ake\data\settings.json`，跟其他数据一起在 `data/` 下）：

```jsonc
{
  "proxyMode": "system",            // system | custom | off（off 显式写空代理）
  "proxy": "",
  "cargoMirror": "",                // 稀疏索引，sparse+ 前缀可省；空 = crates.io
  "gradleMirror": "https://mirrors.cloud.tencent.com/gradle",
  "artifactDir": "",                // 空 = 桌面\ake-out
  "logKeep": 20                     // 每项目保留的构建日志份数
}
```

---

## 7. UI/UX

### 7.1 取向

视觉基线同 Gasp-Design / MonaHub（同一套令牌，三个项目统一观感）。借玻璃与动效，但构建工具的主界面必须能读日志、扫产物。

原则：暗色基准 + 浅色一等公民；单一强调色只给当前主操作；动效只服务状态变化；等宽字给机器；键盘优先（`Ctrl+B` 构建、`Ctrl+L` 清屏、`Esc` 收抽屉、`Ctrl+1..5` 切视图）。

**不许出现系统原生控件皮**：滚动条（含箭头按钮）、复选框、数字框微调箭头、文本域拉伸把手、下拉框一律自绘
（`app.css` 里的 `appearance: none` + `::-webkit-scrollbar*`；三态选择用胶囊按钮组，不用 `<select>`）。
唯一保留的系统 chrome 是窗口标题栏（无边框窗口在 Windows 上会失去边缘缩放）。

### 7.2 令牌（延用 MonaHub）

| Token | 暗色 | 浅色 |
| --- | --- | --- |
| `--bg` | `#06060a` | `#f6f7f9` |
| `--bg-soft` | `#0a0a14` | `#eef0f4` |
| `--card` / `--card-2` | `#0d0d1a` / `#101020` | `#ffffff` / `#f2f4f7` |
| `--border` / `--border-strong` | `rgba(255,255,255,.08)` / `.18` | `#e4e7ec` / `#cfd4db` |
| `--fg` / `--fg-dim` / `--fg-mute` | `#e6e7ee` / `#9aa0b4` / `#5d6376` | `#1b1d22` / `#5b6472` / `#8a929f` |
| `--green/--blue/--violet/--pink` | `#4ade80/60a5fa/a78bfa/f472b6` | `#15803d/2563eb/7c3aed/db2777` |
| `--danger` / `--warn` | `#fb7185` / `#fbbf24` | `#dc2626` / `#b45309` |
| `--grad` | 绿→蓝→紫 135° | 同色相深阶 |
| 圆角 | 16 / 10 / 24 / 999 | 同 |
| 阴影 | `0 24px 70px rgba(0,0,0,.55)` | `0 18px 50px rgba(15,23,42,.10)` |
| 缓动 | `cubic-bezier(.22,.61,.36,1)` | 同 |

### 7.3 视图

| # | 视图 | 关键交互 |
| --- | --- | --- |
| 1 | 项目列表 | 卡片网格、拖入目录、右键菜单 |
| 2 | 项目配置 | 基本信息/窗口/注入+权限；identifier 实时校验 |
| 3 | 目标与构建 | Windows/Android 卡片，不可用显示原因；构建 → 抽屉升起 |
| 4 | 构建控制台 | 阶段条 + 虚拟化日志（末 5000 行）+ 取消 + 失败诊断卡；Ctrl+B/L/Esc 实装 |
| 4.5 | 历史 | 每次构建一条（目标/时间/耗时/退出码/产物数/日志入口），数据来自 `<data>/logs/<slug>/*.json` |
| 5 | 产物 | 扫描产物目录（类型/大小/时间）、打开/复制、`adb install -r`；勾「装到虚拟机」后无设备也能装（自动启动 AVD 等系统就绪） |
| 6 | Doctor | 项/状态/当前值/修复命令（可复制） |
| 7 | 设置 | 镜像、代理、工具链版本与实测路径、产物目录、日志保留 |

布局：左 240px 项目轨 + 主区 + 底部可拉伸抽屉。1200×800 起，最小 960×640。

### 7.4 主题系统（照 MonaHub，扩成三态）

- `:root` 暗色基准；`<html data-theme="light">` 覆盖令牌；`color-scheme` 跟随。
- 首屏防闪：`index.html` 的 `<head>` 内联脚本先落属性再加载 bundle。
- 偏好三态 `localStorage['ake:theme']` = `system|dark|light`；`system` 时监听 `matchMedia('(prefers-color-scheme: light)')` 的 `change` 实时跟随。
- 切换控件：顶栏药丸下拉（比循环按钮更清楚"当前是系统色"）。
- 切换瞬间 `<html>` 加 `.theme-transition` 约 200ms 过渡，`prefers-reduced-motion` 禁用。

**从 MonaHub 继承的坑**：① `.glass` 半透明在浅色下会把模态盖回半透明 → 模态/抽屉用不透明 `var(--card)`；② 阴影与状态色必须随主题换（白底上 `#4ade80` 对比度不足）；③ 渐变只用于背景/装饰，不用于正文。

**Ake 独有例外**：控制台抽屉在浅色下**仍用深色**（`--console-bg`），等宽日志在纯白上看久了刺眼。

### 7.5 空态与失败态

- 空列表：中央拖放区（全应用唯一重动效处）。
- Doctor 红项：构建按钮不消失，点击给顺序化引导。
- 构建失败：日志尾 3 行高亮 + 已知模式中文建议（`link.exe not found` / `NDK not found` / 源不可达）。

---

## 8. 风险与对策

| 风险 | 概率 | 影响 | 对策 |
| --- | --- | --- | --- |
| Rust 迭代比 Python 慢 | 确定 | 开发节奏 | 前端 `vite dev` 热更；core 只跑 `cargo test` 门禁，不反复全量构建 |
| 进程树取消不干净 | 中 | 残留 gradle/java | Job Object + 单测（起一个 fork 孙进程的假命令验证） |
| 自举覆盖正在运行的 exe | 中 | 构建失败/文件锁 | 独立 `--target-dir` + 产物分离目录 |
| cargo 源不可达（本机已发生） | 高 | 构建卡死 | 构建前探连通性，失败即报错并给切换命令 |
| NSIS/WiX 首次从 GitHub 下载失败 | 高 | Windows 打包失败 | 预置缓存 + Doctor 检查 |
| Gradle 首次拉依赖超时 | 高 | Android 首次构建 30min+ | 检测 `~/.gradle` 预热；可配 aliyun 镜像 |
| 本机两个 toolchain 的 cargo 损坏 | 已确认 | 误判"环境正常" | Doctor 用 `rustup run <tc> cargo -V` 真正执行 |
| **Windows 禁止创建符号链接** | **已确认** | Android 构建在 jniLibs 阶段直接失败 | Doctor 真建一个链接来探测；提示开「开发人员模式」或管理员运行 |
| 系统代理指向未启动的端口 | 已确认 | cargo 静默连不上 | 工作区 `.cargo/config.toml` 写 `proxy = ""`；Doctor 查源连通性 |
| sidecar 命名/triple 写错 | 中 | Ake 启动即找不到工具 | 构建期 `build.rs` 校验存在性，缺失直接 fail |

---

## 9. 里程碑

| 里程碑 | 交付 | 验收 |
| --- | --- | --- |
| **M0 工具链 + 模板** | NDK、android targets、受管 `cargo-tauri`、模板 | **桌面 ✅**：`Hello Ake_0.1.0_x64-setup.exe` 1.07MiB，装出即跑。**Android ⛔**：卡在符号链接权限（环境前提，非代码） |
| **M1 ake-core + CLI** | `ake doctor`、`ake build`（工作区/conf/runner/产物扫描/发布/ABI 选择/签名）、共享 `CARGO_TARGET_DIR`、独立 `GRADLE_USER_HOME` | **15 个单测**通过；Windows 与 Android 端到端均出包（§9.1） |
| **M2 Tauri 壳** | 视图 1–4 + Channel 日志 + 主题三态 | 窗口内完成一次构建并看到日志/产物 |
| **M3 完善** | 视图 5–7、图标/注入、签名 profile、失败诊断、`adb install` | 视图 5（产物）+ `adb install -r` ✅；视图 6/7、失败诊断仍缺 |
| **M4 分发** | Ake 自身 `nsis` 安装包、sidecar 打包、文档 | sidecar 已打进 Ake 安装包，见 §9.3 |

### 9.1 M1 端到端实测（2026-11-27）

用我们自己的 CLI 跑（不是直接调 tauri-cli）：

```bash
ake build --project examples/hello/project.json --target windows \
  --cache-target <共享 target> --build-root <workspace>
```

结果：

| 检查 | 结果 |
| --- | --- |
| 工作区组装 | ✅ 模板 + dist 组装到 `e2e/hello_ake/windows`，identifier/版本/窗口配置都落进 `tauri.conf.json` |
| Windows 产物 | ✅ nsis **1.07 MiB** + msi **1.55 MiB**，5m54s（含首次编译 single-instance 插件与 LTO 链接） |
| 产物发布 | ✅ 复制到 `Desktop\ake-out` |
| 取消 | ✅ 单测：600ms 后取消，`ping -n 20` 整棵进程树被 Job Object 终止，总耗时 0.61s |
| Doctor | ✅ 10 通过 / 0 阻塞 / 1 警告（坏的备用 toolchain 不再拦构建） |
| Android 产物 | ✅ **签名 APK**：`app-universal-release.apk` **5.6 MB**（只编 arm64；4 ABI 是 17 MB），274s |
| APK 校验 | ✅ `apksigner verify`：`CN=Ake, O=Ake, C=CN`；`aapt2 dump badging`：`com.ake.hello` v0.1.0 label「Hello Ake」 |
| 签名机制 | 首次构建用 `keytool` 生成 PKCS12 自签名证书（每项目一个，存 `%LOCALAPPDATA%\Ake\keystores`），注入 `signingConfigs` + `keystore.properties` |
| 取消/等待 | ✅ 修复「子进程退出但孙进程（gradle daemon）占着 stdout 管道导致永不返回」——现在退出后 400ms 排空即收工 |

### 9.2 增量构建（2026-11-27）

原来每轮构建都 `rm -rf` 工作区再全量拷贝、并且无条件跑 `tauri android init`——等于每轮
强制 Gradle reconfigure + cargo 重新指纹。改成：

| 改动 | 原行为 | 现行为 |
| --- | --- | --- |
| 工作区 | 每轮 `remove_dir_all` + 全量拷贝 | 按内容增量同步，相同文件不落盘（保 mtime） |
| 模板占位符文件 | 每轮覆盖回 `__APP_SLUG__` 再替换 | **已存在的 `Cargo.toml`/`main.rs`/`lib.rs` 不再覆盖**（否则 mtime 每轮变 → 每轮重编 crate） |
| `tauri icon` | 每轮重跑（重写整套图标） | 源图指纹未变就跳过（`icons/.ake-stamp`） |
| `tauri.conf.json` / `capabilities` | 每轮无条件重写 | 内容没变不写（否则 `rerun-if-changed` 每轮失效） |
| `keystore.properties` | 每轮重写 | 同上 |
| `android init` | 每轮执行 | `gen/android/app/build.gradle.kts` 存在就跳过 |
| dist | 整目录覆盖 | 增量同步 + 清理源里已删除的文件；`index.html` 单独按"注入后结果"比对 |

实测（同一项目，改动后连续三次取后两次）：

| 目标 | 改之前 | 改之后 |
| --- | --- | --- |
| Windows（nsis） | ~115s（出 msi 时 ~330s） | **10–15s** |
| Android（arm64） | **274s** | **33–35s** |
| 工作区阶段 | ~1s（全量拷贝） | **0.02–0.05s** |
| `android init` | 每轮执行 | 跳过 |
| cargo 重编 | 每轮重编 app crate（LTO ≈ 100s） | **0** 次 |

改动后第一次仍会重编一次（旧逻辑把工作区文件改写过），之后稳定。产物签名仍有效（`CN=Ake` 复核通过）。

**Windows 默认只出 nsis**：msi 由 WiX `light.exe` 生成，单这一项就比 nsis 慢一个数量级；
`targets.windows.bundles` 可配 `["nsis"]` / `["nsis","msi"]`。

**踩坑记录**：测量期间 shell 里残留 `CARGO_TARGET_DIR`，`cargo build -p ake-cli` 把新二进制写到
了别处，我一直拿旧 exe 测——表现为"改了代码但行为没变"。判据：`stat target/debug/ake.exe` 的
mtime 必须晚于源文件。

`ake build --clean` 可强制回到全量重建。

期间修掉两个真 bug：模板缺 `main.rs`/`build.rs`（表现为 `no targets matched` + `can't open main binary`）、门禁把备用 toolchain 当阻塞项。

---

### 9.3 M3/M4：产物页、adb 装机（含虚拟机）、sidecar（2026-11-27）

| 检查 | 结果 |
| --- | --- |
| 单测 | `ake-core` **25 过 / 2 ignored**（新增 adb 设备表解析、AVD 选择、产物扫描；2 条 ignored 是需要设备/模拟器的 live 测试）；`ake-app` **1 过**（sidecar 优先级） |
| 真机装机链路 | 模拟器 `emulator-5554`：`AKE_LIVE_APK=<apk> cargo test -p ake-core live_install -- --ignored` → `Success`；`pm list packages` 见 `com.ake.hello` v0.1.0 |
| 冷启动虚拟机 | 先杀掉模拟器，再在产物页勾「装到虚拟机」点安装：Ake 执行 `emulator -avd Small_Phone` → 轮询 `sys.boot_completed=1` → `adb install -r`；界面提示「已安装到 emulator-5554：app-universal-release.apk」 |
| 无设备 | `adb devices` 空表 → 「未检测到设备 + USB 调试提示」；未勾虚拟机时装机按钮禁用 |
| sidecar | `src-tauri/binaries/cargo-tauri-x86_64-pc-windows-msvc.exe`（16.2 MB）经 `tauri.windows.conf.json#bundle.externalBin` 打进安装包；静默安装后 `<安装目录>\cargo-tauri.exe` 16.2 MB；`src-tauri/build.rs` 缺文件直接编译失败 |
| sidecar 运行时优先 | 装好的 Ake 体检显示 `tauri-cli 引擎 tauri-cli 2.12.6（C:\tmp\scratch\ake\install\cargo-tauri.exe）`——用的是 exe 同目录 sidecar，不是 `%LOCALAPPDATA%` 的受管副本；单测 `prefers_bundled_sidecar` 锁住该优先级 |
| 资源 | `tauri.conf.json#bundle.resources` 把 `../template/` 装到 `<安装目录>\template`——之前安装版找不到模板，只能落到开发期回退路径 |
| 安装包 | `Ake_0.1.0_x64-setup.exe` **7.64 MiB**（16 MB sidecar + 模板经 NSIS LZMA 压缩） |
| 安装成功判据 | 看 adb 输出含 `Success` 且不含 `Failure`；个别 adb 版本在设备端失败仍返回 0 |
| 虚拟机配置 | AVD 选择与开关存 `localStorage`（`ake:avd` / `ake:vmAuto`）。项目级持久化等 `save_project` 接进 UI 之后再搬进 `project.json` |
| 顺带修复 | 体检页此前**从不自动刷新**、失败时静默显示硬编码 fallback（假的「9/10 通过」）；现在首次进入自动检测，错误原文上屏 |
| 页面探测策略 | 产物/体检**不在每次切页时重新探测**：本会话首次进入（或切换项目）跑一次，之后只用页内「刷新 / 重新检测」按钮。状态缓存在组件模块级 `$state`，切走再回来直接显示上次结果；设备行标「上次检测 HH:MM」，避免把缓存当实时 |
| 控制台黑框 | GUI spawn 控制台程序（cargo/rustup/reg/adb/emulator/keytool/icacls/构建命令）统一加 `CREATE_NO_WINDOW`（`ake-core/src/spawn.rs`）。窗口轮询核验：进「产物」「体检」全程 **0 个新控制台窗口**；emulator 自己的 Qt 窗口不受影响（实测能正常启动） |

**已知坑**：NSIS 默认装到 `%LOCALAPPDATA%\Ake`，与 Ake 的 toolchain/cache 数据目录同址。干净机器无冲突；
同机「开发版 + 安装版」并存时两者共享该目录，安装文件与数据互不覆盖。后续可把数据根挪到
`%LOCALAPPDATA%\Ake\data`，需要一次迁移。

---

### 9.4 M3 收尾：配置落盘、项目 CRUD、构建门禁（2026-11-27）

| 检查 | 结果 |
| --- | --- |
| 配置自动保存 | 改「应用名」→ 600ms 防抖 → `%APPDATA%\Ake\projects\hello\project.json` 落盘（实测 Hello Ake → Hello Ake 2 → 复原）；顶栏显示 保存中…/已保存/保存失败 |
| 项目新建 | 侧栏「＋」走系统目录框，选一个含 `index.html` 的目录（实测 `C:\tmp\scratch\ake\sample-app`）→ 生成 `prj_<nanos>`、name `sample-app`、identifier `com.ake.sample_app`，写入 `%APPDATA%\Ake\projects\<id>` |
| 项目删除 | ✕ 两段确认（3 秒内再点一次）→ 目录删除、列表与当前选中回落 |
| 拖拽新建 | Tauri 原生 `onDragDropEvent` 取真实路径后走同一个 `addProject`（未单独自动化） |
| 构建门禁 | `build_gates` 跑一次 doctor 拆两套。正常环境：Windows 6/7、Android 11/12，均「就绪」；**去掉 JAVA_HOME 启动**：Android「缺依赖 · JDK 17 JAVA_HOME 未设置」+ 修复命令，「构建 Android」禁用，Windows 不受影响 |
| 门禁拦截 | 构建前用缓存门禁过滤 `!ok && blocking`：有阻塞项则中止并把标题/实测值/修复命令写进控制台 |
| 空路径 | 保存前 `Project::normalize`：`iconSource` / `artifactDir` / `preBuild.cwd` 的空串按未填处理（否则 `tauri icon ""` 会失败） |
| 单测 | core **28 过 / 2 ignored**（新增 `from_source_dir`、`normalize`）；`svelte-check` 101 文件 0 error |

---

### 9.5 P1：设置页、失败诊断、图标选择、注入编辑（2026-11-27）

| 检查 | 结果 |
| --- | --- |
| 设置落盘 | 设置页改「cargo 镜像」→ 600ms 防抖 → `%LOCALAPPDATA%\Ake\settings.json` 实测内容 `cargoMirror: "https://rsproxy.cn/index/"`；顶栏「已保存」 |
| 设置 → 构建接线 | 清空镜像后构建，工作区 `.cargo/config.toml` 只有 `[net] git-fetch-with-cli`（无镜像块、无 `[http]`）；镜像/代理的三种组合另有单测 `proxy_modes_write_expected_config`、`sparse_registry_prefix` 锁住 |
| 设置页信息 | 工具链显示 `v2.12.6 · 随安装包分发` 与真实路径 `C:\tmp\scratch\ake\install\cargo-tauri.exe`——路径来自运行期解析，不是常量拼的 |
| 日志落盘 | 每次构建写 `%LOCALAPPDATA%\Ake\logs\<slug>\<target>-<epoch>.log`（实测 6,096 B），控制台额外打印「日志：<path>」；按 `logKeep` 只留最近 N 份（按 mtime 删） |
| 失败诊断 | 构建日志命中 USTC 镜像 + 死代理时，抽屉顶部出「诊断 · 网络/代理连不上 —— 体检页看「系统代理」「crates.io 连通性」；设置页可切 cargo 镜像或关代理」；规则表 11 条（MSVC/NDK/JDK/符号链接/占用/Gradle/工具链/签名/aapt2/网络/Rust），纯前端 `lib/diagnose.ts` |
| 注入 JS/CSS | 主入口是 **5 个预设开关**（禁用右键菜单 / 拦截拖入文件 / 禁用 Ctrl 缩放 / 禁用文本选择 / 隐藏滚动条），存的是 id 不存代码，实现在 `model::INJECT_PRESETS`，后端按「预设 → 自定义」拼接；自定义代码默认折叠，有内容才自动展开。`sync_index` 写 `dist/ake-inject.js` / `dist/ake-inject.css` 并插 `<script src>` / `<link>`，不内联——内容里的 `</script>`/`</style>` 不会闭合标签；关掉注入会删文件与标签。单测 `inject_uses_external_files` + `inject_presets_compose_by_kind`（未知 id 被 normalize 丢掉、CSS 预设不进 JS） |
| 图标源图 | 配置页「选择…」走新命令 `pick_file(['png'])`（dialog 插件 `add_filter`）；扩展名非 png 时字段下方红字提醒（保存时 `validate` 兜底）。**未自动化点开对话框** |
| 原生控件 | 滚动条（全局 + 控制台深色专用）、复选框、数字框箭头、文本域拉伸把手全部 `appearance: none` 自绘；代理三态由原生 `<select>` 改成药丸按钮组 |
| 滚动条坑 | **不能**同时写 `scrollbar-width` / `scrollbar-color`：Chromium 会切回 Fluent 原生滚动条，`::-webkit-scrollbar` 全部失效，且带上下箭头按钮。只留 `::-webkit-scrollbar` + `::-webkit-scrollbar-button { display: none }` 才对 |
| 布局坑 | `.main` 用 grid `auto auto minmax(0,1fr) auto` 而不是 flex column：flex 下控制台被内容挤出视口（`min-height:0` 也没救）。抽屉 `max-height: min(320px, 45vh)`，`log` 用 `flex:1; min-height:0`。最小窗口 960×640 逻辑像素下 `mainOverflow=0`、footer 可见 |
| 单测 | core **35 过 / 2 ignored**（新增 settings 3 条、workspace 3 条、预设合成 1 条）；`ake-app` 1 过；`svelte-check` 103 文件 0 error |
| 体积 | 安装包 7.68 MiB（新增代码 +4 万字节级） |

**验证时的环境事实**：本机 cargo 全局配置把 crates-io 换成了 USTC 镜像，且代理端口已停 → 构建在「更新索引」阶段失败。这是环境问题，不是 Ake 的回归；同一日志正好用来验证诊断规则命中。

**待定**：Ake 自己的窗口仍用系统标题栏（无边框窗口在 Windows 上会失去边缘拖拽缩放，需要额外插件）。要换自绘标题栏得连缩放一起处理。

---

### 9.6 R2：数据根分离、构建历史、快捷键、单实例、无边框窗口（2026-11-27）

| 检查 | 结果 |
| --- | --- |
| 数据根 | 数据从安装目录 `%LOCALAPPDATA%\Ake` 收到 `%LOCALAPPDATA%\Ake\data`（`paths.rs`）；首次启动把 `toolchain/cache/builds/logs/keystores/settings.json` 同卷 `rename` 进来，**目标已存在就跳过**（幂等，迁移到一半崩过也不会覆盖）。程序文件不动 |
| 构建历史 | `history.rs`：每次构建落 `<target>-<started>.json`（目标/开始时间/耗时/退出码/工作区/产物/日志路径）与同名 `.log`；构建阶段抛错（含取消、前端命令失败）记 `code: -1`。`prune` 按 `logKeep` 同时删 json+log，孤儿日志只清比最老记录还旧的。实测 5 条：`457.4s / 274.4s / 186.3s` 三次成功（数据根迁移后首次全量、之后增量），`退出码 1`（取消）、`未完成（无退出码）`（前端命令失败）各一条 |
| 历史视图 | 新增「历史」页：时间/目标/耗时/退出码/产物数，逐条「日志」「构建目录」，空态直接给两个构建按钮；每条末尾「×」→「确认」（3 秒内再点）删除，记录与同名日志一起删，交互与删除项目一致 |
| 快捷键 | `Ctrl+B` 构建、`Ctrl+L` 清屏、`Esc` 收抽屉、`Ctrl+1..5` 切配置/目标/产物/历史/体检；焦点在输入框/文本域时不劫持 |
| 单实例 | `tauri-plugin-single-instance`（最先注册）：第二次启动只 `show`+`unminimize`+`set_focus` 已有窗口。实测再启动一次后 `ake-app` 进程数仍为 1 |
| Android 环境自探测 | `build_env` 改用 `doctor::java_home()/android_home()/ndk_home()` 补齐环境变量；新增 `ndk_home()` 取 `ndk/` 下版本号最大者；`JAVA_HOME` 没配时扫 `Program Files\Java`、`Eclipse Adoptium`、`Android Studio\jbr` |
| 无边框标题栏 | `decorations: false` + 自绘 40px 标题栏（`data-tauri-drag-region` 拖拽、最小化/最大化/关闭用 `@tauri-apps/api/window`）+ 8 个 4×4/10×10 边缘把手走 `startResizeDragging`；capabilities 补 `allow-minimize/toggle-maximize/close/start-dragging/start-resize-dragging` |
| 清理 | 删掉 `template/template/` 那份 1.7 KB 死副本（会被 `resources` 一起打进安装包） |
| 控制台滚动 | 贴底时自动跟随新行；用户滚上去（距底 > 24px）就不抢滚动位置，右下角给「↓ 最新」回到跟随；Ctrl+L 清屏后恢复跟随。实测：划到顶 `gap=279` 并出现按钮，新行到达 5s/15s 后 `top` 仍为 0；点「↓ 最新」后 `gap=0`，新行到达时 `top 259→279` 继续跟随 |
| 构建前命令失败 | 之前 `run_streaming` 的退出码被丢弃：前端 `pnpm build` 失败还会继续用旧 dist 打出「能装但内容过期」的包。现在非零退出立即中止并在日志写「构建前命令失败（退出码 N），已中止」，历史记一条 `未完成`。实测 `exit 1` 在 124ms 内中止 |
| 迁移副作用 | 数据根一变，cargo 指纹里的路径随之变化 → **每个项目迁完第一次构建会全量重编一次**，之后回到增量 |
| 单测 | core **39 过 / 2 ignored**（新增 paths 2 条、history 2 条）；`svelte-check` 104 文件 0 error |

---

### 9.7 CLI 与 GUI 同源 + cargo 镜像预判（2026-11-27，本机）

| 检查 | 结果 |
| --- | --- |
| 同源 | 构建会话（日志落盘 + 历史记录 + 按 `logKeep` 裁剪）从 Tauri 命令抽到 `ake_core::job::run`；GUI 只把事件转成 Channel 消息，CLI 直接打印。单测 `failed_build_still_writes_log_and_history` 锁住「启动阶段失败也要留日志与历史」 |
| CLI 读设置 | `ake build` 启动打印 `设置：代理 禁用｜cargo 镜像 …｜产物 …｜历史保留 20 条`；默认产物目录取自 `settings.json`，项目自己的 `artifactDir` 仍优先 |
| CLI 写历史 | 实测 `ake build --target windows` 把 `windows-<epoch>.{json,log}` 写进同一个 `%LOCALAPPDATA%\Ake\data\logs\hello_ake\`，GUI「历史」页同源可见；镜像不可达那次记 `code:-1` |
| CLI flag | `--cargo-mirror/--cargo-source/--proxy/--no-proxy/--clean` 只覆盖本次、不回写 settings；`--cache-target` 默认与 GUI 共用 `data/cache/target`；`cargo-tauri.exe` 若与 `ake.exe` 同目录则优先用它 |
| 镜像预判 | `net::reachable`：≤2s TCP 探测，设了代理就发 `CONNECT host:443` 看状态码；不可达立即失败，错误带主机 + 具体原因（DNS/拒绝/407），并提示 `AKE_SKIP_NET_CHECK=1` 可跳过。单测覆盖本地监听可达、关闭端口失败、代理 200/407 |
| 死镜像实测 | settings 指向 `https://no-such-mirror.invalid/…`：**2.27s** 退出（此前要等 cargo 重试到 ~60s），报 `no-such-mirror.invalid:443 连不上：不知道这样的主机 (os error 11001)`，历史记一条 `code:-1` |
| 正常构建实测 | CLI 首次全量 `290.4s`（壳/环境与上次 GUI 构建的 CARGO_HOME 不同 → 指纹失效），第二次 `21.8s` 增量；把项目 `artifactDir` 置空后，产物复制到 settings 的 `C:/tmp/scratch/ake/cli-artifact`，退出码 0 |
| 单测 | core **43 过 / 2 ignored**（新增 net 3 条、job 1 条）；`ake-app` 通过；`cargo check -p ake-app -p ake-cli` 通过 |

---

### 9.8 图标重设计与历史逐条删除（2026-11-27，本机）

| 检查 | 结果 |
| --- | --- |
| 图标 | 深色圆角 tile + 绿色描边 + 蓝紫渐变 A + 绿色封条（封条兼作横杠，尾部一枚深色标签）。1024 源图留在 `src-tauri/icons/icon.png`；`cargo-tauri icon` 生成 32/128/256 + `icon.ico`(16/24/32/48/64/256) + `icon.icns` |
| 图标坑 1 | 只替换 `icons/*` 不碰 `build.rs` 时，`tauri-build` 的资源步骤不重跑，**exe 里仍是旧图标**（PE 里 256 帧 9865 B = 旧 @2x）。`touch src-tauri/build.rs` 后重建 → 23682 B，与新 @2x 一致 |
| 图标坑 2 | NSIS 安装器图标默认是 NSIS 自带图标；要在 `tauri.windows.conf.json` 显式写 `bundle.windows.nsis.installerIcon = "icons/icon.ico"`，否则 setup.exe 图标不变 |
| 图标验收 | PE 资源 RT_ICON 六帧尺寸 16/24/32/48/64/256；`ExtractAssociatedIcon` 导出 32px 与新图一致；静默安装后的 `ake-app.exe` 同样 |
| 标题栏品牌 | 自绘标题栏左侧不再是纯色渐变块，改用真实图标（`ui/public/ake-icon.png`，64px 由 `src-tauri/icons/icon.png` 缩出）；CDP 实测 `naturalWidth=64`、显示 15px、透明圆角透出标题栏底色 |
| 历史删除 | 每条末尾「×」→「确认」（3 秒内再点才删，超时自动撤销），记录 json 与同名 log 一起删；core `history::remove` 幂等（不存在返回 0），单测覆盖 |
| 删除验收 | CDP 实跑：6 行 → 第一次点击变「确认」文件仍在 → 3.4s 自动回到「×」→ 两次点击后行数 6→5、合成记录的 json/log 均消失、其余 5 条完好 |

---

## 10. 待确认的次要问题

1. 产物默认目录：`Desktop\ake-out` 还是 `%LOCALAPPDATA%\Ake\out`？
2. ~~`adb install -r` 一键装机放进 M3 还是砍掉？~~ **已做**（§9.3）。
3. ~~Ake 自身的 identifier 用什么？~~ **已定**：`com.offblink.ake`（`src-tauri/tauri.conf.json`）。
