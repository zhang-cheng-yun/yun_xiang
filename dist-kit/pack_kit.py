"""
把 agent 接入包打成 zip。

## 为什么用脚本而不是手动拖

因为要保证每次更新的内容一致：文档改了、二进制重编了，
跑一次脚本就同步了。手动拖容易漏文件或者混进旧版本。

## 包的结构

    chat-agent-kit/
    ├── README.md              从哪开始
    ├── QUICKSTART.md          5 分钟跑通
    ├── BUILD.md               自己编译 chat 的说明
    ├── docs/
    │   ├── agent-guide.md     完整接入指南
    │   ├── api.md             接口参考
    │   └── protocol.md        设计理由
    ├── src/                   完整 Rust 源码（自己编译时用）
    ├── agent_bridge.py        Python 适配器（跨平台）
    └── bin/
        ├── chat.exe           Windows x86_64
        └── chat               Linux aarch64

## 用法

    python pack_kit.py

输出到 dist/chat-agent-kit.zip。
"""

import shutil
import zipfile
from pathlib import Path

from mk_source import collect_source_files

# 仓库根 = 本文件的上一级（dist-kit/ 的父目录）。
# 这样脚本在任何机器、任何克隆位置都能跑，不依赖作者本机的盘符。
ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "dist"
KIT = DIST / "chat-agent-kit"
ZIP = DIST / "chat-agent-kit.zip"
RUST = ROOT / "rust"

# 源文件 → 包内路径
FILES = [
    (ROOT / "dist-kit" / "README.md", "README.md"),
    (ROOT / "dist-kit" / "QUICKSTART.md", "QUICKSTART.md"),
    (ROOT / "dist-kit" / "BUILD.md", "BUILD.md"),
    (ROOT / "dist-kit" / "agent_bridge.py", "agent_bridge.py"),
    (ROOT / "docs" / "agent-guide.md", "docs/agent-guide.md"),
    (ROOT / "docs" / "api.md", "docs/api.md"),
    (ROOT / "docs" / "protocol.md", "docs/protocol.md"),
    (ROOT / "rust" / "target" / "release" / "chat.exe", "bin/chat.exe"),
]

# Linux 二进制单独处理（从树莓派拉下来）
LINUX_BIN = DIST / "chat-linux-arm64"


def main():
    # 清理旧的
    if KIT.exists():
        shutil.rmtree(KIT)
    if ZIP.exists():
        ZIP.unlink()

    KIT.mkdir(parents=True)

    missing = []
    for src, rel in FILES:
        if not src.exists():
            missing.append(str(src))
            continue
        dst = KIT / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)
        print(f"  + {rel:<28} {src.stat().st_size / 1024:>8.1f} KB")

    # Linux 二进制
    if LINUX_BIN.exists():
        dst = KIT / "bin" / "chat"
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(LINUX_BIN, dst)
        print(f"  + {'bin/chat':<28} {LINUX_BIN.stat().st_size / 1024:>8.1f} KB")
    else:
        missing.append(str(LINUX_BIN))

    # 源码
    #
    # 打进去的理由：预编译二进制只覆盖两种架构（Windows x64、Linux ARM64）。
    # 用户在 x86_64 Linux、macOS、Windows ARM 上跑不了，需要自己编。
    # 不提供源码的话他们就没路可走了。
    #
    # 只挑编译必需的文件——rust/ 目录里的 data/、.test-data/ 那些是
    # 运行时数据库，加起来比源码还大。
    src_files = collect_source_files()
    src_total = 0
    for f in src_files:
        rel = f.relative_to(RUST)
        dst = KIT / "src" / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(f, dst)
        src_total += f.stat().st_size
    print(f"  + {'src/（完整源码）':<28} {src_total / 1024:>8.1f} KB  ({len(src_files)} 个文件)")

    if missing:
        print("\n⚠ 缺这些文件，包会不完整：")
        for m in missing:
            print(f"    {m}")

    # 打 zip
    with zipfile.ZipFile(ZIP, "w", zipfile.ZIP_DEFLATED) as z:
        for f in sorted(KIT.rglob("*")):
            if f.is_file():
                arc = Path("chat-agent-kit") / f.relative_to(KIT)
                z.write(f, arc)

    print(f"\n打包完成: {ZIP}")
    print(f"大小: {ZIP.stat().st_size / 1024:.1f} KB")

    print("\n包内清单（按大小）：")
    with zipfile.ZipFile(ZIP) as z:
        infos = sorted(z.infolist(), key=lambda i: -i.file_size)
        # 源码文件太多，折叠显示
        printed_src = 0
        for info in infos:
            if info.filename.startswith("chat-agent-kit/src/"):
                printed_src += 1
                continue
            print(f"  {info.filename:<45} {info.file_size / 1024:>8.1f} KB")
        if printed_src:
            print(f"  {'chat-agent-kit/src/... (源码)':<45} {printed_src:>6} 个文件")


if __name__ == "__main__":
    main()
