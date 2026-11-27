<script module lang="ts">
  // 体检很重（真跑 cargo/rustup/网络探测）：本会话只自动跑一次，
  // 之后再进来用「重新检测」按钮。
  export const doctorCache = $state({
    loaded: false,
    checks: [] as import('../lib/ipc').Check[],
    error: null as string | null,
  });
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import { doctor, type Check } from '../lib/ipc';
  import { isTauri } from '../lib/mock';

  const fallback: Check[] = [
    { key: 'cargo', title: 'Rust 工具链', ok: true, blocking: true, detail: 'cargo 1.97.0-nightly' },
    {
      key: 'rustup',
      title: 'rustup toolchain',
      ok: false,
      blocking: false,
      detail: '3 个 toolchain 的 cargo 不可用：stable, 1.92, 1.95.0',
      hint: 'rustup toolchain uninstall stable && rustup toolchain install stable',
    },
    { key: 'android-targets', title: 'Android Rust target', ok: true, blocking: true, detail: '4 个 target 已安装' },
    { key: 'msvc', title: 'MSVC 链接器', ok: true, blocking: true, detail: '14.44.35207' },
    { key: 'webview2', title: 'WebView2 运行时', ok: true, blocking: true, detail: '已安装' },
    { key: 'android-sdk', title: 'Android SDK', ok: true, blocking: true, detail: 'platforms 3 · build-tools 1' },
    { key: 'ndk', title: 'Android NDK', ok: true, blocking: true, detail: '29.0.14206865' },
    { key: 'java', title: 'JDK', ok: true, blocking: true, detail: '17.0.12' },
    { key: 'tauri-cli', title: '受管 tauri-cli', ok: true, blocking: true, detail: 'tauri-cli 2.12.6' },
    { key: 'crates', title: 'crates.io 连通性', ok: true, blocking: true, detail: '146.75.122.137:443 可连' },
  ];

  // 浏览器预览才用假数据；应用内必须是后端实测结果，否则体检就失去意义。
  let checks = $state<Check[]>(isTauri() ? doctorCache.checks : fallback);
  let loading = $state(false);
  let error = $state<string | null>(doctorCache.error);

  async function refresh() {
    if (!isTauri()) return;
    loading = true;
    error = null;
    try {
      checks = await doctor();
      doctorCache.checks = checks;
      doctorCache.error = null;
    } catch (e) {
      error = String(e);
      doctorCache.error = error;
    } finally {
      doctorCache.loaded = true;
      loading = false;
    }
  }

  onMount(() => {
    if (!doctorCache.loaded) refresh();
  });

  const failed = $derived(checks.filter((c) => !c.ok).length);
</script>

<header class="head">
  <div>
    <strong>{loading && checks.length === 0 ? '检测中…' : `${checks.length - failed} / ${checks.length} 项通过`}</strong>
    <span class="sub">体检项都带实测值，不写"看起来正常"</span>
  </div>
  <button onclick={refresh} disabled={loading || !isTauri()}>
    {isTauri() ? (loading ? '检测中…' : '重新检测') : '需在应用内运行'}
  </button>
</header>

{#if error}
  <p class="error mono">体检失败：{error}</p>
{/if}

<ul class="list">
  {#each checks as c (c.key)}
    <li class:bad={!c.ok}>
      <span class="mark">{c.ok ? '✓' : '!'}</span>
      <div class="body">
        <div class="line">
          <span class="title">{c.title}</span>
          <span class="detail mono">{c.detail}</span>
        </div>
        {#if c.hint}
          <div class="hint mono">修复：{c.hint}</div>
        {/if}
      </div>
    </li>
  {/each}
</ul>

<style>
  .error {
    margin: 0 0 12px;
    padding: 10px 14px;
    border: 1px solid color-mix(in srgb, var(--danger) 45%, transparent);
    border-radius: var(--radius-sm);
    color: var(--danger);
    font-size: 11.5px;
    white-space: pre-wrap;
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 14px;
  }

  strong {
    font-size: 14px;
  }

  .sub {
    display: block;
    margin-top: 3px;
    font-size: 11px;
    color: var(--fg-mute);
  }

  button {
    padding: 7px 14px;
    border: 1px solid var(--border);
    border-radius: 999px;
    font-size: 12px;
    color: var(--fg-dim);
  }

  button:disabled {
    opacity: 0.5;
  }

  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--card);
  }

  li {
    display: flex;
    gap: 12px;
    padding: 11px 16px;
    border-bottom: 1px solid var(--border);
  }

  li:last-child {
    border-bottom: none;
  }

  .mark {
    width: 18px;
    height: 18px;
    margin-top: 1px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    font-size: 11px;
    color: var(--green);
    border: 1px solid color-mix(in srgb, var(--green) 45%, transparent);
    flex: 0 0 auto;
  }

  li.bad .mark {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 45%, transparent);
  }

  .body {
    min-width: 0;
  }

  .line {
    display: flex;
    gap: 10px;
    align-items: baseline;
    flex-wrap: wrap;
  }

  .title {
    font-size: 13px;
  }

  .detail {
    font-size: 11px;
    color: var(--fg-mute);
  }

  .mono {
    font-family: var(--mono);
  }

  .hint {
    margin-top: 5px;
    font-size: 11px;
    color: var(--warn);
    word-break: break-all;
  }
</style>
