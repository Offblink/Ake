<script lang="ts">
  import { tick } from 'svelte';
  import { diagnose } from '../lib/diagnose';

  let {
    open = $bindable(false),
    building = false,
    stage = '',
    target = 'windows',
    logs = [],
    oncancel,
  }: {
    open?: boolean;
    building?: boolean;
    stage?: string;
    target?: string;
    logs?: string[];
    oncancel?: () => void;
  } = $props();

  const stages = ['校验项目', '准备构建目录', '执行构建前命令', '生成图标', '初始化 Android 工程', '构建', '收集产物'];

  // 后端阶段名更具体（如「构建 Windows 安装包」），按前缀匹配。
  const current = $derived(Math.max(0, stages.findIndex((s) => stage.startsWith(s))));

  // 日志里出现已知失败模式就给「这是什么 · 怎么修」；构建成功后通常为空。
  const hits = $derived(diagnose(logs));

  // 贴底跟随：用户滚上去看历史输出时不抢滚动位置，回到贴底再自动跟。
  let logEl = $state<HTMLElement | null>(null);
  let stick = $state(true);

  function onScroll() {
    const el = logEl;
    if (!el) return;
    stick = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
  }

  $effect(() => {
    // 依赖：行数变化、抽屉展开。只在贴底时跟随。
    void logs.length;
    void open;
    if (!stick || !open) return;
    void tick().then(() => {
      if (logEl) logEl.scrollTop = logEl.scrollHeight;
    });
  });

  function toBottom() {
    stick = true;
    if (logEl) logEl.scrollTop = logEl.scrollHeight;
  }

  // 清屏（Ctrl+L）后回到初始状态。
  $effect(() => {
    if (logs.length === 0) stick = true;
  });
</script>

<section
  class="drawer"
  class:open
  ontransitionend={() => {
    // 抽屉展开有 220ms 高度动画：动画结束后再贴一次底，否则会差最后几行。
    if (stick && logEl) logEl.scrollTop = logEl.scrollHeight;
  }}
>
  <header>
    <button class="grip" onclick={() => (open = !open)} aria-label="展开或收起控制台">
      {open ? '▾' : '▴'}
    </button>
    <strong>构建控制台</strong>
    <span class="meta mono">{target} · {stage || '空闲'} · {logs.length} 行</span>

    <div class="progress" aria-hidden="true">
      {#each stages as _s, i}
        <span class:done={i < current} class:now={i === current}></span>
      {/each}
    </div>

    {#if building}
      <button class="danger" onclick={() => oncancel?.()}>取消</button>
    {/if}
  </header>

  {#if open}
    {#if hits.length > 0}
      <div class="diagnosis">
        <span class="tag">诊断</span>
        <ul>
          {#each hits as h (h.title)}
            <li><strong>{h.title}</strong> {h.advice}</li>
          {/each}
        </ul>
      </div>
    {/if}
    <div class="logwrap">
      <ol class="log" bind:this={logEl} onscroll={onScroll}>
        {#if logs.length === 0}
          <li class="idle">等待构建…</li>
        {/if}
        {#each logs as l, i (i)}
          <li class:warn={/error|警告|failed|not found/i.test(l)}>{l}</li>
        {/each}
      </ol>
      {#if !stick}
        <button class="tobottom" onclick={toBottom}>↓ 最新</button>
      {/if}
    </div>
    <footer class="mono">Ctrl+B 构建 · Ctrl+L 清屏 · Esc 收起</footer>
  {/if}
</section>

<style>
  .drawer {
    position: relative;
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border);
    background: var(--console-bg);
    color: var(--console-fg);
    max-height: 46px;
    overflow: hidden;
    transition: max-height 220ms var(--ease);
  }

  .drawer.open {
    /* 不超过视口的 45%：矮窗口下控制台不许把上方内容压没 */
    max-height: min(320px, 45vh);
  }

  header {
    display: flex;
    flex: none;
    align-items: center;
    gap: 10px;
    padding: 10px 16px;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
  }

  header .meta {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .grip {
    color: var(--console-fg);
    opacity: 0.6;
    font-size: 12px;
  }

  strong {
    font-size: 13px;
  }

  .meta {
    font-size: 11px;
    opacity: 0.55;
  }

  .progress {
    display: flex;
    gap: 4px;
    margin-left: auto;
  }

  .progress span {
    width: 22px;
    height: 3px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.14);
  }

  .progress span.done {
    background: var(--green);
  }

  .progress span.now {
    background: color-mix(in srgb, var(--green) 55%, transparent);
  }

  .danger {
    padding: 5px 12px;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--danger) 55%, transparent);
    color: var(--danger);
    font-size: 12px;
  }

  .logwrap {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
  }

  .log {
    list-style: none;
    margin: 0;
    padding: 10px 16px;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    font-family: var(--mono);
    font-size: 11.5px;
    line-height: 1.75;
  }

  .diagnosis {
    display: flex;
    flex: none;
    gap: 10px;
    align-items: flex-start;
    margin: 8px 12px 0;
    padding: 8px 12px;
    border: 1px solid color-mix(in srgb, var(--warn) 40%, transparent);
    border-radius: var(--radius-sm);
    background: color-mix(in srgb, var(--warn) 8%, transparent);
    font-size: 11.5px;
    line-height: 1.55;
    max-height: 92px;
    overflow-y: auto;
  }

  .diagnosis .tag {
    flex: none;
    padding: 0 6px;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--warn) 45%, transparent);
    color: var(--warn);
    font-size: 10px;
  }

  .diagnosis ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .diagnosis li + li {
    margin-top: 3px;
  }

  .diagnosis strong {
    color: var(--warn);
    font-weight: 600;
  }

  .tobottom {
    position: absolute;
    right: 18px;
    bottom: 10px;
    padding: 3px 10px;
    border: 1px solid rgba(201, 206, 224, 0.25);
    border-radius: 999px;
    background: rgba(20, 22, 30, 0.92);
    color: var(--console-fg);
    font-size: 11px;
    opacity: 0.9;
  }

  .tobottom:hover {
    border-color: rgba(201, 206, 224, 0.5);
    opacity: 1;
  }

  .log li.warn {
    color: var(--warn);
  }

  /* 控制台恒为深色，滚动条按控制台前景色重算，别沿用全局的浅色令牌 */
  .log::-webkit-scrollbar-thumb,
  .diagnosis::-webkit-scrollbar-thumb {
    background-color: rgba(201, 206, 224, 0.3);
  }

  .log::-webkit-scrollbar-thumb:hover,
  .diagnosis::-webkit-scrollbar-thumb:hover {
    background-color: rgba(201, 206, 224, 0.55);
  }

  .log li.idle {
    opacity: 0.4;
  }

  footer {
    flex: none;
    padding: 0 16px 10px;
    font-size: 10px;
    opacity: 0.4;
  }

  .mono {
    font-family: var(--mono);
  }
</style>
