"""
生成编译 `chat` 需要的源码子集，供接入包使用。

## 为什么单独做一个函数而不是整包 zip

`rust/` 目录里有运行时产生的数据库文件（`data/chat.db-wal`、
`.test-data/`、`.smoke-data/` 等），加起来比源码本身还大。

打进去既浪费体积，又可能带出测试数据。这里只挑编译必需的文件。

## 哪些是必需的

- `Cargo.toml` / `Cargo.lock` —— workspace 定义和依赖锁定
- `crates/*/Cargo.toml`
- `crates/*/src/**/*.rs`
- `crates/*/tests/**/*.rs` —— 用户想自己跑测试时用
- `crates/*/build.rs`（如果有）

## 哪些不要

- `target/` —— 编译产物，几百 MB
- `data/` / `.test-data/` / `.smoke-data/` / `.android-data/` —— 运行时数据库
- `*.db` / `*.db-wal` / `*.db-shm` —— 同上
"""

from pathlib import Path

# rust/ 在 dist-kit/ 的同级；用脚本自身位置推导，不写死盘符
RUST = Path(__file__).resolve().parent.parent / "rust"

EXCLUDE_DIRS = {"target", "data", ".test-data", ".smoke-data", ".android-data", "__pycache__"}
EXCLUDE_SUFFIX = (".db", ".db-wal", ".db-shm", ".log")


def collect_source_files() -> list[Path]:
    """返回要打进源码包的文件（相对 rust/ 的路径）。"""
    out: list[Path] = []

    # 顶层文件
    for name in ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml"]:
        p = RUST / name
        if p.exists():
            out.append(p)

    # crates 下的源码
    crates = RUST / "crates"
    if not crates.exists():
        return out

    for f in crates.rglob("*"):
        if not f.is_file():
            continue
        if any(part in EXCLUDE_DIRS for part in f.parts):
            continue
        if f.name.endswith(EXCLUDE_SUFFIX):
            continue
        # 只要 Cargo.toml / .rs / build.rs
        if f.name == "Cargo.toml" or f.suffix == ".rs":
            out.append(f)
        elif f.name == "build.rs":
            out.append(f)

    return sorted(out)


if __name__ == "__main__":
    files = collect_source_files()
    total = sum(f.stat().st_size for f in files)
    print(f"  {len(files)} 个文件，{total / 1024:.0f} KB")
    for f in files[:10]:
        print(f"    {f.relative_to(RUST)}")
    print("    ...")
