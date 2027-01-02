# HelloLang — yare 插件开发完整示例

本目录是一个**开箱即用、零黑盒**的 `yare` 原生插件开发模板，展示如何用纯声明式目录结构开发包含以下全部能力的插件：

- `plugin.toml` — 插件元信息、语言、语法、5 种代码折叠规则、代码片段、主题与 LSP 声明
- `language-configuration.json` — 注释切换、括号匹配、自动闭合与 `#region` / `#endregion` 折叠标记
- `syntaxes/hello.json` — SweetLine 增量词法高亮规则与缩进参考线（`scopeRules`）
- `snippets/hello.json` — VS Code 兼容的代码片段（支持 `${1:name}` / `$0` Tabstop）
- `themes/hello-dark.json` — 可选的自定义配色主题
- `sample.hello` — 可直接在 `yare` 中打开测试高亮与代码折叠的演示文件

## 3 步快速体验

### 1. 免打包热加载调试（推荐开发方式）

将本目录直接复制到你的插件目录之一：

- **Linux**：`~/.config/yare/plugins/example.hello-lang/`
- **Windows**：`%APPDATA%\yare\plugins\example.hello-lang\`
- **当前工作区**：`<你的项目>/.yare/plugins/example.hello-lang/`

在 `yare` 中打开 `sample.hello` 即可看到语法高亮与全部折叠区域；直接在 `yare` 中修改并保存 `plugin.toml` 会自动热重载。

### 2. 校验并打包为 `.yare` 安装包

在仓库根目录执行通用打包脚本：

```bash
# 仅校验清单与资源路径
python3 plugins/pack.py --check plugins/examples/hello-lang

# 打包为 .yare（输出到 plugins/dist/hello-lang.yare，或用 -o 指定路径）
python3 plugins/pack.py plugins/examples/hello-lang -o /tmp/hello-lang.yare
```

### 3. 导入安装

将生成的 `.yare` 文件直接拖入 `yare` 窗口，或在左侧扩展面板（`Ctrl+Shift+X`）点击 **Import** 导入即可。
