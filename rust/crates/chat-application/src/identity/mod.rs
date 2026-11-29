//! 身份相关的用例。
//!
//! 每个用例是一个 struct：构造时注入依赖，调用时只接收业务参数。
//!
//! 为什么写成 struct 而不是函数
//! ---------------------------
//! 依赖（存储、时钟、ID 生成器）只在构造时传一次。如果写成函数，每个调用点
//! 都要传四个参数，接入层会变得很啰嗦。
//!
//! 为什么用例里不写 SQL、不碰 HTTP
//! ------------------------------
//! 这是层规则。用例只做编排：调领域规则、调能力接口。这样 CLI 和 HTTP 两个
//! 通道可以复用同一段逻辑，不会出现「网页能做的事命令行走不通」。

pub mod services;

pub use services::{
    CreateAgent, CreateAgentResult, DeleteAgent, FindUserByHandle, ListOwnedAgents, Login,
    LoginResult, Logout, RegisterUser, ResetAgentToken, UpdateProfile, UpdateProfileInput,
    VerifyToken, WhoAmI,
};
