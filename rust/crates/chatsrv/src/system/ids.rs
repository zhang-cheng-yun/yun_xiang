//! ID 生成。

use std::sync::Mutex;

use chat_capability::IdGenerator;

/// ULID 生成器。
///
/// 为什么用 ULID 而不是 UUID v4：ULID 前 48 位是毫秒时间戳，所以按字典序
/// 排列就是按创建时间排列。数据库主键是 TEXT，用 ULID 之后「按 ID 排序」
/// 等价于「按时间排序」，不需要额外的索引列。
///
/// 用 `Mutex` 包住是因为 `ulid::Ulid::new()` 内部会读时钟，同一毫秒内连续
/// 生成时它会递增随机部分——但这不是线程安全的，所以外部要串行化。
pub struct UlidGenerator {
    lock: Mutex<()>,
}

impl UlidGenerator {
    pub fn new() -> Self {
        Self {
            lock: Mutex::new(()),
        }
    }
}

impl Default for UlidGenerator {
    fn default() -> Self {
        Self::new()
    }
}

impl IdGenerator for UlidGenerator {
    fn generate(&self) -> String {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        ulid::Ulid::new().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_26_chars_uppercase() {
        let gen = UlidGenerator::new();
        let id = gen.generate();
        assert_eq!(id.len(), 26, "实际：{id}");
        assert!(id
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
    }

    #[test]
    fn ids_are_unique_under_concurrency() {
        let gen = std::sync::Arc::new(UlidGenerator::new());
        let mut handles = Vec::new();
        for _ in 0..8 {
            let gen = gen.clone();
            handles.push(std::thread::spawn(move || {
                (0..100).map(|_| gen.generate()).collect::<Vec<_>>()
            }));
        }

        let mut all = HashSet::new();
        for h in handles {
            for id in h.join().unwrap() {
                assert!(all.insert(id.clone()), "重复的 ID：{id}");
            }
        }
        assert_eq!(all.len(), 800);
    }

    #[test]
    fn ids_sort_by_creation_time() {
        // ULID 的字典序 = 时间序
        let gen = UlidGenerator::new();
        let a = gen.generate();
        std::thread::sleep(std::time::Duration::from_millis(3));
        let b = gen.generate();
        assert!(a < b, "{a} 应该排在 {b} 前面");
    }
}
