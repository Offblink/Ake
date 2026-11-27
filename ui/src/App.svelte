<script lang="ts">
  import './app.css';
  import Config from './views/Config.svelte';
  import Targets from './views/Targets.svelte';
  import Artifacts from './views/Artifacts.svelte';
  import Doctor from './views/Doctor.svelte';
  import History from './views/History.svelte';
  import Settings from './views/Settings.svelte';
  import Console from './components/Console.svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { applyMode, getMode, watchSystem, type ThemeMode } from './lib/theme';
  import { mockProjects, isTauri } from './lib/mock';
  import {
    build as runBuild,
    buildGates,
    cancel as cancelBuild,
    createProject,
    deleteProject,
    listProjects,
    pickDirectory,
    saveProject,
    type Gates,
    type Project,
    type Target,
  } from './lib/ipc';

  type View = 'config' | 'targets' | 'artifacts' | 'history' | 'doctor' | 'settings';

  let mode = $state<ThemeMode>(getMode());
  let view = $state<View>('config');
  // 应用内只显示真实项目；浏览器预览保留 mock 方便调样式。
  let projects = $state<Project[]>(isTauri() ? [] : mockProjects);
  let current = $state<Project | null>(isTauri() ? null : (mockProjects[0] ?? null));
  let drawerOpen = $state(false);
  let building = $state(false);
  let target = $state<Target>('windows');
  let stage = $state('');
  let logs = $state<string[]>([]);
  /// 本次会话刚打出的产物（产物页用来标「本次」并置顶提示）。
  let recentArtifacts = $state<string[]>([]);
  /// 一次体检拆出的两套门禁；目标页显示就绪状态，构建前据此拦截。
  let gates = $state<Gates | null>(null);
  let gatesLoading = $state(false);
  let pendingDelete = $state<string | null>(null);
  let deleteTimer: ReturnType<typeof setTimeout> | undefined;
  let saveState = $state<'idle' | 'saving' | 'saved' | 'error'>('idle');
  let saveError = $state('');
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  /// 初次加载完成前的 $state 变化不该触发保存。
  let hydrated = $state(false);

  let stopWatch = watchSystem(() => mode, () => applyMode('system', true));

  if (isTauri()) {
    listProjects()
      .then((list) => {
        projects = list;
        current = list[0] ?? null;
        hydrated = true;
      })
      .catch((e) => push(`读取项目失败：${String(e)}`));
    loadGates();
    registerDrop();
  }

  // 配置改动自动落盘（600ms 防抖）。项目对象是深层 $state，stringify 会触达所有字段。
  $effect(() => {
    if (!hydrated || !current || !isTauri()) return;
    const snapshot = JSON.stringify(current);
    if (!snapshot) return;
    clearTimeout(saveTimer);
    saveState = 'saving';
    saveTimer = setTimeout(async () => {
      try {
        await saveProject(JSON.parse(snapshot) as Project);
        saveState = 'saved';
        saveError = '';
      } catch (e) {
        saveState = 'error';
        saveError = String(e);
      }
    }, 600);
    return () => clearTimeout(saveTimer);
  });

  async function loadGates() {
    if (!isTauri()) return;
    gatesLoading = true;
    try {
      gates = await buildGates();
    } catch (e) {
      push(`门禁检测失败：${String(e)}`);
    } finally {
      gatesLoading = false;
    }
  }

  function setMode(next: ThemeMode) {
    mode = next;
    applyMode(next);
    stopWatch();
    stopWatch = watchSystem(() => mode, () => applyMode('system', true));
  }

  function select(p: Project) {
    current = p;
    view = 'config';
  }

  function push(line: string) {
    logs = [...logs, line].slice(-5000);
  }

  function showError(line: string) {
    push(line);
    drawerOpen = true;
  }

  async function addProject(dir: string) {
    if (!isTauri()) {
      showError('浏览器预览：新建项目需要 Ake 后端');
      return;
    }
    try {
      const p = await createProject(dir);
      projects = [...projects.filter((x) => x.id !== p.id), p].sort((a, b) =>
        a.name.localeCompare(b.name),
      );
      current = p;
      view = 'config';
      push(`已新建项目：${p.name}（${p.identifier}）`);
    } catch (e) {
      showError(`新建失败：${String(e)}`);
    }
  }

  async function pickAndAdd() {
    if (!isTauri()) return;
    try {
      const dir = await pickDirectory();
      if (dir) await addProject(dir);
    } catch (e) {
      showError(`选择目录失败：${String(e)}`);
    }
  }

  /// 一次点击先「确认」，3 秒内再点才真删——避免误删整份配置目录。
  async function removeProject(p: Project) {
    if (pendingDelete !== p.id) {
      pendingDelete = p.id;
      clearTimeout(deleteTimer);
      deleteTimer = setTimeout(() => (pendingDelete = null), 3000);
      return;
    }
    pendingDelete = null;
    if (!isTauri()) return;
    try {
      await deleteProject(p.id);
      projects = projects.filter((x) => x.id !== p.id);
      if (current?.id === p.id) current = projects[0] ?? null;
    } catch (e) {
      showError(`删除失败：${String(e)}`);
    }
  }

  /// 拖目录进窗口即新建。Tauri 的原生拖放事件才带真实路径。
  function registerDrop() {
    import('@tauri-apps/api/webview')
      .then(({ getCurrentWebview }) => {
        getCurrentWebview()
          .onDragDropEvent((ev) => {
            if (ev.payload.type === 'drop' && ev.payload.paths.length > 0) {
              addProject(ev.payload.paths[0]);
            }
          })
          .catch(() => {});
      })
      .catch(() => {});
  }

  async function startBuild(which: Target) {
    target = which;
    view = 'targets';
    drawerOpen = true;
    stage = '校验项目';
    logs = [];
    if (!current) return;
    building = true;

    if (!isTauri()) {
      push('浏览器预览：这里应调用 Tauri 后端');
      push('真实构建请在 Ake 应用内点「构建」');
      building = false;
      return;
    }

    // 门禁走缓存的体检结果（进应用时算一次）；目标页可「重新检测」刷新。
    const blocking = (gates?.[which] ?? []).filter((c) => !c.ok && c.blocking);
    if (blocking.length > 0) {
      stage = '门禁未通过';
      push(`门禁未通过（${blocking.length} 项），构建已中止：`);
      for (const c of blocking) {
        push(`· ${c.title}：${c.detail}${c.hint ? ` → ${c.hint}` : ''}`);
      }
      push('修好后到「目标」页点「重新检测」再构建');
      building = false;
      return;
    }

    try {
      const summary = await runBuild(current, which, (e) => {
        if (e.kind === 'stage') stage = e.name;
        else if (e.kind === 'line') push(e.text);
      });
      push(`完成：退出码 ${summary.code}`);
      if (summary.log) push(`日志：${summary.log}`);
      for (const a of summary.copied) push(`已复制：${a}`);
      if (summary.copied.length > 0) {
        recentArtifacts = summary.copied;
        view = 'artifacts';
      }
    } catch (err) {
      push(`失败：${String(err)}`);
    } finally {
      building = false;
    }
  }

  async function doCancel() {
    await cancelBuild();
    push('已请求取消（终止整棵进程树）');
  }

  /// 无边框窗口的缩放方向（与 @tauri-apps/api 的 ResizeDirection 同构）。
  type RzDir =
    | 'East'
    | 'North'
    | 'NorthEast'
    | 'NorthWest'
    | 'South'
    | 'SouthEast'
    | 'SouthWest'
    | 'West';

  const projectViews: View[] = ['config', 'targets', 'artifacts', 'history', 'doctor'];

  /// 快捷键目标在输入框里时不劫持按键。
  function typing(e: KeyboardEvent): boolean {
    const el = e.target as HTMLElement | null;
    const tag = el?.tagName;
    return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || !!el?.isContentEditable;
  }

  function onKey(e: KeyboardEvent) {
    if (typing(e)) return;
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    if (mod && k === 'b') {
      e.preventDefault();
      if (!building && current) startBuild(target);
      return;
    }
    if (mod && k === 'l') {
      e.preventDefault();
      logs = [];
      return;
    }
    if (e.key === 'Escape') {
      if (drawerOpen) {
        e.preventDefault();
        drawerOpen = false;
      }
      return;
    }
    if (mod && /^[1-5]$/.test(e.key)) {
      if (!current) return;
      e.preventDefault();
      view = projectViews[Number(e.key) - 1];
    }
  }

  async function winAction(which: 'min' | 'max' | 'close') {
    if (!isTauri()) return;
    const w = getCurrentWindow();
    if (which === 'min') await w.minimize();
    else if (which === 'max') await w.toggleMaximize();
    else await w.close();
  }

  async function startResize(e: MouseEvent, dir: RzDir) {
    e.preventDefault();
    if (!isTauri()) return;
    await getCurrentWindow().startResizeDragging(dir);
  }

  const modeLabel: Record<ThemeMode, string> = {
    system: '跟随系统',
    dark: '深色',
    light: '浅色',
  };
</script>

<svelte:window onkeydown={onKey} />

<div class="app">
  <header class="titlebar" data-tauri-drag-region>
    <img class="logo sm" src="/ake-icon.png" alt="" data-tauri-drag-region />
    <span class="tname" data-tauri-drag-region>Ake</span>
    <div class="winbtns">
      <button class="winbtn" title="最小化" onclick={() => winAction('min')} aria-label="最小化">
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M1 5h8" stroke="currentColor" stroke-width="1.2" /></svg>
      </button>
      <button class="winbtn" title="最大化/还原" onclick={() => winAction('max')} aria-label="最大化">
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><rect x="1.6" y="1.6" width="6.8" height="6.8" fill="none" stroke="currentColor" stroke-width="1.2" /></svg>
      </button>
      <button class="winbtn close" title="关闭" onclick={() => winAction('close')} aria-label="关闭">
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M1.8 1.8l6.4 6.4M8.2 1.8L1.8 8.2" stroke="currentColor" stroke-width="1.2" /></svg>
      </button>
    </div>
  </header>

<div class="shell">
  <aside class="rail">
    <nav class="projects">
      {#each projects as p (p.id)}
        <div class="card" class:sel={p.id === current?.id}>
          <button class="pick" onclick={() => select(p)}>
            <span class="dot"></span>
            <span class="meta">
              <span class="name">{p.name}</span>
              <span class="id">{p.identifier}</span>
            </span>
          </button>
          <button
            class="kill"
            class:armed={pendingDelete === p.id}
            title={pendingDelete === p.id ? '再点一次确认删除' : '删除项目'}
            onclick={() => removeProject(p)}
          >
            {pendingDelete === p.id ? '确认' : '×'}
          </button>
        </div>
      {/each}

      <button class="card drop" onclick={pickAndAdd} title="选择一个含 index.html 的前端目录">
        <span class="plus">＋</span>
        <span class="meta">拖目录进来 / 点击选择</span>
      </button>
    </nav>

    <div class="rail-foot">
      {#if !isTauri()}
        <span class="tag warn">浏览器预览 · 后端未连接</span>
      {/if}
    </div>
  </aside>

  <main class="main">
    <header class="topbar">
      <div class="title">
        <h1>{current?.name ?? '没有项目'}</h1>
        <span class="sub">
          {current
            ? `${current.identifier} · v${current.version}`
            : '拖一个前端目录进来，或点侧栏「＋」选择目录'}
        </span>
      </div>

      <div class="actions">
        {#if isTauri() && current}
          <span class="save" class:err={saveState === 'error'} title={saveError}>
            {saveState === 'saving'
              ? '保存中…'
              : saveState === 'error'
                ? '保存失败'
                : saveState === 'saved'
                  ? '已保存'
                  : ''}
          </span>
        {/if}
        <div class="theme" role="group" aria-label="主题">
          {#each ['system', 'dark', 'light'] as const as m}
            <button
              class:active={mode === m}
              aria-pressed={mode === m}
              title={modeLabel[m]}
              onclick={() => setMode(m)}
            >
              {m === 'system' ? '自动' : m === 'dark' ? '深色' : '浅色'}
            </button>
          {/each}
        </div>
        <button class="primary" onclick={() => startBuild(target)} disabled={building || !current}>
          {building ? '构建中…' : '▶ 构建'}
        </button>
      </div>
    </header>

    <nav class="tabs">
      {#if current}
        <button class:active={view === 'config'} onclick={() => (view = 'config')}>配置</button>
        <button class:active={view === 'targets'} onclick={() => (view = 'targets')}>目标</button>
        <button class:active={view === 'artifacts'} onclick={() => (view = 'artifacts')}>产物</button>
        <button class:active={view === 'history'} onclick={() => (view = 'history')}>历史</button>
        <button class:active={view === 'doctor'} onclick={() => (view = 'doctor')}>体检</button>
      {/if}
      <button class:active={view === 'settings'} onclick={() => (view = 'settings')}>设置</button>
    </nav>

    <section class="content" class:with-drawer={drawerOpen}>
      {#if view === 'settings'}
        <Settings onrefresh={loadGates} />
      {:else if !current}
        <div class="blank">
          <p>还没有项目。</p>
          <p class="hint">把一个已构建好的前端目录（含 <code>index.html</code>）拖进窗口，或点侧栏「＋」。</p>
          <button onclick={pickAndAdd}>选择前端目录…</button>
        </div>
      {:else}
        {#key current.id}
          {#if view === 'config'}
            <Config project={current} />
          {:else if view === 'targets'}
            <Targets project={current} {gates} {gatesLoading} onbuild={startBuild} onrefresh={loadGates} />
          {:else if view === 'artifacts'}
            <Artifacts project={current} recent={recentArtifacts} />
          {:else if view === 'history'}
            <History project={current} onbuild={startBuild} />
          {:else}
            <Doctor />
          {/if}
        {/key}
      {/if}
    </section>

    <Console
      bind:open={drawerOpen}
      building={building}
      {stage}
      {target}
      {logs}
      oncancel={doCancel}
    />
  </main>
</div>

  {#if isTauri()}
    <div class="rz n" role="presentation" aria-hidden="true" onmousedown={(e) => startResize(e, 'North')}></div>
    <div class="rz s" role="presentation" aria-hidden="true" onmousedown={(e) => startResize(e, 'South')}></div>
    <div class="rz w" role="presentation" aria-hidden="true" onmousedown={(e) => startResize(e, 'West')}></div>
    <div class="rz e" role="presentation" aria-hidden="true" onmousedown={(e) => startResize(e, 'East')}></div>
    <div class="rz nw" role="presentation" aria-hidden="true" onmousedown={(e) => startResize(e, 'NorthWest')}></div>
    <div class="rz ne" role="presentation" aria-hidden="true" onmousedown={(e) => startResize(e, 'NorthEast')}></div>
    <div class="rz sw" role="presentation" aria-hidden="true" onmousedown={(e) => startResize(e, 'SouthWest')}></div>
    <div class="rz se" role="presentation" aria-hidden="true" onmousedown={(e) => startResize(e, 'SouthEast')}></div>
  {/if}
</div>

<style>
  .shell {
    display: grid;
    grid-template-columns: 240px 1fr;
    min-height: 0;
    /* 显式行高 + overflow：隐式行是 auto，内容高时会把整页撑高，把底部控制台顶出视口 */
    grid-template-rows: 100%;
    height: 100%;
    overflow: hidden;
  }

  .rail {
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border);
    background: var(--bg-soft);
  }

  /* 标题栏已经有品牌，侧栏不再重复 */
  .logo {
    width: 26px;
    height: 26px;
    border-radius: 8px;
    background: var(--grad);
  }

  .projects {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 12px 10px;
    overflow-y: auto;
  }

  .card {
    display: flex;
    gap: 6px;
    align-items: center;
    padding: 6px 8px 6px 10px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    text-align: left;
    transition: border-color 140ms var(--ease), background 140ms var(--ease);
  }

  .pick {
    display: flex;
    flex: 1;
    gap: 10px;
    align-items: center;
    min-width: 0;
    padding: 4px 0;
    background: none;
    border: 0;
    color: inherit;
    text-align: left;
  }

  .kill {
    flex: 0 0 auto;
    width: 22px;
    height: 22px;
    padding: 0;
    border-radius: 999px;
    border: 1px solid transparent;
    color: var(--fg-mute);
    font-size: 13px;
    opacity: 0;
    transition: opacity 140ms var(--ease);
  }

  .card:hover .kill,
  .kill:focus-visible {
    opacity: 1;
  }

  .kill:hover {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 40%, transparent);
  }

  .kill.armed {
    width: auto;
    padding: 0 8px;
    font-size: 11px;
    opacity: 1;
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 45%, transparent);
  }

  .save {
    min-width: 52px;
    text-align: right;
    font-size: 11px;
    color: var(--fg-mute);
  }

  .save.err {
    color: var(--danger);
  }

  .blank {
    margin: auto;
    padding: 60px 20px;
    text-align: center;
    color: var(--fg-dim);
  }

  .blank p {
    margin: 6px 0;
  }

  .blank code {
    font-family: var(--mono);
    font-size: 12px;
  }

  .blank button {
    margin-top: 14px;
    padding: 8px 16px;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--green) 45%, transparent);
    color: var(--fg);
    background: color-mix(in srgb, var(--green) 10%, transparent);
  }

  .card:hover {
    background: var(--card);
    border-color: var(--border);
  }

  .card.sel {
    background: var(--card);
    border-color: var(--border-strong);
  }

  .card.drop {
    justify-content: center;
    border: 1px dashed var(--border-strong);
    color: var(--fg-mute);
    font-size: 12px;
  }

  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--green);
    flex: 0 0 auto;
  }

  .meta {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .name {
    font-size: 13px;
  }

  .id {
    font-family: var(--mono);
    font-size: 10px;
    color: var(--fg-mute);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .rail-foot {
    margin-top: auto;
    padding: 10px 12px 14px;
    background: var(--bg-soft);
    border-top: 1px solid var(--border);
  }

  .tag.warn {
    font-size: 10px;
    color: var(--warn);
    border: 1px solid color-mix(in srgb, var(--warn) 40%, transparent);
    border-radius: 999px;
    padding: 3px 8px;
  }

  .main {
    /* grid 而不是 flex：1fr 行会真正把剩余高度给内容区，flex 下控制台会被内容挤出视口 */
    display: grid;
    grid-template-rows: auto auto minmax(0, 1fr) auto;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 14px 20px;
    border-bottom: 1px solid var(--border);
  }

  .title {
    min-width: 0;
  }

  h1 {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .sub {
    display: block;
    font-family: var(--mono);
    font-size: 11px;
    color: var(--fg-mute);
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  /* 窄窗口（最小 960 宽）只压缩标题；操作区不许收缩，否则「构建」会被挤成竖排 */
  .actions {
    display: flex;
    gap: 10px;
    align-items: center;
    flex: none;
    white-space: nowrap;
  }

  .theme {
    display: flex;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--card);
  }

  .theme button {
    padding: 4px 10px;
    border-radius: 999px;
    font-size: 11px;
    color: var(--fg-dim);
  }

  .theme button.active {
    background: color-mix(in srgb, var(--green) 18%, transparent);
    color: var(--fg);
  }

  .primary {
    padding: 8px 16px;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--green) 55%, transparent);
    color: var(--fg);
    font-size: 13px;
    background: color-mix(in srgb, var(--green) 12%, transparent);
  }

  .primary:disabled {
    opacity: 0.6;
  }

  .tabs {
    display: flex;
    gap: 4px;
    padding: 10px 20px 0;
    border-bottom: 1px solid var(--border);
  }

  .tabs button {
    padding: 8px 14px;
    font-size: 13px;
    color: var(--fg-dim);
    border-bottom: 2px solid transparent;
  }

  .tabs button.active {
    color: var(--fg);
    border-bottom-color: var(--green);
  }

  .content {
    flex: 1;
    /* flex 子项默认 min-height:auto，不给 0 的话内容会把底部的控制台顶出视口 */
    min-height: 0;
    overflow-y: auto;
    padding: 20px;
  }

  .content.with-drawer {
    padding-bottom: 270px;
  }

  /* ---------- 无边框窗口：自绘标题栏与缩放把手 ---------- */
  .app {
    position: relative;
    display: grid;
    grid-template-rows: 40px minmax(0, 1fr);
    height: 100%;
    overflow: hidden;
  }

  .titlebar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-left: 14px;
    background: var(--bg-soft);
    border-bottom: 1px solid var(--border);
    user-select: none;
  }

  /* 标题栏用真实应用图标（ui/public/ake-icon.png，由 src-tauri/icons 缩出），
     不再画纯色渐变块；透明圆角直接透出标题栏底色。 */
  .titlebar .logo.sm {
    width: 15px;
    height: 15px;
    flex: none;
    display: block;
    border-radius: 4px;
    background: none;
    opacity: 1;
  }

  .tname {
    font-size: 12px;
    letter-spacing: 0.02em;
    color: var(--fg-dim);
  }

  .winbtns {
    margin-left: auto;
    display: flex;
    height: 100%;
  }

  .winbtn {
    display: grid;
    place-items: center;
    width: 46px;
    height: 100%;
    color: var(--fg-dim);
    transition: background 120ms var(--ease), color 120ms var(--ease);
  }

  .winbtn:hover {
    background: color-mix(in srgb, var(--fg) 8%, transparent);
    color: var(--fg);
  }

  .winbtn.close:hover {
    background: #e81123;
    color: #fff;
  }

  /* 边缘/角落的隐形拖拽区：decorations:false 后系统不再给缩放 */
  .rz {
    position: absolute;
    z-index: 30;
  }

  .rz.n {
    top: 0;
    left: 10px;
    right: 10px;
    height: 4px;
    cursor: ns-resize;
  }

  .rz.s {
    bottom: 0;
    left: 10px;
    right: 10px;
    height: 4px;
    cursor: ns-resize;
  }

  .rz.w {
    left: 0;
    top: 10px;
    bottom: 10px;
    width: 4px;
    cursor: ew-resize;
  }

  .rz.e {
    right: 0;
    top: 10px;
    bottom: 10px;
    width: 4px;
    cursor: ew-resize;
  }

  .rz.nw,
  .rz.ne,
  .rz.sw,
  .rz.se {
    width: 10px;
    height: 10px;
  }

  .rz.nw {
    top: 0;
    left: 0;
    cursor: nwse-resize;
  }

  .rz.ne {
    top: 0;
    right: 0;
    cursor: nesw-resize;
  }

  .rz.sw {
    bottom: 0;
    left: 0;
    cursor: nesw-resize;
  }

  .rz.se {
    bottom: 0;
    right: 0;
    cursor: nwse-resize;
  }
</style>
