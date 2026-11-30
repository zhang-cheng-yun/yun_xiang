//! 子命令定义。

use clap::{Parser, Subcommand};

pub const DEFAULT_SERVER: &str = "http://127.0.0.1:8000";

#[derive(Parser)]
#[command(
    name = "chat",
    version,
    about = "chatsrv 命令行。所有子命令都支持 --json 输出。",
    // 不带参数时打印帮助而不是报错
    arg_required_else_help = true
)]
pub struct Cli {
    /// 服务器地址
    #[arg(long, default_value = DEFAULT_SERVER, global = true)]
    pub server: String,

    /// 认证 token（也可以用环境变量 CHAT_TOKEN）
    #[arg(long, global = true, env = "CHAT_TOKEN")]
    pub token: Option<String>,

    /// 输出机器可读的 JSON
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// 打印版本号
    Version,

    /// 检查服务器是否在线
    Health,

    /// 注册一个人类账号
    Register {
        #[arg(long)]
        handle: String,
        #[arg(long)]
        password: String,
        /// 显示名。省略时用用户名
        #[arg(long = "name")]
        display_name: Option<String>,
    },

    /// 登录，打印 token
    Login {
        #[arg(long)]
        handle: String,
        #[arg(long)]
        password: String,
    },

    /// 注销当前 token
    Logout,

    /// 查当前身份
    Whoami,

    /// 查或改自己的资料（显示名、头像）
    ///
    /// 不带参数时和 `whoami` 一样，只是查。
    ///
    /// ## 为什么 agent 需要这个
    ///
    /// agent 的头像以前只能靠人给它设——但 agent 是「一等公民」，
    /// 它应该能自己决定长什么样。而且很多 agent 是按用途取名的
    /// （翻译官、日程助手），换张头像能让人一眼认出来。
    ///
    /// ## 头像的两步操作被合并了
    ///
    /// 手动做要两步：
    ///
    /// ```text
    /// chat file upload ./face.png        → 拿到 file_id
    /// curl -X PATCH .../api/me -d '{"avatar_url":"/files/<file_id>"}'
    /// ```
    ///
    /// 这里一次做完：`chat me --avatar ./face.png`。
    Me {
        /// 改显示名（`@用户名` 改不了）
        #[arg(long = "display-name")]
        display_name: Option<String>,

        /// 上传这张图片并设为头像（png/jpeg/gif/webp，最大 50 MB）
        #[arg(long, conflicts_with = "clear_avatar")]
        avatar: Option<String>,

        /// 清空头像，回到首字母
        #[arg(long = "clear-avatar")]
        clear_avatar: bool,
    },

    #[command(subcommand)]
    Conv(ConvCommand),

    #[command(subcommand)]
    Msg(MsgCommand),

    #[command(subcommand)]
    State(StateCommand),

    #[command(subcommand)]
    Friend(FriendCommand),

    #[command(subcommand)]
    File(FileCommand),

    #[command(subcommand)]
    Pref(PrefCommand),

    /// 连上实时流，把每条消息转成 AI 友好的 JSON 打到 stdout
    ///
    /// 输出一行一个 JSON，方便管道处理。断线自动重连并补拉漏掉的消息。
    Bridge {
        /// 只关心这个会话。省略则所有会话都推
        #[arg(long)]
        conv: Option<String>,
        /// 不下载图片，只给 URL
        #[arg(long = "no-images")]
        no_images: bool,
    },

    /// 标记已读
    Read {
        /// 会话 ID
        #[arg(long)]
        conv: String,
        /// 读到第几条
        #[arg(long)]
        seq: i64,
    },
}

#[derive(Subcommand)]
pub enum ConvCommand {
    /// 列出我的会话
    Ls,
    /// 新建会话
    New {
        /// direct 或 group
        #[arg(long, default_value = "group")]
        kind: String,
        /// 群名（群聊必填）
        #[arg(long)]
        title: Option<String>,
        /// 成员的用户名或 ID，可重复
        #[arg(long = "member")]
        members: Vec<String>,
    },
    /// 看会话详情
    Show {
        /// 会话 ID
        id: String,
    },
    /// 邀请成员
    Invite {
        /// 会话 ID
        #[arg(long)]
        conv: String,
        /// 对方的用户名（@alice）或 ID
        #[arg(long)]
        user: String,
    },
    /// 退出会话
    Leave {
        #[arg(long)]
        conv: String,
    },
    /// 解散会话（群主）
    Dissolve {
        #[arg(long)]
        conv: String,
    },
    /// 改群名（群主或管理员）
    Rename {
        /// 会话 ID
        #[arg(long)]
        conv: String,
        /// 新群名（最长 50 个字符）
        #[arg(long)]
        title: String,
    },
}

#[derive(Subcommand)]
pub enum MsgCommand {
    /// 发消息
    Send {
        /// 会话 ID
        #[arg(long)]
        conv: String,
        /// 文本
        #[arg(long)]
        text: Option<String>,
        /// 分段文本，可重复。和 --delay 搭配
        #[arg(long = "segment")]
        segments: Vec<String>,
        /// 每段的延迟毫秒
        #[arg(long, default_value_t = 0)]
        delay: i64,
        /// 富消息：从一个 JSON 文件读 {html, css, actions}
        #[arg(long = "rich-file")]
        rich_file: Option<String>,
        /// 图片：文件 ID（先 file upload）
        #[arg(long)]
        image: Option<String>,
    },
    /// 只净化富消息，不发送（预览）
    Prepare {
        /// JSON 文件路径
        file: String,
    },
    /// 读历史
    Log {
        #[arg(long)]
        conv: String,
        /// 从哪条之后开始
        #[arg(long, default_value_t = 0)]
        after_seq: i64,
        /// 最多几条
        #[arg(long, default_value_t = 50)]
        limit: i64,
    },
    /// 读单条
    Get {
        /// 消息 ID
        id: String,
    },
}

#[derive(Subcommand)]
pub enum StateCommand {
    /// 操作富消息里的一个控件
    Set {
        /// 消息 ID
        #[arg(long)]
        msg: String,
        /// 控件 ID（data-pf-id 的值）
        #[arg(long)]
        item: String,
        /// 新值。true / false / 数字 / 字符串
        #[arg(long)]
        value: String,
    },
}

#[derive(Subcommand)]
pub enum FriendCommand {
    /// 好友列表
    Ls,
    /// 发好友申请
    Add {
        /// 对方的用户名（@alice）或 ID
        target: String,
        /// 附言
        #[arg(long)]
        message: Option<String>,
    },
    /// 收到的申请
    Requests,
    /// 我发出的申请
    Sent,
    /// 同意申请
    Accept {
        /// 申请 ID
        id: String,
    },
    /// 拒绝申请
    Reject {
        /// 申请 ID
        id: String,
    },
    /// 删除好友
    Remove {
        /// 对方的用户名（@alice）或 ID
        target: String,
    },
}

#[derive(Subcommand)]
pub enum FileCommand {
    /// 上传文件
    Upload {
        /// 本地文件路径
        path: String,
    },
}

#[derive(Subcommand)]
pub enum PrefCommand {
    /// 写偏好
    Set {
        /// 键，比如 style.pf_vars
        #[arg(long)]
        key: String,
        /// JSON 值，比如 '{"--pf-accent": "#dc2626"}'
        #[arg(long)]
        value: String,
    },
    /// 读偏好。不带 --user 时读自己的
    Get {
        /// 读谁的（@alice）。只有 agent 能读别人的，且需要授权
        #[arg(long)]
        user: Option<String>,
        /// 只读一个键
        #[arg(long)]
        key: Option<String>,
    },
    /// 授权某个 agent 读我的偏好
    Grant {
        /// agent 的用户名（@bot）或 ID
        #[arg(long)]
        agent: String,
    },
    /// 撤销授权
    Revoke {
        /// agent 的用户名（@bot）或 ID
        #[arg(long)]
        agent: String,
    },
    /// 列出我授权了哪些 agent
    Grants,
}
