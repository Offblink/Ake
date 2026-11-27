<script lang="ts">
  import { onMount } from 'svelte';
  import type { InjectPreset, Project } from '../lib/ipc';
  import { injectPresets, pickFile } from '../lib/ipc';
  import { isTauri } from '../lib/mock';

  let { project }: { project: Project } = $props();

  // 浏览器预览没有后端；这里用与 core 一致的一份，仅供看样式。
  const fallbackPresets: InjectPreset[] = [
    { id: 'no-context-menu', label: '禁用右键菜单', css: false },
    { id: 'no-file-drop', label: '拦截拖入文件', css: false },
    { id: 'no-zoom', label: '禁用 Ctrl 缩放', css: false },
    { id: 'no-select', label: '禁用文本选择', css: true },
    { id: 'hide-scrollbar', label: '隐藏滚动条', css: true },
  ];
  let presets = $state<InjectPreset[]>(isTauri() ? [] : fallbackPresets);
  // 自定义代码默认收起：只在用户真的要写代码时才展开（已有内容则展开，别把内容藏起来）。
  let customOpen = $state(false);

  onMount(async () => {
    customOpen = !!(project.inject.js.trim() || project.inject.css.trim());
    if (!isTauri()) return;
    try {
      presets = await injectPresets();
    } catch {
      // 目录拿不到就不显示开关；自定义输入仍可用。
    }
  });

  function has(id: string) {
    return project.inject.presets.includes(id);
  }

  function togglePreset(id: string) {
    project.inject.presets = has(id)
      ? project.inject.presets.filter((x) => x !== id)
      : [...project.inject.presets, id];
  }

  async function pickIcon() {
    if (!isTauri()) return;
    const p = await pickFile(['png'], '选择 1024×1024 PNG 图标源图');
    if (p) project.iconSource = p;
  }

  const iconHint = $derived.by(() => {
    const p = project.iconSource?.trim() ?? '';
    if (!p) return '留空 = 用模板自带的默认图标（32/128/ico/icns 全套）';
    return /\.png$/i.test(p) ? '构建时由 tauri icon 生成全套图标' : '必须是 .png，否则保存会被拒绝';
  });
  const iconBad = $derived(!!project.iconSource?.trim() && !/\.png$/i.test(project.iconSource.trim()));

  const caps = [
    'core:default',
    'dialog:default',
    'fs:default',
    'opener:default',
    'shell:default',
  ];

  function toggleCap(c: string) {
    project.capabilities = project.capabilities.includes(c)
      ? project.capabilities.filter((x) => x !== c)
      : [...project.capabilities, c];
  }

  const ID_RE = /^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)+$/;
  let idOk = $derived(ID_RE.test(project.identifier));
</script>

<div class="grid">
  <section class="panel">
    <h2>基本信息</h2>

    <label class="field">
      <span>应用名</span>
      <input bind:value={project.name} />
    </label>

    <label class="field">
      <span>identifier</span>
      <input bind:value={project.identifier} class="mono" />
      <em class:bad={!idOk}>
        {idOk
          ? '合法：Android 包名与 iOS bundle id 通用'
          : '不合法：至少两段、每段小写字母开头、只允许 a-z 0-9 _'}
      </em>
    </label>

    <label class="field">
      <span>版本</span>
      <input bind:value={project.version} class="mono" />
    </label>

    <label class="field">
      <span>前端目录</span>
      <input bind:value={project.sourceDir} class="mono" />
    </label>

    <div class="field">
      <span>图标源图</span>
      <div class="row">
        <input
          bind:value={project.iconSource}
          class="mono"
          placeholder="1024×1024 PNG（可留空用默认图标）"
        />
        <button class="pick" onclick={pickIcon} disabled={!isTauri()}>选择…</button>
      </div>
      <em class:bad={iconBad}>{iconHint}</em>
    </div>

    <label class="check">
      <input type="checkbox" bind:checked={project.singleInstance} />
      <span>单实例（再次启动只唤醒已有窗口）</span>
    </label>
  </section>

  <section class="panel">
    <h2>构建前命令</h2>
    <p class="hint">Ake 只吃构建后的静态目录。框架项目在这里挂自己的构建命令。</p>

    <label class="check">
      <input type="checkbox" bind:checked={project.preBuild.enabled} />
      <span>构建前先执行</span>
    </label>

    <label class="field">
      <span>命令</span>
      <input bind:value={project.preBuild.command} class="mono" placeholder="pnpm build" />
    </label>

    <label class="field">
      <span>工作目录</span>
      <input
        bind:value={project.preBuild.cwd}
        class="mono"
        placeholder="留空 = 前端目录的上一级"
      />
    </label>

    <h2 style="margin-top:22px">窗口</h2>
    <div class="row">
      <label class="field small">
        <span>宽</span>
        <input type="number" bind:value={project.window.width} />
      </label>
      <label class="field small">
        <span>高</span>
        <input type="number" bind:value={project.window.height} />
      </label>
    </div>
    <label class="check">
      <input type="checkbox" bind:checked={project.window.decorations} />
      <span>显示标题栏</span>
    </label>
    <label class="check">
      <input type="checkbox" bind:checked={project.window.resizable} />
      <span>可缩放</span>
    </label>
  </section>

  <section class="panel wide">
    <h2>桌面行为（注入 JS / CSS）</h2>
    <p class="hint">
      网页是按浏览器写的。勾几项常用修饰即可，Ake 会写成
      <code>dist/ake-inject.js</code> / <code>dist/ake-inject.css</code> 并各引一次；用户源目录不动。
    </p>

    <div class="chips">
      {#each presets as p (p.id)}
        <button
          class="chip"
          class:on={has(p.id)}
          aria-pressed={has(p.id)}
          title={p.css ? 'CSS 片段' : 'JS 片段'}
          onclick={() => togglePreset(p.id)}
        >
          {p.label}
        </button>
      {/each}
    </div>

    <div class="custom">
      <button class="toggle" aria-expanded={customOpen} onclick={() => (customOpen = !customOpen)}>
        <span class="caret" class:open={customOpen}>▸</span>
        自定义代码
        {#if project.inject.js.trim() || project.inject.css.trim()}
          <em class="dot" title="已有自定义内容">· 已填写</em>
        {/if}
      </button>

      {#if customOpen}
        <div class="inject">
          <label class="field">
            <span>JS（插在 &lt;/body&gt; 前，排在预设之后）</span>
            <textarea bind:value={project.inject.js} class="mono" rows="6" spellcheck="false"
              placeholder="// 需要预设覆盖不到的行为时再写"></textarea>
          </label>
          <label class="field">
            <span>CSS（插在 &lt;/head&gt; 前，排在预设之后）</span>
            <textarea bind:value={project.inject.css} class="mono" rows="6" spellcheck="false"
              placeholder="/* 覆盖不到的样式优化 */"></textarea>
          </label>
        </div>
      {/if}
    </div>
  </section>

  <section class="panel wide">
    <h2>capabilities 白名单</h2>
    <p class="hint">这是安全边界：只勾选目标应用真正需要的权限，构建时写进 capabilities/default.json。</p>
    <div class="chips">
      {#each caps as c}
        <button
          class="chip"
          class:on={project.capabilities.includes(c)}
          onclick={() => toggleCap(c)}
        >
          {c}
        </button>
      {/each}
    </div>
  </section>
</div>

<style>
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
    margin: -6px 0 12px;
    font-size: 12px;
    color: var(--fg-mute);
  }

  .field {
    display: block;
    margin-bottom: 12px;
  }

  .field > span {
    display: block;
    margin-bottom: 5px;
    font-size: 12px;
    color: var(--fg-dim);
  }

  input:not([type='checkbox']) {
    width: 100%;
    padding: 7px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-soft);
  }

  input:focus {
    outline: none;
    border-color: color-mix(in srgb, var(--green) 55%, transparent);
  }

  .mono {
    font-family: var(--mono);
    font-size: 12px;
  }

  .pick {
    flex: none;
    padding: 7px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--card);
    color: var(--fg-dim);
    font-size: 12px;
    white-space: nowrap;
  }

  .pick:disabled {
    opacity: 0.5;
  }

  .inject {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
    gap: 12px;
  }

  .custom {
    margin-top: 14px;
    border-top: 1px solid var(--border);
    padding-top: 10px;
  }

  .toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 2px;
    color: var(--fg-dim);
    font-size: 12px;
  }

  .caret {
    display: inline-block;
    font-size: 10px;
    transition: transform 140ms var(--ease);
  }

  .caret.open {
    transform: rotate(90deg);
  }

  .dot {
    font-style: normal;
    font-size: 10px;
    color: var(--green);
  }

  .custom .inject {
    margin-top: 10px;
  }

  textarea {
    width: 100%;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-soft);
    color: var(--fg);
    font-size: 11.5px;
    line-height: 1.6;
  }

  textarea:focus {
    outline: none;
    border-color: color-mix(in srgb, var(--green) 55%, transparent);
  }

  em {
    display: block;
    margin-top: 5px;
    font-size: 11px;
    font-style: normal;
    color: var(--fg-mute);
  }

  em.bad {
    color: var(--danger);
  }

  .row {
    display: flex;
    gap: 10px;
  }

  .field.small {
    flex: 1;
  }

  .check {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-bottom: 10px;
    font-size: 13px;
    color: var(--fg-dim);
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .chip {
    padding: 6px 12px;
    border: 1px solid var(--border);
    border-radius: 999px;
    font-family: var(--mono);
    font-size: 11px;
    color: var(--fg-dim);
  }

  .chip.on {
    color: var(--fg);
    border-color: color-mix(in srgb, var(--green) 55%, transparent);
    background: color-mix(in srgb, var(--green) 12%, transparent);
  }
</style>
