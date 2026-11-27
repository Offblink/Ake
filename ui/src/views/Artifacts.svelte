<script module lang="ts">
  // 页面级缓存：切走再回来不重新探测——探测用各自的「刷新」按钮触发。
  // 只有本会话首次进入、或切换项目时才自动跑一次。
  export const artifactCache = $state({
    projectId: '',
    dir: '',
    items: [] as import('../lib/ipc').Artifact[],
    devices: null as import('../lib/ipc').Device[] | null,
    serial: null as string | null,
    devicesAt: 0,
    avds: [] as string[],
  });
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import {
    adbDevices,
    adbInstall,
    bootEmulator,
    defaultArtifactDir,
    emulatorAvds,
    listArtifacts,
    revealPath,
    type Artifact,
    type Device,
    type Project,
  } from '../lib/ipc';
  import { isTauri } from '../lib/mock';

  let { project, recent = [] }: { project: Project; recent?: string[] } = $props();

  let dir = $state(artifactCache.dir);
  let items = $state<Artifact[]>(artifactCache.items);
  let devices = $state<Device[] | null>(artifactCache.devices);
  let serial = $state<string | null>(artifactCache.serial);
  let devicesAt = $state(artifactCache.devicesAt);
  let loading = $state(false);
  let installing = $state<string | null>(null);
  let notice = $state<{ ok: boolean; text: string } | null>(null);

  // 虚拟机：勾选后没设备也能装——Ake 负责启动 AVD 并等系统起好。
  let avds = $state<string[]>(artifactCache.avds);
  let avd = $state<string | null>(null);
  let vmAuto = $state(false);
  let booting = $state(false);

  const fmtSize = (n: number) =>
    n >= 1024 * 1024 ? `${(n / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`;

  const fmtTime = (sec: number) =>
    sec
      ? new Date(sec * 1000).toLocaleString('zh-CN', {
          month: '2-digit',
          day: '2-digit',
          hour: '2-digit',
          minute: '2-digit',
        })
      : '—';

  async function refresh() {
    if (!isTauri()) {
      notice = { ok: false, text: '浏览器预览：产物列表需要 Ake 后端' };
      return;
    }
    loading = true;
    try {
      if (!dir) dir = await defaultArtifactDir();
      items = await listArtifacts(dir);
      artifactCache.dir = dir;
      artifactCache.items = items;
    } catch (e) {
      notice = { ok: false, text: String(e) };
    } finally {
      loading = false;
    }
  }

  async function refreshDevices() {
    if (!isTauri()) return;
    try {
      devices = await adbDevices();
      const usable = devices.filter((d) => d.state === 'device');
      if (!serial || !usable.some((d) => d.serial === serial)) {
        serial = usable[0]?.serial ?? null;
      }
      artifactCache.devices = devices;
      artifactCache.serial = serial;
      devicesAt = Date.now();
      artifactCache.devicesAt = devicesAt;
    } catch (e) {
      // 没装 SDK 不是错误：置空让提示行说明原因。
      devices = [];
      notice = { ok: false, text: String(e) };
    }
  }

  async function loadAvds() {
    if (!isTauri()) return;
    try {
      avds = await emulatorAvds();
      if (avd && !avds.includes(avd)) avd = null;
      if (!avd) avd = avds[0] ?? null;
      artifactCache.avds = avds;
    } catch (e) {
      avds = [];
      // 模拟器组件缺失不影响真机装机，只提示。
      notice = { ok: false, text: String(e) };
    }
  }

  function setVmAuto(on: boolean) {
    vmAuto = on;
    try {
      localStorage.setItem('ake:vmAuto', on ? '1' : '0');
    } catch {}
  }

  function setAvd(name: string) {
    avd = name;
    try {
      localStorage.setItem('ake:avd', name);
    } catch {}
  }

  /** 没有真机时按勾选启动虚拟机；返回可用的 serial。 */
  async function targetSerial(): Promise<string | null> {
    if (serial) return serial;
    if (!vmAuto || !avd) return null;
    booting = true;
    notice = { ok: true, text: `正在启动虚拟机 ${avd}…（首次启动 30–90s）` };
    try {
      const s = await bootEmulator(avd);
      serial = s;
      devices = await adbDevices();
      artifactCache.serial = s;
      artifactCache.devices = devices;
      return s;
    } catch (e) {
      notice = { ok: false, text: `虚拟机启动失败：${String(e)}` };
      return null;
    } finally {
      booting = false;
    }
  }

  async function install(a: Artifact) {
    notice = null;
    installing = a.path;
    try {
      const target = await targetSerial();
      if (!target) {
        notice = { ok: false, text: '没有可用设备：USB 连接手机，或勾选「装到虚拟机」' };
        return;
      }
      const res = await adbInstall(a.path, target);
      notice = {
        ok: res.ok,
        text: res.ok ? `已安装到 ${target}：${a.name}` : res.output || '安装失败',
      };
    } catch (e) {
      notice = { ok: false, text: String(e) };
    } finally {
      installing = null;
    }
  }

  async function copy(path: string) {
    try {
      await navigator.clipboard.writeText(path);
      notice = { ok: true, text: '路径已复制' };
    } catch (e) {
      notice = { ok: false, text: `复制失败：${String(e)}` };
    }
  }

  onMount(() => {
    try {
      vmAuto = localStorage.getItem('ake:vmAuto') === '1';
      avd = localStorage.getItem('ake:avd');
    } catch {}
    // 本会话已经探测过同一项目：切回来只显示缓存，探测交给「刷新」按钮。
    if (artifactCache.projectId === project.id) {
      if (!avd || (avds.length > 0 && !avds.includes(avd))) avd = avds[0] ?? null;
      return;
    }

    artifactCache.projectId = project.id;
    artifactCache.items = [];
    artifactCache.devices = null;
    artifactCache.serial = null;
    artifactCache.avds = [];
    items = [];
    devices = null;
    serial = null;
    avds = [];
    if (project.artifactDir) dir = project.artifactDir;
    refresh();
    refreshDevices();
    loadAvds();
  });

  const usable = $derived(devices?.filter((d) => d.state === 'device') ?? []);
  /// 能装的条件：有可用设备，或勾了虚拟机且选了 AVD。
  const canInstall = $derived(usable.length > 0 || (vmAuto && !!avd));
</script>

<section class="wrap">
  <header>
    <div class="title">
      <h2>产物</h2>
      <p class="dir mono" title={dir}>{dir || '默认产物目录（构建后解析）'}</p>
    </div>
    <div class="tools">
      <button onclick={refresh} disabled={loading}>{loading ? '刷新中…' : '刷新'}</button>
      <button onclick={() => dir && revealPath(dir)} disabled={!dir}>打开目录</button>
    </div>
  </header>

  <div class="device">
    {#if devices === null}
      <span class="dim">正在检测设备…</span>
    {:else if devices.length === 0}
      <span class="dim">未检测到设备</span>
      <span class="hint">USB 连接手机 → 打开「开发者选项 / USB 调试」→ 刷新</span>
    {:else}
      <span class="dim">装机目标</span>
      <select bind:value={serial} disabled={usable.length === 0}>
        {#each devices as d}
          <option value={d.serial} disabled={d.state !== 'device'}>
            {d.emulator ? '模拟器' : '设备'} · {d.model ?? d.serial} · {d.serial}
            {d.state === 'device' ? '' : `（${d.state}）`}
          </option>
        {/each}
      </select>
      {#if usable.length === 0}
        <span class="warn">设备未授权：在手机上点「允许调试」</span>
      {/if}
    {/if}
    {#if devicesAt > 0}
      <span class="hint">上次检测 {new Date(devicesAt).toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit' })}</span>
    {/if}
    <button class="ghost" onclick={refreshDevices}>刷新设备</button>
  </div>

  <div class="device">
    <label class="check">
      <input
        type="checkbox"
        checked={vmAuto}
        onchange={(e) => setVmAuto(e.currentTarget.checked)}
      />
      <span>装到虚拟机</span>
    </label>
    {#if avds.length > 0}
      <select bind:value={avd} onchange={() => setAvd(avd ?? '')}>
        {#each avds as name}
          <option value={name}>{name}</option>
        {/each}
      </select>
      <span class="hint">没在运行就自动启动并等到系统就绪（约 30–90s）；关掉 Ake 不影响模拟器</span>
    {:else}
      <span class="hint">
        未发现 AVD：先在 Android Studio 的 Device Manager 创建虚拟机
      </span>
      <button class="ghost" onclick={loadAvds}>重新检测</button>
    {/if}
  </div>

  {#if items.length === 0}
    <div class="empty">
      <p>还没有产物。</p>
      <p class="hint">构建一次 Windows 或 Android 目标，安装包会发布到这里。</p>
    </div>
  {:else}
    <table>
      <thead>
        <tr>
          <th>类型</th>
          <th>文件</th>
          <th>大小</th>
          <th>时间</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each items as a (a.path)}
          <tr class:fresh={recent.includes(a.path)}>
            <td><span class="kind" data-kind={a.kind}>{a.kind}</span></td>
            <td class="name mono" title={a.path}>
              {a.name}
              {#if recent.includes(a.path)}<em class="badge">本次</em>{/if}
            </td>
            <td class="num mono">{fmtSize(a.size)}</td>
            <td class="num mono">{fmtTime(a.modified)}</td>
            <td class="act">
              {#if a.kind === 'apk'}
                <button
                  class="primary"
                  onclick={() => install(a)}
                  disabled={installing !== null || booting || !canInstall}
                  title={canInstall
                    ? usable.length > 0
                      ? `adb install -r → ${serial ?? ''}`
                      : `启动 ${avd} 后 adb install -r`
                    : '没有设备：插手机，或勾选「装到虚拟机」'}
                >
                  {booting
                    ? '启动虚拟机…'
                    : installing === a.path
                      ? '安装中…'
                      : usable.length > 0
                        ? '装到手机'
                        : '装到虚拟机'}
                </button>
              {/if}
              <button onclick={() => revealPath(a.path)}>打开</button>
              <button onclick={() => copy(a.path)}>复制路径</button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}

  {#if notice}
    <div class="notice" class:ok={notice.ok} class:bad={!notice.ok}>
      <span>{notice.text}</span>
      <button class="x" onclick={() => (notice = null)} aria-label="关闭">×</button>
    </div>
  {/if}
</section>

<style>
  .wrap {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  h2 {
    margin: 0;
    font-size: 15px;
  }

  .dir {
    margin: 4px 0 0;
    font-size: 11px;
    color: var(--fg-mute);
    max-width: 60ch;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tools {
    display: flex;
    gap: 8px;
  }

  .tools button,
  .act button,
  .ghost {
    padding: 5px 12px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--card);
    font-size: 12px;
    color: var(--fg-dim);
  }

  .tools button:hover,
  .act button:hover,
  .ghost:hover {
    color: var(--fg);
    border-color: var(--border-strong);
  }

  .ghost {
    padding: 3px 10px;
    font-size: 11px;
  }

  .device {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--card);
    font-size: 12px;
  }

  .dim {
    color: var(--fg-mute);
  }

  .hint {
    color: var(--fg-mute);
    font-size: 11px;
    margin: 0;
  }

  .warn {
    color: var(--warn);
    font-size: 11px;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--fg-dim);
    cursor: pointer;
    user-select: none;
  }

  .check input {
    width: 14px;
    height: 14px;
    accent-color: var(--green);
  }

  select {
    max-width: 340px;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }

  th {
    text-align: left;
    font-weight: 500;
    font-size: 11px;
    color: var(--fg-mute);
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-soft);
  }

  td {
    padding: 10px 12px;
    border-bottom: 1px solid var(--border);
    font-size: 12px;
    vertical-align: middle;
  }

  tr:last-child td {
    border-bottom: 0;
  }

  tr.fresh td {
    background: color-mix(in srgb, var(--green) 5%, transparent);
  }

  .kind {
    display: inline-block;
    min-width: 42px;
    text-align: center;
    padding: 2px 8px;
    border-radius: 999px;
    border: 1px solid var(--border);
    font-family: var(--mono);
    font-size: 10px;
    color: var(--fg-dim);
  }

  .kind[data-kind='apk'],
  .kind[data-kind='aab'] {
    color: var(--green);
    border-color: color-mix(in srgb, var(--green) 45%, transparent);
  }

  .kind[data-kind='nsis'],
  .kind[data-kind='msi'] {
    color: var(--blue);
    border-color: color-mix(in srgb, var(--blue) 45%, transparent);
  }

  .name {
    max-width: 420px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .badge {
    margin-left: 8px;
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 10px;
    font-style: normal;
    color: var(--green);
    border: 1px solid color-mix(in srgb, var(--green) 40%, transparent);
  }

  .num {
    color: var(--fg-dim);
    white-space: nowrap;
  }

  .act {
    display: flex;
    gap: 6px;
    justify-content: flex-end;
  }

  .primary {
    color: var(--fg);
    border-color: color-mix(in srgb, var(--green) 55%, transparent);
    background: color-mix(in srgb, var(--green) 12%, transparent);
  }

  .primary:disabled {
    opacity: 0.45;
  }

  .empty {
    padding: 40px 0;
    text-align: center;
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius);
    color: var(--fg-dim);
    font-size: 13px;
  }

  .empty p {
    margin: 4px 0;
  }

  .notice {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 14px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    font-family: var(--mono);
    font-size: 11.5px;
    white-space: pre-wrap;
    color: var(--fg-dim);
  }

  .notice.ok {
    border-color: color-mix(in srgb, var(--green) 45%, transparent);
    color: var(--green);
  }

  .notice.bad {
    border-color: color-mix(in srgb, var(--danger) 45%, transparent);
    color: var(--danger);
  }

  .x {
    margin-left: auto;
    color: inherit;
    opacity: 0.7;
  }
</style>
