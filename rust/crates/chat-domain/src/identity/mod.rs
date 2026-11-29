//! 身份模块：数据形状、校验规则、密码哈希、token。

pub mod models;
pub mod passwords;
pub mod rules;
pub mod tokens;

pub use models::{OwnerType, TokenClaims, TokenScope, User, UserKind};
pub use rules::{normalize_handle, validate_display_name, validate_handle, validate_password};
pub use tokens::{hash_token, is_expired, new_raw_token};
