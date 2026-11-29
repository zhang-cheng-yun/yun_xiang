# Rust 开发环境（Windows / MinGW）
#
# 用法：在 PowerShell 里点引用它，环境变量就设到当前会话：
#
#     . .\scripts\rust-env.ps1
#     cargo build
#
# 或者用它跑一条命令：
#
#     .\scripts\rust-env.ps1 -Command "cargo test"
#
# 为什么需要这些设置
# ------------------
# 1. CARGO_HOME / RUSTUP_HOME 指到工作区，不污染用户目录。
# 2. 用 GNU 工具链而不是 MSVC：这台机器没装 Visual Studio 的 C++ 组件，
#    只有 MinGW-w64 GCC 15.2。rustup 的 msvc 工具链能装但链接不了。
# 3. TMP/TEMP 指到工作区：%TEMP% 下的目录 ACL 异常，gcc 链接器写不进去。
# 4. NO_PROXY=*：系统里残留着 127.0.0.1:7897 的代理设置（已禁用但 curl 会读），
#    导致 cargo 连不上 crates 镜像。
# 5. cfg(test) 的链接器也用 gcc —— GNU 工具链默认就是。

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$ToolsDir = Join-Path $RepoRoot ".tools"

$env:CARGO_HOME = Join-Path $ToolsDir "cargo"
$env:RUSTUP_HOME = Join-Path $ToolsDir "rustup"
$env:PATH = "$env:CARGO_HOME\bin;$env:PATH"

# MinGW-w64（rustup 的 x86_64-pc-windows-gnu 工具链需要它做链接）
$MinGWBin = "C:\mingw64\mingw64\bin"
if (Test-Path $MinGWBin) {
    $env:PATH = "$MinGWBin;$env:PATH"
} else {
    Write-Warning "找不到 MinGW-w64：$MinGWBin，链接会失败"
}

# 临时目录：%TEMP% 不可写，gcc 链接器会报 Permission denied
$TmpDir = Join-Path $ToolsDir "tmp"
if (-not (Test-Path $TmpDir)) {
    New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null
}
$env:TMP = $TmpDir
$env:TEMP = $TmpDir

# crates 镜像：cargo 的 curl 会读 WinINET 里残留的代理设置，强制直连
$env:NO_PROXY = "*"
$env:no_proxy = "*"
$env:HTTP_PROXY = ""
$env:HTTPS_PROXY = ""
$env:http_proxy = ""
$env:https_proxy = ""

# rustup 走阿里云镜像（官方源 32 KB/s，这里 400 KB/s）
$env:RUSTUP_DIST_SERVER = "https://mirrors.aliyun.com/rustup"
$env:RUSTUP_UPDATE_ROOT = "https://mirrors.aliyun.com/rustup/rustup"

if ($args.Count -gt 0 -and $args[0] -eq "-Command") {
    $command = $args[1..($args.Count - 1)] -join " "
    Invoke-Expression $command
} else {
    Write-Host "Rust 环境已就绪" -ForegroundColor Green
    & "$env:CARGO_HOME\bin\rustc.exe" --version
    & "$env:CARGO_HOME\bin\cargo.exe" --version
    Write-Host "工具链：$(& "$env:CARGO_HOME\bin\rustup.exe" show active-toolchain)"
}
