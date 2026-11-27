import type { Project } from './ipc';

export const mockProjects: Project[] = [
  {
    id: 'hello',
    name: 'Hello Ake',
    identifier: 'com.ake.hello',
    version: '0.1.0',
    sourceDir: 'C:/Users/37549/Desktop/Vibe Coding/useful/Ake/examples/hello/dist',
    iconSource: 'C:/tmp/scratch/ake/icon-source.png',
    preBuild: { enabled: true, command: 'pnpm build', cwd: null },
    window: { width: 900, height: 640, resizable: true, decorations: true, transparent: false },
    capabilities: ['core:default'],
    singleInstance: true,
    inject: { js: '', css: '', presets: ['no-context-menu', 'no-select'] },
    targets: { android: { output: 'apk', abis: ['aarch64'] }, windows: { bundles: ['nsis'] } },
  },
  {
    id: 'galleria',
    name: 'Galleria',
    identifier: 'com.offblink.galleria',
    version: '1.2.0',
    sourceDir: 'C:/Users/37549/Desktop/demo/galleria/dist',
    preBuild: { enabled: false, command: '', cwd: null },
    window: { width: 1200, height: 800, resizable: true, decorations: false, transparent: true },
    capabilities: ['core:default', 'dialog:default', 'opener:default'],
    singleInstance: false,
    inject: { js: '', css: 'body{background:#000}', presets: ['hide-scrollbar'] },
    targets: { android: { output: 'aab', abis: ['aarch64', 'armv7'] }, windows: { bundles: ['nsis', 'msi'] } },
  },
];

export const mockLog = [
  '[1/7] 校验 project.json',
  '[2/7] 体检通过（10 项）',
  '[3/7] 准备构建目录 hello/android',
  '[4/7] 图标 → 32 个资源',
  '[5/7] android init（复用已有 gen/android）',
  '[6/7] cargo build --target aarch64-linux-android',
  '   Compiling tauri v2.12.7',
  '   Compiling hello v0.1.0',
];

export const isTauri = (): boolean =>
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
