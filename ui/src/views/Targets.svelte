<script lang="ts">
  import type { Check, Gates, Project } from '../lib/ipc';

  let {
    project,
    gates = null,
    gatesLoading = false,
    onbuild,
    onrefresh,
  }: {
    project: Project;
    gates?: Gates | null;
    gatesLoading?: boolean;
    onbuild: (t: 'windows' | 'android') => void;
    onrefresh: () => void;
  } = $props();

  const targets = $derived([
    { key: 'windows' as const, title: 'Windows', detail: '安装包（格式见下）' },
    {
      key: 'android' as const,
      title: 'Android',
      detail: project.targets.android.output === 'aab' ? 'AAB' : 'APK',
    },
  ]);

  const checksFor = (key: 'windows' | 'android'): Check[] | null => gates?.[key] ?? null;
  const blocking = (cs: Check[] | null): Check[] => (cs ?? []).filter((c) => !c.ok && c.blocking);
  const passed = (cs: Check[] | null): number => (cs ?? []).filter((c) => c.ok).length;
</script>

<div class="head">
  <p class="hint">
    {#if gates}
      门禁来自本会话体检结果；环境改过之后点「重新检测」
    {:else if gatesLoading}
      正在检测环境…
    {:else}
      还没有检测结果
    {/if}
  </p>
  <button class="refresh" onclick={onrefresh} disabled={gatesLoading}>
    {gatesLoading ? '检测中…' : '重新检测'}
  </button>
</div>

<section class="cards">
  {#each targets as t (t.key)}
    {@const cs = checksFor(t.key)}
    {@const bad = blocking(cs)}
    <article class="target" class:ready={cs !== null && bad.length === 0}>
      <header>
        <h3>{t.title}</h3>
        <span class="state">{cs === null ? '检测中…' : bad.length === 0 ? '就绪' : '缺依赖'}</span>
      </header>
      <p class="detail">{t.detail}</p>
      {#if cs}
        <p class="note mono">{passed(cs)}/{cs.length} 项通过</p>
      {/if}

      {#if bad.length > 0}
        <ul class="miss">
          {#each bad as c (c.key)}
            <li>
              <strong>{c.title}</strong>
              <span>{c.detail}</span>
              {#if c.hint}<em class="fix">{c.hint}</em>{/if}
            </li>
          {/each}
        </ul>
      {/if}

      {#if t.key === 'windows'}
        <div class="abis">
          {#each ['nsis', 'msi'] as fmt}
            <button
              class="abi"
              class:on={project.targets.windows.bundles.includes(fmt)}
              onclick={() => {
                const cur = project.targets.windows.bundles;
                project.targets.windows.bundles = cur.includes(fmt)
                  ? cur.filter((x) => x !== fmt)
                  : [...cur, fmt];
              }}
            >
              {fmt}
            </button>
          {/each}
          <span class="hint">msi 由 WiX 生成，大约比 nsis 慢一个数量级</span>
        </div>
      {/if}

      {#if t.key === 'android'}
        <div class="abis">
          {#each ['aarch64', 'armv7', 'x86_64'] as abi}
            <button
              class="abi"
              class:on={project.targets.android.abis.includes(abi)}
              onclick={() => {
                const cur = project.targets.android.abis;
                project.targets.android.abis = cur.includes(abi)
                  ? cur.filter((x) => x !== abi)
                  : [...cur, abi];
              }}
            >
              {abi}
            </button>
          {/each}
          <span class="hint">每多一个 ABI，编译与链接时间各多一遍</span>
        </div>
      {/if}

      <button
        class="build"
        onclick={() => onbuild(t.key)}
        disabled={cs === null || bad.length > 0}
        title={bad.length > 0 ? '先修好上面的缺依赖项' : ''}
      >
        构建 {t.title}
      </button>
    </article>
  {/each}

  <article class="target muted">
    <header>
      <h3>iOS / macOS</h3>
      <span class="state">不做</span>
    </header>
    <p class="detail">Tauri 需要 macOS + Xcode + 开发者账号</p>
    <p class="note mono">Windows 上没有可行路径</p>
  </article>
</section>

<style>
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 12px;
  }

  .refresh {
    padding: 5px 12px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--card);
    color: var(--fg-dim);
    font-size: 12px;
  }

  .refresh:disabled {
    opacity: 0.5;
  }

  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 14px;
  }

  .target {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 18px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--card);
  }

  .target.ready {
    border-color: color-mix(in srgb, var(--green) 35%, var(--border));
  }

  .target.muted {
    opacity: 0.55;
    border-style: dashed;
  }

  header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
  }

  h3 {
    margin: 0;
    font-size: 15px;
  }

  .state {
    font-size: 11px;
    color: var(--fg-mute);
  }

  .target.ready .state {
    color: var(--green);
  }

  .detail {
    margin: 0;
    font-size: 13px;
    color: var(--fg-dim);
  }

  .note {
    margin: 0;
    font-size: 11px;
    color: var(--fg-mute);
  }

  .miss {
    list-style: none;
    margin: 4px 0 0;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid color-mix(in srgb, var(--danger) 30%, transparent);
    background: color-mix(in srgb, var(--danger) 6%, transparent);
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 11.5px;
  }

  .miss li {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .miss strong {
    font-weight: 600;
    color: var(--danger);
  }

  .miss span {
    color: var(--fg-dim);
    font-family: var(--mono);
    font-size: 11px;
  }

  .miss .fix {
    font-style: normal;
    color: var(--warn);
    font-family: var(--mono);
    font-size: 10.5px;
  }

  .mono {
    font-family: var(--mono);
  }

  button.build {
    margin-top: 10px;
    padding: 8px 14px;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--green) 55%, transparent);
    background: color-mix(in srgb, var(--green) 12%, transparent);
    font-size: 13px;
  }

  button.build:disabled {
    opacity: 0.45;
  }

  .abis {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
    margin-top: 8px;
  }

  .abi {
    margin: 0;
    padding: 3px 9px;
    border-radius: 999px;
    border: 1px solid var(--border);
    font-family: var(--mono);
    font-size: 10px;
    color: var(--fg-mute);
  }

  .abi.on {
    color: var(--fg);
    border-color: color-mix(in srgb, var(--green) 55%, transparent);
    background: color-mix(in srgb, var(--green) 12%, transparent);
  }

  .hint {
    margin: 0;
    font-size: 10px;
    color: var(--fg-mute);
  }
</style>
