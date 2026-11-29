//! 生成 argon2id 哈希，输出到 stdout。
//!
//! 这个例子只有一个用途：**跨实现验证**。Rust 生成哈希，Python 验证，
//! 证明两种实现能共用同一份用户库。
//!
//! ```text
//! cd rust
//! cargo run -p chat-domain --example gen_hash -- "password123"
//! # 输出：$argon2id$v=19$m=65536,t=3,p=4$...
//! ```
//!
//! 然后在 server 目录里：
//!
//! ```text
//! python -c "from chatsrv.domain.identity.passwords import verify_password; \
//!            print(verify_password('password123', '<上一步输出的哈希>'))"
//! ```

use chat_domain::identity::passwords::hash_password;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("用法：gen_hash <password> [更多密码...]");
        std::process::exit(2);
    }

    for password in &args {
        // 每行一个哈希，密码原文不回显（避免进 shell 历史）
        println!("{}", hash_password(password));
    }
}
