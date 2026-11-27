/// 构建失败诊断：把日志里出现过的已知模式翻成「这是什么 · 怎么修」。
///
/// 只匹配**日志原文**，不猜测；命中多条时按规则顺序取前 4 条（越靠前越具体）。
export interface Diagnosis {
  title: string;
  advice: string;
}

interface Rule extends Diagnosis {
  re: RegExp;
}

const RULES: Rule[] = [
  {
    re: /link\.exe not found|LINK : fatal error|LNK1104|msvc.*not found/i,
    title: '缺 MSVC 链接器',
    advice: '装 Visual Studio Build Tools，勾「使用 C++ 的桌面开发」，重启 Ake 让 PATH 生效',
  },
  {
    re: /NDK not found|NDK_HOME|ndk-build|ANDROID_NDK/i,
    title: '找不到 Android NDK',
    advice: 'SDK Manager 装 NDK，并把 NDK_HOME 指向 <sdk>\\ndk\\<版本>',
  },
  {
    re: /Unsupported class file major|requires Java 1[789]|Could not determine java version|JAVA_HOME.*(not|未)/i,
    title: 'JDK 版本不对',
    advice: 'Tauri 2 的 Android 构建要 JDK 17：把 JAVA_HOME 指到 jdk-17 后重新打开 Ake',
  },
  {
    re: /A required privilege is not held|symbolic link|cannot create a file when that file already exists/i,
    title: '不能创建符号链接',
    advice: '打开 Windows「开发者模式」，或用管理员身份运行 Ake',
  },
  {
    re: /拒绝访问|Access is denied|os error 5\b/i,
    title: '文件被占用或无权限',
    advice: '关掉正在运行的旧安装包与编辑器；仍失败就换默认产物目录',
  },
  {
    re: /gradle-[0-9.]+-bin\.zip|services\.gradle\.org/i,
    title: 'Gradle 下载失败',
    advice: '设置页填 Gradle 镜像（默认腾讯云），或确认代理可用',
  },
  {
    re: /cargo-tauri(\.exe)?.*(not found|No such file)|program not found/i,
    title: 'tauri-cli 不可用',
    advice: '重装 Ake（安装包自带 cargo-tauri）；设置页可看到实际使用的路径',
  },
  {
    re: /keystore|signingConfig|jarsigner.*failed/i,
    title: '签名配置失败',
    advice: '删掉 %LOCALAPPDATA%\\Ake\\keystores\\<项目> 后重试，Ake 会重新生成自签名证书',
  },
  {
    re: /aapt2|Failed to compile resources/i,
    title: 'Android 资源编译失败',
    advice: '删掉构建目录里的 src-tauri/gen/android 后重试；坏缓存清掉即可',
  },
  {
    re: /failed to download|could not connect|Connection refused|dns error|failed to get .* as a dependency|timed out/i,
    title: '网络/代理连不上',
    advice: '体检页看「系统代理」「crates.io 连通性」；设置页可切 cargo 镜像或关代理',
  },
  {
    re: /error\[E\d+\]|error: could not compile/i,
    title: 'Rust 编译错误',
    advice: '看日志里第一条 error 的源文件与行号；后续 error 常常是它的连锁反应',
  },
];

export function diagnose(lines: string[]): Diagnosis[] {
  const text = lines.join('\n');
  if (!text) return [];
  return RULES.filter((r) => r.re.test(text))
    .slice(0, 4)
    .map(({ title, advice }) => ({ title, advice }));
}
