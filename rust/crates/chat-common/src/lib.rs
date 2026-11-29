//! 配置、错误、序列化。所有层的公共依赖。
//!
//! 这个 crate 是四层结构里的「横切层」：不包含业务规则，但每一层都要用它。
//! 它不能依赖任何其他业务 crate——`chat-domain` 会依赖它，如果它反过来
//! 依赖领域层就成环了。

pub mod codes;
pub mod config;
pub mod errors;

pub use codes as error_codes;
pub use config::{Config, Limits};
pub use errors::{AppError, ErrorKind, Result};
