# C / C++ (clangd)

Native **yare** C/C++ IDE plugin powered by `clangd` over stdio LSP. Pairs cleanly with `yare-sweetline-cpp.yare` with zero grammar conflicts.

## Features

- Semantic completion, `clang-tidy` diagnostics, hover, go-to-definition/declaration, formatting, semantic tokens, and code folding
- Environment-aware multi-strategy installer (prebuilt GitHub Release binaries, `apt`, `dnf`, `pacman`, `apk`, `brew`, `winget`, `scoop`)
- Quick Run tasks (`CMake Build`, `Make`, `CTest`)
