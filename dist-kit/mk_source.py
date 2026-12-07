"""
生成编译 `chat` 需要的源码子集，供接入包使用。

## 为什么只放 CLI，不放整个服务端

早先这里打的是 `rust/` 下的全部 crate（8 个，133 个 `.rs`，约 800 KB）——
因为「预编译二进制只覆盖两种架构，别的机器要自己编」。但接入包里本来就有
`agent_bridge.py`（纯 Python，跨平台，输出和 `chat bridge` 完全一样），
跑不了二进制的人用它就行，不需要编译。

真正需要编译的只有 `chat` 这个命令行工具，而它**不依赖服务端任何 crate**
（依赖只有 clap / reqwest / tokio / tungstenite 等）。所以打整包只会：

1. 让包大 10 倍以上；
2. 把服务端实现一并发给只想要「怎么接进来」的人。

现在只打 `crates/chat-adapter-cli` + 一个精简的 workspace 清单。

## 哪些是必需的

- `Cargo.toml`（精简版，只有一个 member）—— 由 [cli_workspace_manifest] 生成
- `Cargo.lock` —— 依赖锁定
- `crates/chat-adapter-cli/Cargo.toml` + `src/**/*.rs`

## 哪些不要

- `target/`、`data/`、`.test-data/` 等运行时产物
- 服务端 7 个 crate（domain / application / http / store / capability / chatsrv / common）
"""

from pathlib import Path

# rust/ 在 dist-kit/ 的同级；用脚本自身位置推导，不写死盘符
RUST = Path(__file__).resolve().parent.parent / "rust"

CLI_CRATE = "chat-adapter-cli"

# CLI 用到的 workspace 依赖（其余是服务端才要的）
CLI_DEPS = {
    "tokio",
    "serde_json",
    "clap",
    "reqwest",
    "tokio-tungstenite",
    "futures-util",
    "base64",
}


def _workspace_root_toml() -> str:
    return (RUST / "Cargo.toml").read_text(encoding="utf-8")


def cli_workspace_manifest() -> str:
    """从仓库根的 Cargo.toml 里摘出 CLI 需要的那部分，生成精简 workspace。"""
    text = _workspace_root_toml()
    package: list[str] = []
    deps: list[str] = []
    section = None

    for raw in text.splitlines():
        line = raw.rstrip()
        stripped = line.strip()
        if stripped.startswith("[") and stripped.endswith("]"):
            section = stripped
            continue
        if section == "[workspace.package]" and "=" in stripped:
            package.append(line)
        elif section == "[workspace.dependencies]" and "=" in stripped:
            key = stripped.split("=", 1)[0].strip()
            if key in CLI_DEPS:
                deps.append(line)

    return "\n".join(
        [
            "# 由 dist-kit/mk_source.py 生成：只含 chat-adapter-cli 一个成员。",
            "# 这是在接入包里编译 `chat` 用的，不是服务端源码。",
            "[workspace]",
            'resolver = "2"',
            f'members = ["crates/{CLI_CRATE}"]',
            "",
            "[workspace.package]",
            *package,
            "",
            "[workspace.dependencies]",
            *deps,
            "",
            "[profile.release]",
            'lto = "thin"',
            "strip = true",
            "",
        ]
    )


def collect_cli_source() -> list[Path]:
    """返回要打进接入包的文件（绝对路径，相对 rust/ 保留原结构）。"""
    out: list[Path] = []
    lock = RUST / "Cargo.lock"
    if lock.exists():
        out.append(lock)

    crate = RUST / "crates" / CLI_CRATE
    if not crate.exists():
        raise SystemExit(f"找不到 {crate}")

    for f in crate.rglob("*"):
        if not f.is_file():
            continue
        if "target" in f.parts:
            continue
        if f.name == "Cargo.toml" or f.suffix == ".rs":
            out.append(f)

    return sorted(out)


if __name__ == "__main__":
    files = collect_cli_source()
    total = sum(f.stat().st_size for f in files)
    print(f"  {len(files)} 个文件，{total / 1024:.0f} KB（另加生成的 Cargo.toml）")
    for f in files:
        print(f"    {f.relative_to(RUST)}")
