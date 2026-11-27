<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { deleteBuild, listBuilds, revealPath, type BuildRecord, type Project } from '../lib/ipc';
  import { isTauri } from '../lib/mock';

  let { project, onbuild }: { project: Project; onbuild: (t: 'windows' | 'android') => void } = $props();

  let rows = $state<BuildRecord[]>([]);
  let loading = $state(false);
  let error = $state('');
  let openErr = $state('');

  // 一次点击先「确认」，3 秒内再点才真删——和删除项目同一套交互。
  let pendingDelete = $state<string | null>(null);
  let deleteTimer: ReturnType<typeof setTimeout> | undefined;
  const rowKey = (r: BuildRecord) => `${r.target}-${r.started}`;

  onDestroy(() => clearTimeout(deleteTimer));

  // 读日志目录很便宜，切页时重读一次即可（不缓存，避免看到过期历史）。
  async function load() {
    if (!isTauri()) return;
    loading = true;
    error = '';
    try {
      rows = await listBuilds(project);
    } catch (e) {
      error = String(e);
    } finally {
      loading = false;
    }
  }

  onMount(load);

  const fmtTime = (sec: number) =>
    new Date(sec * 1000).toLocaleString('zh-CN', {
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });

  const fmtElapsed = (ms: number) => (ms >= 1000 ? `${(ms / 1000).toFixed(1)}s` : `${ms}ms`);

  async function open(path: string | null | undefined) {
    if (!path) return;
    openErr = '';
    try {
      await revealPath(path);
    } catch (e) {
      openErr = String(e);
    }
  }

  async function remove(r: BuildRecord) {
    const key = rowKey(r);
    if (pendingDelete !== key) {
      pendingDelete = key;
      clearTimeout(deleteTimer);
      deleteTimer = setTimeout(() => (pendingDelete = null), 3000);
      return;
    }
    pendingDelete = null;
    clearTimeout(deleteTimer);
    if (!isTauri()) return;
    error = '';
    try {
      await deleteBuild(project, r.target, r.started);
      rows = rows.filter((x) => rowKey(x) !== key);
    } catch (e) {
      error = `删除失败：${String(e)}`;
    }
  }
</script>

<header class="head">
  <div>
    <strong>构建历史</strong>
    <span class="sub">每次构建一条记录；日志与记录同前缀，删记录会连日志一起删</span>
  </div>
  <button class="ghost" onclick={load} disabled={loading}>
    {loading ? '读取中…' : '刷新'}
  </button>
</header>

{#if error}
  <p class="error mono">{error}</p>
{/if}
{#if openErr}
  <p class="error mono">{openErr}</p>
{/if}

{#if rows.length === 0 && !loading}
  <div class="blank">
    <p>还没有构建记录</p>
    <p class="hint">跑一次构建就会出现在这里，失败的也在。</p>
    <div class="row">
      <button onclick={() => onbuild('windows')}>构建 Windows</button>
      <button onclick={() => onbuild('android')}>构建 Android</button>
    </div>
  </div>
{:else}
  <ul class="list">
    {#each rows as r (r.target + '-' + r.started)}
      <li class:bad={r.code !== 0}>
        <span class="mark" title={r.code === 0 ? '成功' : '失败'}>
          {r.code === 0 ? '✓' : '!'}
        </span>

        <div class="body">
          <div class="line">
            <span class="target mono">{r.target}</span>
            <span class="time mono">{fmtTime(r.started)}</span>
            <span class="elapsed mono">{fmtElapsed(r.elapsedMs)}</span>
            {#if r.code === 0}
              <span class="state ok">退出码 0</span>
            {:else}
              <span class="state fail">{r.code < 0 ? '未完成（无退出码）' : `退出码 ${r.code}`}</span>
            {/if}
          </div>
          <div class="line dim mono">
            {r.copied.length > 0 ? `已复制 ${r.copied.length} 个产物` : `产物 ${r.artifacts.length} 个（未复制）`}
            {#if r.dir}· {r.dir}{/if}
          </div>
        </div>

        <div class="acts">
          {#if r.log}
            <button class="mini" onclick={() => open(r.log)}>日志</button>
          {/if}
          {#if r.dir}
            <button class="mini" onclick={() => open(r.dir)}>构建目录</button>
          {/if}
          <button
            class="mini kill"
            class:armed={pendingDelete === rowKey(r)}
            title={pendingDelete === rowKey(r)
              ? '再点一次确认删除（记录与日志一起删）'
              : '删除这条历史'}
            onclick={() => remove(r)}
          >
            {pendingDelete === rowKey(r) ? '确认' : '×'}
          </button>
        </div>
      </li>
    {/each}
  </ul>
{/if}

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

  .ghost {
    flex: none;
    padding: 6px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--card);
    color: var(--fg-dim);
    font-size: 12px;
  }

  .ghost:disabled {
    opacity: 0.5;
  }

  .error {
    margin: 0 0 12px;
    padding: 8px 12px;
    border: 1px solid color-mix(in srgb, var(--danger) 45%, transparent);
    border-radius: var(--radius-sm);
    color: var(--danger);
    font-size: 12px;
  }

  .blank {
    padding: 40px 20px;
    border: 1px dashed var(--border);
    border-radius: var(--radius);
    text-align: center;
    color: var(--fg-dim);
  }

  .blank p {
    margin: 0 0 8px;
  }

  .hint {
    color: var(--fg-mute);
    font-size: 12px;
  }

  .row {
    display: flex;
    gap: 8px;
    justify-content: center;
    margin-top: 12px;
  }

  .row button {
    padding: 7px 14px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--card);
    color: var(--fg-dim);
    font-size: 12px;
  }

  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .list li {
    display: flex;
    gap: 12px;
    align-items: center;
    padding: 10px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--card);
  }

  .list li.bad {
    border-color: color-mix(in srgb, var(--danger) 30%, var(--border));
  }

  .mark {
    flex: none;
    width: 18px;
    text-align: center;
    color: var(--green);
    font-weight: 600;
  }

  .bad .mark {
    color: var(--danger);
  }

  .body {
    flex: 1;
    min-width: 0;
  }

  .line {
    display: flex;
    gap: 10px;
    align-items: baseline;
    flex-wrap: wrap;
  }

  .target {
    font-size: 12px;
    padding: 1px 7px;
    border-radius: 999px;
    border: 1px solid var(--border);
    color: var(--fg-dim);
  }

  .time {
    font-size: 12px;
  }

  .elapsed {
    font-size: 11px;
    color: var(--fg-mute);
  }

  .state {
    font-size: 11px;
    color: var(--fg-mute);
  }

  .state.ok {
    color: var(--green);
  }

  .state.fail {
    color: var(--danger);
  }

  .dim {
    margin-top: 3px;
    font-size: 11px;
    color: var(--fg-mute);
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .acts {
    flex: none;
    display: flex;
    gap: 6px;
  }

  .mini {
    padding: 4px 10px;
    border: 1px solid var(--border);
    border-radius: 999px;
    color: var(--fg-dim);
    font-size: 11px;
  }

  .mini:hover {
    border-color: var(--border-strong);
    color: var(--fg);
  }

  .kill {
    min-width: 26px;
    padding: 4px 8px;
    border-color: transparent;
    color: var(--fg-mute);
  }

  .kill:hover {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 40%, transparent);
  }

  .kill.armed {
    padding: 4px 10px;
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 45%, transparent);
    background: color-mix(in srgb, var(--danger) 10%, transparent);
  }

  .mono {
    font-family: var(--mono);
  }
</style>
