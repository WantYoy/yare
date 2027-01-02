# yare 插件开发与打包指南

`yare` 坚持**零内置内核**：核心二进制不硬编码任何主题、代码片段、语言语法、代码折叠规则、LSP 服务器或项目根标记。所有扩展能力均通过外部原生 **`.yare`** 插件包或 **VS Code `.vsix`** 扩展动态加载。

---

## 1. 目录分工（源码编写与打包彻底分离）

```text
plugins/
├── README.md                    # 本文档：插件开发指南与字段参考
├── pack.py                      # 通用校验与打包脚本（不含任何插件源码）
├── examples/
│   └── hello-lang/              # ★ 完整插件开发示例（高亮/折叠/片段/主题/任务/多策略 LSP/测试文件）
├── packages/                    # 官方插件独立源码目录（可直接编辑、直接热加载调试）
│   ├── yare-theme/
│   ├── yare-sweetline-{rust,python,golang,markdown,cpp}/
│   └── yare-{rust-analyzer,clangd,gopls,basedpyright,marksman,typescript}/
└── dist/                        # 由 `python3 plugins/pack.py` 生成的 `.yare` 安装包
```

> **开发最佳实践**：不要在脚本里拼接插件内容。每个插件本身就是一个标准目录；开发时直接把插件目录放进 `yare` 插件目录即可热重载调试，发布时只需执行一行 `python3 plugins/pack.py <目录>` 打包为 `.yare`。

---

## 2. 快速上手：开发你的第一个插件

直接参考完整模板 **[`examples/hello-lang/`](./examples/hello-lang/)**，它包含了一个典型插件的完整目录结构：

```text
my-plugin/
├── plugin.toml                  # 必填：插件主清单
├── README.md                    # 推荐：扩展详情页展示文档
├── language-configuration.json  # 可选：注释、括号匹配、自动闭合、folding.markers
├── syntaxes/
│   └── mylang.json              # 可选：SweetLine JSON 或 TextMate 语法文件
├── snippets/
│   └── mylang.json              # 可选：VS Code 兼容代码片段
└── themes/
    └── my-dark.json             # 可选：VS Code 兼容配色主题
```

### 第 1 步：免打包热加载调试

将你的插件目录复制（或软链接）到以下任意目录，打开 `yare` 即可生效；在 `yare` 中直接编辑并保存 `plugin.toml`、`language-configuration.json` 或 `yare-lsp.toml` 会自动热重载：

- **Linux**：`~/.config/yare/plugins/<plugin-id>/`
- **Windows**：`%APPDATA%\yare\plugins\<plugin-id>\`
- **当前工作区**：`<workspace>/.yare/plugins/<plugin-id>/`
- **随应用分发目录**：`<yare_install_dir>/plugins/<plugin-id>/`

### 第 2 步：校验并打包为 `.yare`

```bash
# 校验插件清单与所有相对资源路径是否存在
python3 plugins/pack.py --check plugins/examples/hello-lang

# 打包指定插件目录（默认输出到 plugins/dist/<目录名>.yare，也可用 -o 指定路径）
python3 plugins/pack.py plugins/examples/hello-lang -o /tmp/hello-lang.yare

# 一键重打 plugins/packages/ 下全部官方插件到 plugins/dist/
python3 plugins/pack.py
```

### 第 3 步：导入安装

- 将 `.yare` 或 `.vsix` 文件直接**拖入 `yare` 窗口**，或
- 打开左侧扩展面板（`Ctrl+Shift+X`）点击 **`Import`**，或
- 命令行启动导入：`yare my-plugin.yare`

---

## 3. `plugin.toml` 完整字段参考

### 3.1 元信息

```toml
id = "yourname.my-lang"          # 必填：仅限 ASCII 字母/数字/`-`/`_`/`.`
name = "MyLang"                  # 必填：显示名称
version = "1.0.0"
description = "一句话说明插件用途"
author = "yourname"
license = "MIT"
repository = "https://github.com/..."
homepage = "https://..."
categories = ["Programming Languages", "Syntax Highlighting", "Snippets", "Themes"]
keywords = ["mylang", "sweetline", "lsp"]
readme = "./README.md"           # 默认自动识别根目录 README.md
changelog = "./CHANGELOG.md"
```

### 3.2 语言与编辑器配置（`[[languages]]` + `language-configuration.json`）

```toml
[[languages]]
id = "mylang"
aliases = ["MyLang", "ml"]
extensions = ["ml"]              # 不带前导点
filenames = ["Myfile"]           # 精确文件名
configuration = "./language-configuration.json"
```

`language-configuration.json` 完全兼容 VS Code 格式（含注释切换、括号匹配、自动闭合与 `folding` 标记）：

```json
{
  "comments": {
    "lineComment": "//",
    "blockComment": ["/*", "*/"]
  },
  "brackets": [["{", "}"], ["[", "]"], ["(", ")"]],
  "autoClosingPairs": [["{", "}"], ["[", "]"], ["(", ")"], ["\"", "\""]],
  "folding": {
    "offSide": false,
    "markers": {
      "start": "^\\s*//\\s*#?region\\b",
      "end": "^\\s*//\\s*#?endregion\\b"
    }
  }
}
```

### 3.3 双引擎语法高亮（`[[grammars]]`）

`yare` 同时内置 **SweetLine**（C++17 增量词法 + Dyck 缩进参考线）和 **TextMate**（`syntect`，兼容 `.tmLanguage.json` / `.tmLanguage` / `.sublime-syntax`），两者均可直接复用当前激活的 `.yare`/`.vsix` 配色主题：

```toml
[[grammars]]
engine = "sweetline"             # "sweetline" | "textmate"
language = "mylang"
name = "mylang"                  # SweetLine JSON 的 "name"（TextMate 用 scope_name）
path = "./syntaxes/mylang.json"
inline_style = false             # false = 跟随当前主题；true = 使用语法内联 styles[]
macros = []                      # 可选：SweetLine #ifdef 宏开关
```

当同一文件同时匹配 **2 个及以上**已启用语法插件时，编辑器顶部会出现冲突选择栏，用户可按文件类型持久选择首选高亮器（或切换为 Plain Text）。

### 3.4 声明式代码折叠（`[[folding]]`）

`yare` 采用三层折叠架构（全部零内核硬编码）：

1. **LSP 语义折叠**：当语言服务器支持 `textDocument/foldingRange` 时优先使用，并自动叠加插件 `[[folding]]` 的折叠展示定制（`prefix` / `replace_line` / `collapsed_text`）。
2. **插件声明式折叠**：未连接 LSP 或纯语法插件场景下，由 `[[folding]]` + `language-configuration.json` 的 `folding.markers` 直接驱动区域识别与展示定制。
3. **缩进兜底折叠**：对未被显式规则覆盖的行自动按缩进层级补齐（例如 Python 函数体、Markdown 嵌套列表、YAML 等）。

`[[folding]]` 支持 **5 种区域识别模式** + **折叠展示定制**（支持正则前瞻/后瞻）：

| 模式 | 核心字段 | 适用场景 |
|---|---|---|
| **不透明围栏** | `fence = '^\s*(`{3,}\|~{3,})'` | Markdown 代码块；捕获组 1 为围栏符，内部自动屏蔽外部规则 |
| **成对起止标记** | `start`, `end`, `nested`, `include_end`, `opaque` | `/* ... */`、`<!-- ... -->`、Python `"""..."""`、`#if`..`#endif`、`import (...)` |
| **连续行分组** | `group`, `min_lines`（默认 `2`） | 连续 `use` / `import` / `#include` / `///` / `//` / `#` |
| **层级章节标题** | `section`（捕获组 1 长度 = 层级） | Markdown `#`..`######`、章节注释标题、INI `[section]` |
| **平衡定界符** | `delimiters = ["{", "}"]`, `include_end`（默认 `false`） | 跳过字符串/字符字面量/注释的 `{}`、`[]`、`()`（含无缩进 `namespace`） |
| **展示定制（可单独或组合使用）** | `kind`, `prefix`, `replace_line`, `collapsed_text` | 如 `use …`、`/* … */`、`import (… )`、`""" … """` |

示例：

```toml
# 块注释 -> 折叠为 `/* … */`，且内部不误触发其他规则
[[folding]]
kind = "comment"
start = '^\s*/\*'
end = '\*/'
nested = false
opaque = true
prefix = "/*"
collapsed_text = "… */"

# 连续 import 行 -> 折叠为 `import …`
[[folding]]
kind = "imports"
group = '^\s*import\b'
prefix = "import"

# 平衡花括号（保留 `}` 行可见）
[[folding]]
delimiters = ["{", "}"]
```

### 3.5 代码片段（`[[snippets]]`）与配色主题（`[[themes]]`）

```toml
[[snippets]]
language = "mylang"
path = "./snippets/mylang.json"

[[themes]]
label = "My Custom Dark"
ui_theme = "vs-dark"             # "vs-dark" | "vs" | "hc-black"
path = "./themes/dark.json"
```

### 3.6 LSP 语言服务器（`[lsp]`、零污染沙盒 `[[lsp.install]]`、自动更新与 `[lsp.settings]`）

`yare` **禁止在插件中写死单条平台专属安装命令，也禁止默认污染用户的 `~/.local/bin`、`~/go/bin`、`~/.cargo/bin` 或全局 `npm`/`pip` 目录**：

- **双源自动探测与优先复用**：自动同时检测目标主机（远端或本地）的 **System PATH**（如用户通过 `apt`/`rustup`/`go`/`brew` 安装的版本）与 **yare 独立沙盒**（Unix: `${XDG_DATA_HOME:-$HOME/.local/share}/yare/lsp/<plugin-id>/`；Windows: `%LOCALAPPDATA%\yare\lsp\<plugin-id>\`）。默认 `binary_source = "auto"`：未装沙盒时透明复用系统已有 LSP；用户需要更新版本时可一键原子安装到独立沙盒，且随时可一键卸载沙盒无痕回退。
- **插件静态、LSP 永不过时**：`plugin.toml` 不硬编码 LSP 版本号，默认追踪上游 `latest`。每次启动 `yare` 客户端时（受「Editor Settings 全局总开关」与「插件单独开关 `auto_check_updates`」双重控制），后台自动查询上游版本（GitHub Releases / Go Module Proxy / PyPI / npm / crates.io，纯内存零落盘），发现新版本即可一键原子升级沙盒；若远端工具链较老，用户也可在界面中通过 `target_version` 锁定指定版本。

```toml
[lsp]
command = "mylang-lsp"
args = ["--stdio"]
version_args = ["--version"]             # 探测已安装版本时的参数（gopls 用 ["version"]）
languages = ["mylang"]
fallback_commands = ["mylang-lsp-alt --stdio"]
trigger_characters = [".", ":"]
root_markers = ["mylang.toml", ".git"]   # 按优先级向上探测本地/远端项目根目录
extra_paths = ["$HOME/.mylang/bin"]      # 可选：额外注入 LSP 启动 PATH
binary_source = "auto"                   # "auto" | "system" | "sandbox"
auto_check_updates = true                # 插件级启动自动检查更新开关（默认 true）
# target_version = "v1.2.3"              # 可选：用户锁定特定版本（默认省略 = latest）
install_hint = "复用系统版本或原子安装至独立沙盒，零环境污染。"

[lsp.env]
MYLANG_LOG = "info"

[lsp.platform.windows]                   # 可选：按平台覆盖 command / args / env
command = "mylang-lsp.exe"

# 1) 零污染沙盒安装器（推荐，UI 中优先展示）：
#    - github_release : 原子解压完整目录至 <sandbox>/current/ 并链接 bin/（保留 clangd 内置头文件）
#    - go_sandbox     : GOBIN=<sandbox>/.staging/bin go install <module>@<ver|latest>（不污染 ~/go/bin）
#    - python_venv    : uv venv / python -m venv 至 <sandbox>/venv（不污染 ~/.local/bin）
#    - npm_local      : npm install --prefix <sandbox>/npm（绝不运行 npm -g）
#    - cargo_sandbox  : cargo install --root <sandbox>（不污染 ~/.cargo/bin）
[[lsp.install]]
kind = "github_release"
repo = "org/mylang-lsp"
binary = "mylang-lsp"
[lsp.install.assets]
"linux-x86_64" = { file = "mylang-lsp-linux-x64.gz", archive = "gz" }
"linux-aarch64" = { file = "mylang-lsp-linux-arm64.gz", archive = "gz" }
"windows-x86_64" = { file = "mylang-lsp-win-x64.zip", archive = "zip", bin_path = "mylang-lsp.exe" }
"macos-aarch64" = { file = "mylang-lsp-macos-arm64.gz", archive = "gz" }
# 若 release 文件名含版本号，可用 asset_pattern 正则（如 "clangd-linux-[0-9.]+\\.zip"）

# 2) 系统级包管理器兜底（UI 中折叠归类为 System-wide，避免误污染系统空间）
[[lsp.install]]
kind = "package"
manager = "brew"                         # rustup|cargo|go|npm|pnpm|yarn|uv|pipx|pip|apt|dnf|pacman|apk|zypper|brew|winget|scoop|choco
package = "mylang-lsp"

# 3) 受控自定义脚本兜底（显式声明 os / arch / requires / scope）
[[lsp.install]]
kind = "command"
label = "Custom installer"
os = ["linux"]
requires = ["curl"]
scope = "system"
interactive = false
command = "curl -fsSL https://example.com/install.sh | sh"

[lsp.initialization_options]             # initialize.initializationOptions
checkOnSave = true

[lsp.settings.mylang]                    # 动态响应 LSP workspace/configuration 请求
strict = true
```

### 3.7 快速运行任务（`[[tasks]]`）

内核不硬编码任何语言构建/运行命令；语言插件通过 `[[tasks]]` 向 Quick Run（`F5` / `Ctrl+Shift+R`）贡献上下文任务，自动按当前文件语言和目标 OS 筛选：

```toml
[[tasks]]
name = "MyLang Test"
command = "mylang test \"{file}\""       # 支持 {file} / {dir} / {root}
description = "运行当前文件测试"
os = ["linux", "macos"]                  # 可选：限定目标 OS；省略则跨平台
```

---

## 4. 预打包官方插件（`plugins/packages/` -> `plugins/dist/`）

执行 `python3 plugins/pack.py` 即可从 `plugins/packages/` 一键生成全部 12 个 `.yare` 安装包：

- **主题**：
  - `yare-theme.yare`（[`packages/yare-theme/`](./packages/yare-theme/)）— **Yare Dark**（纯黑 `#000000`）与 **Yare Light**
- **SweetLine 增量语法高亮 + 完整声明式代码折叠**：
  - `yare-sweetline-rust.yare`、`yare-sweetline-python.yare`、`yare-sweetline-golang.yare`、`yare-sweetline-markdown.yare`、`yare-sweetline-cpp.yare`
- **零污染沙盒 LSP + 自动更新 + 折叠 + Quick Run 任务**：
  - `yare-rust-analyzer.yare`（Sandbox GitHub Release 优先 / `rustup` / `brew` / `pacman` + Cargo 任务 + 16 个 Rust 片段）
  - `yare-clangd.yare`（Sandbox GitHub Release 完整目录包优先 / `apt` / `dnf` / `pacman` / `apk` / `brew` / `winget` / `scoop` + CMake/Make 任务）
  - `yare-gopls.yare`（Sandbox `go_sandbox` 优先，追踪 `proxy.golang.org` 最新版 / `brew` / `pacman` + Go 任务 + `gopls` 配置）
  - `yare-basedpyright.yare`（Sandbox `python_venv` / `npm_local` 优先，追踪 PyPI 最新版 / `pipx` + Python/Pytest 任务 + `basedpyright` 配置）
  - `yare-marksman.yare`（Sandbox GitHub Release 全平台二进制优先 / `brew` / `winget`）
  - `yare-typescript.yare`（Sandbox `npm_local` 优先，追踪 npm 最新版 / `npm` / `pnpm` / `brew` + Node/NPM/TSC 任务）
