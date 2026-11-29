"""打印所有 capability 接口的方法签名，供 Rust trait 设计参考。"""

import ast
from pathlib import Path

HERE = Path(__file__).resolve().parent
IFACE = HERE.parent / "server" / "src" / "chatsrv" / "capability" / "interfaces"

for f in sorted(IFACE.glob("*.py")):
    if f.name.startswith("__"):
        continue
    tree = ast.parse(f.read_text(encoding="utf-8"))
    print(f"=== {f.stem} ===")
    for node in tree.body:
        if isinstance(node, ast.ClassDef):
            for item in node.body:
                if isinstance(item, ast.FunctionDef):
                    args = [a.arg for a in item.args.args if a.arg != "self"]
                    ret = ast.unparse(item.returns) if item.returns else ""
                    doc = (ast.get_docstring(item) or "").split("\n")[0]
                    print(f"  def {item.name}({', '.join(args)}) -> {ret}")
                    if doc:
                        print(f"      # {doc[:70]}")
    print()
