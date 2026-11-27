import { invoke } from '@tauri-apps/api/core';
import { Channel } from '@tauri-apps/api/core';

export type Target = 'windows' | 'android';

export interface WindowConf {
  width: number;
  height: number;
  resizable: boolean;
  decorations: boolean;
  transparent: boolean;
}

export interface PreBuild {
  enabled: boolean;
  command: string;
  cwd?: string | null;
}

export interface Project {
  id: string;
  name: string;
  identifier: string;
  version: string;
  sourceDir: string;
  preBuild: PreBuild;
  iconSource?: string | null;
  window: WindowConf;
  capabilities: string[];
  singleInstance: boolean;
  inject: { js: string; css: string; presets: string[] };
  artifactDir?: string | null;
  targets: {
    android: { output: string; keystoreProfile?: string | null; abis: string[] };
    windows: { bundles: string[] };
  };
}

export interface Check {
  key: string;
  title: string;
  ok: boolean;
  /// 不通过时是否阻塞构建；备用 toolchain 损坏这类只警告。
  blocking: boolean;
  detail: string;
  hint?: string | null;
}

/// 后端 `BuildEvent` 用 `#[serde(tag = "kind")]` 序列化，字段名随之变化。
export type BuildEvent =
  | { kind: 'stage'; name: string }
  | { kind: 'line'; text: string }
  | { kind: 'done'; code: number; dir: string; artifacts: string[] };

export interface BuildSummary {
  code: number;
  dir: string;
  artifacts: string[];
  copied: string[];
  /** 本次构建的日志文件；写不出来时为 null。 */
  log?: string | null;
}

/// 全局设置：跨项目，存 `%LOCALAPPDATA%\Ake\settings.json`。
export interface Settings {
  /** system = 继承系统代理 · custom = 用 proxy · off = 显式禁用（后端会归一化非法值） */
  proxyMode: string;
  proxy: string;
  /** cargo 稀疏索引镜像，空 = crates.io 直连。 */
  cargoMirror: string;
  /** Gradle 发行版镜像前缀，空 = 官方源。 */
  gradleMirror: string;
  /** 空 = 桌面\ake-out。 */
  artifactDir: string;
  logKeep: number;
}

export interface AppInfo {
  dataRoot: string;
  buildRoot: string;
  logDir: string;
  tauriBin: string;
  tauriVersion: string;
  /** true = 随安装包分发的 sidecar。 */
  tauriBundled: boolean;
}

export async function listProjects(): Promise<Project[]> {
  return invoke<Project[]>('list_projects');
}

export async function saveProject(project: Project): Promise<void> {
  await invoke('save_project', { project });
}

/// 从已有前端目录（须含 index.html）新建项目。
export async function createProject(sourceDir: string): Promise<Project> {
  return invoke<Project>('create_project', { sourceDir });
}

export async function deleteProject(id: string): Promise<void> {
  await invoke('delete_project', { id });
}

/// 系统目录选择框（Rust 侧 dialog 插件）。
export async function pickDirectory(): Promise<string | null> {
  return invoke<string | null>('pick_directory');
}

/// 系统文件选择框；`filters` 是扩展名白名单（如 `['png']`）。
export async function pickFile(
  filters?: string[],
  title?: string,
): Promise<string | null> {
  return invoke<string | null>('pick_file', { filters: filters ?? null, title: title ?? null });
}

export interface InjectPreset {
  id: string;
  label: string;
  /** true = CSS 片段，false = JS 片段。 */
  css: boolean;
}

/// 预设目录来自后端（core 是唯一来源）。
export async function injectPresets(): Promise<InjectPreset[]> {
  return invoke<InjectPreset[]>('inject_presets');
}

export async function loadSettings(): Promise<Settings> {
  return invoke<Settings>('load_settings');
}

/** 后端会归一化并在校验失败时抛中文错误，返回落盘后的实际值。 */
export async function saveSettings(settings: Settings): Promise<Settings> {
  return invoke<Settings>('save_settings', { settings });
}

export async function appInfo(): Promise<AppInfo> {
  return invoke<AppInfo>('app_info');
}

export interface BuildRecord {
  /** windows / android */
  target: string;
  /** Unix 秒（构建开始） */
  started: number;
  elapsedMs: number;
  /** 构建进程退出码；-1 = 启动阶段就失败 */
  code: number;
  dir: string;
  artifacts: string[];
  copied: string[];
  log?: string | null;
}

/** 构建历史（新的在前），来自 `<data>/logs/<slug>/*.json`。 */
export async function listBuilds(project: Project, limit = 50): Promise<BuildRecord[]> {
  return invoke<BuildRecord[]>('list_builds', { project, limit });
}

/** 删除一条构建历史（记录与同名日志一起删）。 */
export async function deleteBuild(
  project: Project,
  target: string,
  started: number,
): Promise<void> {
  await invoke('delete_build', { project, target, started });
}

export interface Gates {
  windows: Check[];
  android: Check[];
}

/// 一次体检拆成两套门禁，目标页与构建前检查共用。
export async function buildGates(): Promise<Gates> {
  return invoke<Gates>('build_gates');
}

export async function doctor(): Promise<Check[]> {
  return invoke<Check[]>('doctor');
}

export async function validateProject(project: Project): Promise<string | null> {
  try {
    await invoke('validate_project', { project });
    return null;
  } catch (e) {
    return String(e);
  }
}

/** 构建：日志走 Channel，命令返回时拿到产物列表。 */
export async function build(
  project: Project,
  target: Target,
  onEvent: (e: BuildEvent) => void,
): Promise<BuildSummary> {
  const channel = new Channel<BuildEvent>();
  channel.onmessage = onEvent;
  return invoke<BuildSummary>('build', { project, target, onEvent: channel });
}

export async function cancel(): Promise<void> {
  await invoke('cancel_build');
}

export interface Artifact {
  path: string;
  name: string;
  kind: 'apk' | 'aab' | 'nsis' | 'msi' | 'exe';
  size: number;
  /** Unix 秒；0 表示读不到。 */
  modified: number;
}

export interface Device {
  serial: string;
  state: string;
  model?: string | null;
  emulator: boolean;
}

export interface InstallOutcome {
  ok: boolean;
  output: string;
}

export async function listArtifacts(dir: string): Promise<Artifact[]> {
  return invoke<Artifact[]>('list_artifacts', { dir });
}

export async function defaultArtifactDir(): Promise<string> {
  return invoke<string>('default_artifact_dir');
}

export async function revealPath(path: string): Promise<void> {
  await invoke('reveal_path', { path });
}

export async function adbDevices(): Promise<Device[]> {
  return invoke<Device[]>('adb_devices');
}

export async function adbInstall(apk: string, serial?: string | null): Promise<InstallOutcome> {
  return invoke<InstallOutcome>('adb_install', { apk, serial: serial ?? null });
}

export async function emulatorAvds(): Promise<string[]> {
  return invoke<string[]>('emulator_avds');
}

/** 启动（或复用）虚拟机并等系统起来，返回可安装的 serial。 */
export async function bootEmulator(avd: string): Promise<string> {
  return invoke<string>('boot_emulator', { avd });
}
