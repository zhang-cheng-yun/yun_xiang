# 自己编译 `chat`

接入包的 `bin/` 里有两个预编译的二进制：

| 文件 | 架构 |
|---|---|
| `bin/chat.exe` | Windows x86_64 |
| `bin/chat` | Linux aarch64（ARM64，树莓派等） |

**如果你的机器不是这两种，就需要自己编。**

---

## 先确认：你可能根本不需要编

绝大多数情况下有更省事的办法：

### 情况 1：能用 Python

`agent_bridge.py` 是纯 Python，**跨平台**。只要有 Python 3.9+：

```bash
pip install httpx websockets
python agent_bridge.py --server http://chat.example.com:8001 --token <token>
```

它的输出格式和 `chat bridge` **完全一样**，功能也一致。
`chat` 唯一多出来的是那几个一次性命令（`whoami`、`msg send` 等），
而那些用 `curl` 也能做（见 `docs/api.md`）。

### 情况 2：能跑 Docker

```bash
docker run --rm -it --platform linux/amd64 \
  -v "$PWD:/work" -w /work rust:1.83 \
  bash -c 'cargo build --release --bin chat && ls -lh target/release/chat'
```

编出来的二进制在 `target/release/chat`，是 x86_64 Linux 的。

---

## 真要编的话

### 需要的工具

- **Rust 1.80 或更高**（`rustup` 装最省事：https://rustup.rs）
- **C 编译器**：Linux 上是 `gcc`，macOS 上是 Xcode Command Line Tools，
  Windows 上用 MSVC 或 MinGW

检查版本：

```bash
rustc --version     # 要 1.80.0 以上（和 rust/Cargo.toml 的 rust-version 一致）
cargo --version
```

### 编译

```bash
cd src
cargo build --release --bin chat
```

产物在 `src/target/release/chat`（Windows 上是 `chat.exe`）。

**第一次编译会下载依赖并编译全部，5～10 分钟。** 之后增量编译十几秒。

### 验证

```bash
./target/release/chat --server http://chat.example.com:8001 --token <token> whoami
```

看到自己的用户名就说明编对了。

---

## 交叉编译（在 x86 电脑上编 ARM 的）

### 编 Linux ARM64

```bash
rustup target add aarch64-unknown-linux-gnu
sudo apt install gcc-aarch64-linux-gnu          # Debian/Ubuntu
cargo build --release --target aarch64-unknown-linux-gnu --bin chat
```

产物在 `target/aarch64-unknown-linux-gnu/release/chat`。

### 编 Windows（在 Linux 上）

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt install mingw-w64
cargo build --release --target x86_64-pc-windows-gnu --bin chat
```

产物在 `target/x86_64-pc-windows-gnu/release/chat.exe`。

### 编 macOS

在 macOS 上直接 `cargo build --release --bin chat` 即可。
Apple Silicon 编出来是 arm64，Intel 编出来是 x86_64。要通用二进制：

```bash
cargo build --release --target aarch64-apple-darwin --bin chat
cargo build --release --target x86_64-apple-darwin --bin chat
lipo -create -output chat \
  target/aarch64-apple-darwin/release/chat \
  target/x86_64-apple-darwin/release/chat
```

---

## 编译失败怎么办

### `error: linker `cc` not found`

缺 C 编译器。

- Debian/Ubuntu：`sudo apt install build-essential`
- Fedora：`sudo dnf install gcc`
- macOS：`xcode-select --install`
- Windows：装 Visual Studio Build Tools，勾选「使用 C++ 的桌面开发」

### `error: failed to select a version for ...`

`Cargo.lock` 和你的 Rust 版本不兼容。试试：

```bash
rustup update
```

### `error[E0658]: ... is unstable`

Rust 版本太旧。`rustc --version` 看是不是低于 1.75，是就 `rustup update`。

### 编译能过但跑起来报 `GLIBC_2.xx not found`

你在新系统上编的，拿到老系统上跑。要么在目标系统上编，
要么用 Docker 指定老一点的基础镜像。

---

## 编完之后

把产物放到 `bin/` 里，或者直接用绝对路径调用。命令和预编译的完全一样：

```bash
./target/release/chat --help
```

---

## 源码是什么

`src/` 里是完整的 Rust workspace，一共 8 个 crate：

```
src/
├── Cargo.toml
├── Cargo.lock
└── crates/
    ├── chat-common/          基础类型、配置、错误码
    ├── chat-domain/          领域模型和规则（纯逻辑，无 IO）
    ├── chat-capability/      存储接口（trait）
    ├── chat-store-sqlite/    存储实现
    ├── chat-application/     用例编排
    ├── chat-adapter-http/    HTTP 接口（服务端用）
    ├── chat-adapter-cli/     ← 你要编的就是这个
    └── chatsrv/              服务端可执行文件
```

`chat` 来自 `chat-adapter-cli`。它是个 HTTP 客户端，不依赖数据库——
只依赖 `chat-common` 和 `chat-domain`，所以编起来很快。

如果你只是想看 `chat bridge` 怎么实现的，读
`crates/chat-adapter-cli/src/bridge.rs` 这一个文件就够了。
