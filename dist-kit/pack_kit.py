"""
把 agent 接入包打成 zip。

## 为什么用脚本而不是手动拖

因为要保证每次更新的内容一致：文档改了、二进制重编了，
跑一次脚本就同步了。手动拖容易漏文件或者混进旧版本。

## 包的结构

    chat-agent-kit/
    ├── README.md              从哪开始
    ├── QUICKSTART.md          5 分钟跑通
    ├── docs/
    │   ├── agent-guide.md     完整接入指南
    │   ├── api.md             接口参考
    │   └── protocol.md        设计理由
    ├── agent_bridge.py        Python 适配器
    └── bin/
        ├── chat.exe           Windows x64
        └── chat               Linux ARM64

## 用法

    python pack_kit.py

输出到 dist/chat-agent-kit.zip。
"""

import shutil
import zipfile
from pathlib import Path

ROOT = Path(r"/path/to/repo")
DIST = ROOT / "dist"
KIT = DIST / "chat-agent-kit"
ZIP = DIST / "chat-agent-kit.zip"

# 源文件 → 包内路径
FILES = [
    (ROOT / "dist-kit" / "README.md", "README.md"),
    (ROOT / "dist-kit" / "QUICKSTART.md", "QUICKSTART.md"),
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

    print("\n包内清单：")
    with zipfile.ZipFile(ZIP) as z:
        for info in z.infolist():
            print(f"  {info.filename:<45} {info.file_size / 1024:>8.1f} KB")


if __name__ == "__main__":
    main()
