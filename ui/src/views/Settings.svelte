<script lang="ts">
  import { onMount } from 'svelte';
  import {
    appInfo,
    loadSettings,
    pickDirectory,
    revealPath,
    saveSettings,
    type AppInfo,
    type Settings,
  } from '../lib/ipc';
  import { isTauri } from '../lib/mock';

  let { onrefresh }: { onrefresh?: () => void } = $props();

  const preview: Settings = {
    proxyMode: 'system',
    proxy: '',
    cargoMirror: '',
    gradleMirror: 'https://mirrors.cloud.tencent.com/gradle',
    artifactDir: '',
    logKeep: 20,
  };

  let settings = $state<Settings>(preview);
  let info = $state<AppInfo | null>(null);
  let hydrated = $state(false);
  let saveState = $state<'idle' | 'saving' | 'saved' | 'error'>('idle');
  let saveError = $state('');
  let notice = $state('');
  let saveTimer: ReturnType<typeof setTimeout> | undefined;

  onMount(async () => {
    if (!isTauri()) {
      hydrated = true;
      return;
    }
    try {
      settings = await loadSettings();
      info = await appInfo();
    } catch (e) {
      saveState = 'error';
      saveError = String(e);
    } finally {
      hydrated = true;
    }
  });

  // 设置是全局的：改动立刻防抖落盘，没有「保存」按钮可忘按。
  $effect(() => {
    const snapshot = JSON.stringify(settings);
    if (!hydrated || !isTauri()) return;
    clearTimeout(saveTimer);
    saveState = 'saving';
    saveTimer = setTimeout(async () => {
      try {
        const saved = await saveSettings(JSON.parse(snapshot) as Settings);
        saveState = 'saved';
        saveError = '';
        // 后端会归一化（夹 logKeep、trim）；只有真变了才回写，避免自激循环。
        if (JSON.stringify(saved) !== snapshot) settings = saved;
      } catch (e) {
        saveState = 'error';
        saveError = String(e);
      }
    }, 600);
    return () => clearTimeout(saveTimer);
  });

  async function chooseArtifactDir() {
    const dir = await pickDirectory();
    if (dir) settings.artifactDir = dir;
  }

  async function openLogs() {
    if (!info) return;
    try {
      await revealPath(info.logDir);
    } catch (e) {
      saveError = String(e);
      saveState = 'error';
    }
  }

  function recheck() {
    notice = '已请求重新检测：结果会显示在「体检」「目标」页';
    onrefresh?.();
  }

  const proxyDisabled = $derived(settings.proxyMode !== 'custom');
</script>

<header class="head">
  <div>
    <strong>设置</strong>
    <span class="sub">跨项目生效，存于 <code>%LOCALAPPDATA%\Ake\settings.json</code></span>
  </div>
  <span class="state" class:err={saveState === 'error'}>
    {saveState === 'saving'
      ? '保存中…'
      : saveState === 'error'
        ? '保存失败'
        : saveState === 'saved'
          ? '已保存'
          : ''}
  </span>
</header>

{#if saveState === 'error' && saveError}
  <p class="error mono">{saveError}</p>
{/if}
{#if notice}
  <p class="notice">{notice}</p>
{/if}
{#if !isTauri()}
  <p class="notice">浏览器预览：设置不会落盘，真实值请在 Ake 应用内改。</p>
{/if}

<div class="grid">
  <section class="panel">
    <h2>网络</h2>

    <div class="field">
      <span>代理</span>
      <div class="chips" role="group" aria-label="代理模式">
        {#each [
          ['system', '跟随系统'],
          ['custom', '指定代理'],
          ['off', '不使用'],
        ] as const as [value, label]}
          <button
            class="chip"
            class:on={settings.proxyMode === value}
            aria-pressed={settings.proxyMode === value}
            onclick={() => (settings.proxyMode = value)}
          >
            {label}
          </button>
        {/each}
      </div>
      <em>
        构建时写进工作区 <code>.cargo/config.toml</code>。「不使用」会显式写空串，
        用来绕过系统里指向已停端口的那种坏代理。
      </em>
    </div>

    <label class="field">
      <span>代理地址</span>
      <input
        bind:value={settings.proxy}
        class="mono"
        disabled={proxyDisabled}
        placeholder="http://127.0.0.1:7897"
      />
    </label>

    <label class="field">
      <span>cargo 镜像</span>
      <input
        bind:value={settings.cargoMirror}
        class="mono"
        placeholder="留空 = crates.io 直连；例 https://rsproxy.cn/index/"
      />
      <em>稀疏索引地址，不用写 <code>sparse+</code>（Ake 会补）。改完对下一次构建生效。</em>
    </label>

    <label class="field">
      <span>Gradle 镜像</span>
      <input bind:value={settings.gradleMirror} class="mono" placeholder="留空 = services.gradle.org" />
      <em>只改 wrapper 的发行版下载地址；Maven 依赖另走 Ake 的 init.d 阿里云镜像。</em>
    </label>

    <button class="ghost" onclick={recheck}>重新检测环境</button>
  </section>

  <section class="panel">
    <h2>产物与日志</h2>

    <div class="field">
      <span>默认产物目录</span>
      <div class="row">
        <input
          bind:value={settings.artifactDir}
          class="mono"
          placeholder="留空 = 桌面\ake-out"
        />
        <button class="pick" onclick={chooseArtifactDir} disabled={!isTauri()}>选择…</button>
      </div>
      <em>项目自己填了产物目录时以项目为准。</em>
    </div>

    <label class="field">
      <span>日志保留</span>
      <input type="number" min="1" max="100" bind:value={settings.logKeep} />
      <em>每个项目保留最近 N 份构建日志，超出按时间删最旧的。</em>
    </label>

    <div class="field">
      <span>日志目录</span>
      <div class="row">
        <input value={info?.logDir ?? '（应用内可见）'} class="mono" readonly />
        <button class="pick" onclick={openLogs} disabled={!info}>打开</button>
      </div>
    </div>
  </section>

  <section class="panel wide">
    <h2>工具链与路径</h2>
    <dl class="facts">
      <dt>tauri-cli</dt>
      <dd class="mono">
        {info ? `v${info.tauriVersion} · ${info.tauriBundled ? '随安装包分发' : '受管下载副本'}` : '—'}
      </dd>
      <dt>实际路径</dt>
      <dd class="mono">{info?.tauriBin ?? '（应用内可见）'}</dd>
      <dt>数据根</dt>
      <dd class="mono">{info?.dataRoot ?? '（应用内可见）'}</dd>
      <dt>构建根</dt>
      <dd class="mono">{info?.buildRoot ?? '（应用内可见）'}</dd>
    </dl>
    <p class="hint">
      工具链版本随 Ake 发行版固定，不做运行期切换——换了 CLI 版本会让模板与
      <code>externalBin</code> 校验对不上。
    </p>
  </section>
</div>

<style>
  .head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 14px;
  }

  .head strong {
    display: block;
    font-size: 15px;
  }

  .sub {
    color: var(--fg-mute);
    font-size: 12px;
  }

  .state {
    font-size: 12px;
    color: var(--fg-mute);
  }

  .state.err {
    color: var(--danger);
  }

  .error {
    margin: 0 0 12px;
    padding: 8px 12px;
    border: 1px solid color-mix(in srgb, var(--danger) 45%, transparent);
    border-radius: var(--radius-sm);
    color: var(--danger);
    font-size: 12px;
  }

  .notice {
    margin: 0 0 12px;
    padding: 8px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    color: var(--fg-dim);
    font-size: 12px;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
    gap: 14px;
    align-items: start;
  }

  .panel {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--card);
    padding: 16px 18px;
  }

  .panel.wide {
    grid-column: 1 / -1;
  }

  h2 {
    margin: 0 0 12px;
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--fg-mute);
  }

  .hint {
    margin: 10px 0 0;
    font-size: 12px;
    color: var(--fg-mute);
  }

  .field {
    display: block;
    margin-bottom: 14px;
  }

  .field > span {
    display: block;
    margin-bottom: 5px;
    font-size: 12px;
    color: var(--fg-dim);
  }

  input {
    width: 100%;
    padding: 7px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-soft);
    color: var(--fg);
    font-size: 13px;
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .chip {
    padding: 6px 14px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--bg-soft);
    color: var(--fg-dim);
    font-size: 12px;
    transition:
      color 140ms var(--ease),
      border-color 140ms var(--ease),
      background 140ms var(--ease);
  }

  .chip.on {
    color: var(--fg);
    border-color: color-mix(in srgb, var(--green) 55%, transparent);
    background: color-mix(in srgb, var(--green) 12%, transparent);
  }

  input:focus {
    outline: none;
    border-color: color-mix(in srgb, var(--green) 55%, transparent);
  }

  input[readonly] {
    color: var(--fg-mute);
  }

  input:disabled {
    opacity: 0.5;
  }

  .mono {
    font-family: var(--mono);
    font-size: 12px;
  }

  em {
    display: block;
    margin-top: 5px;
    font-size: 11px;
    font-style: normal;
    color: var(--fg-mute);
  }

  .row {
    display: flex;
    gap: 8px;
  }

  .pick,
  .ghost {
    flex: none;
    padding: 7px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--card);
    color: var(--fg-dim);
    font-size: 12px;
    white-space: nowrap;
  }

  .ghost:disabled,
  .pick:disabled {
    opacity: 0.5;
  }

  .facts {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 6px 16px;
    margin: 0;
  }

  .facts dt {
    font-size: 12px;
    color: var(--fg-mute);
  }

  .facts dd {
    margin: 0;
    word-break: break-all;
  }
</style>
