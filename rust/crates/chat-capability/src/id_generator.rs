//! 标识符生成。

/// 生成新的、全局不重复的标识符。
///
/// 抽成 trait 是为了让测试能用可预测的序列（`id-1`, `id-2`, ...），
/// 否则测试断言里全是随机 ULID，读起来很费劲。
///
/// 方法名是 `generate` 而不是 `new`：Rust 里 `new` 约定是「无参、返回 Self
/// 的构造器」，写成 `new(&self) -> String` 会被 clippy 判为命名误导。
pub trait IdGenerator: Send + Sync {
    fn generate(&self) -> String;
}
