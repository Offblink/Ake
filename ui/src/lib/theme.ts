export type ThemeMode = 'system' | 'dark' | 'light';

const KEY = 'ake:theme';

export function getMode(): ThemeMode {
  const saved = localStorage.getItem(KEY);
  return saved === 'light' || saved === 'dark' ? saved : 'system';
}

export function isLightActive(mode: ThemeMode): boolean {
  return (
    mode === 'light' ||
    (mode === 'system' && window.matchMedia('(prefers-color-scheme: light)').matches)
  );
}

/** 落属性；切换时临时开启过渡类。 */
export function applyMode(mode: ThemeMode, animate = true): void {
  const root = document.documentElement;
  if (animate) {
    root.classList.add('theme-transition');
    setTimeout(() => root.classList.remove('theme-transition'), 240);
  }
  root.dataset.themeMode = mode;
  if (isLightActive(mode)) root.setAttribute('data-theme', 'light');
  else root.removeAttribute('data-theme');
  if (mode === 'system') localStorage.removeItem(KEY);
  else localStorage.setItem(KEY, mode);
}

/** 跟随系统时监听变化；返回清理函数。传 getter 而不是值，避免捕获旧 mode。 */
export function watchSystem(modeOf: () => ThemeMode, onChange: () => void): () => void {
  const mq = window.matchMedia('(prefers-color-scheme: light)');
  const handler = () => {
    if (modeOf() === 'system') onChange();
  };
  mq.addEventListener('change', handler);
  return () => mq.removeEventListener('change', handler);
}
