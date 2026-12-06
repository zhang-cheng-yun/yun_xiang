//! 接入层看到的依赖形状。
//!
//! 为什么不直接 import 组合根
//! --------------------------
//! 组合根（`chatsrv` 二进制）需要 import 所有层的具体实现来装配。如果接入层
//! 反过来 import 组合根，就形成了环，而且「接入层只能依赖能力层接口」这条
//! 规则会被打破（变成传递依赖了能力层实现）。
//!
//! 所以把「我需要什么」定义成一个结构体，由组合根填好传进来。

use std::sync::Arc;

use chat_application::attachment::UploadImage;
use chat_application::conversation::{
    CreateConversation, DissolveConversation, GetConversation, HideConversation, HideMessages,
    InviteMember, KickMember, LeaveConversation, ListConversations, RenameConversation, SetRole,
};
use chat_application::friendship::{
    AcceptFriendRequest, ListFriends, ListIncomingRequests, ListOutgoingRequests,
    RejectFriendRequest, RemoveFriend, SendFriendRequest, WithdrawFriendRequest,
};
use chat_application::identity::{
    CreateAgent, DeleteAgent, FindUserByHandle, ListOwnedAgents, Login, Logout, RegisterUser,
    ResetAgentToken, UpdateProfile, VerifyToken, WhoAmI,
};
use chat_application::interaction::{DispatchAction, GetMessageState};
use chat_application::messaging::{GetMessage, ListHistory, SendMessage};
use chat_application::preference::{
    DeletePreference, GetPreference, GetUserPreferencesForAgent, GrantPreference, ListGrants,
    ListPreferences, RevokePreference, SetPreference,
};
use chat_application::presence::{GetReadPositions, MarkRead, SendTyping};
use chat_application::richtext::PrepareRichMessage;
use chat_capability::{
    Clock, ConversationStore, EventBus, FileStore, FriendRequestStore, FriendshipStore, GrantStore,
    ConversationHideStore, IdGenerator, MessageStore, PreferenceStore, ReadStore, StateStore,
    TokenStore, UserStore,
};
use chat_common::Config;

use crate::connection_registry::ConnectionRegistry;
use crate::throttle::LoginThrottle;

/// 接入层需要的全部依赖。
///
/// 每加一个用例，这里加一行。代价很小，换来的是接入层和组合根之间没有
/// 编译期依赖。
#[derive(Clone)]
pub struct AppDeps {
    pub config: Config,
    pub clock: Arc<dyn Clock>,
    pub ids: Arc<dyn IdGenerator>,
    pub events: Arc<dyn EventBus>,
    /// 在线连接。WebSocket 推送用它找人。
    pub connections: ConnectionRegistry,

    /// 登录失败限速。按用户名记失败次数，见 `throttle.rs`。
    pub login_throttle: Arc<LoginThrottle>,

    pub users: Arc<dyn UserStore>,
    pub tokens: Arc<dyn TokenStore>,
    pub conversations: Arc<dyn ConversationStore>,
    pub messages: Arc<dyn MessageStore>,
    pub states: Arc<dyn StateStore>,
    pub preferences: Arc<dyn PreferenceStore>,
    pub grants: Arc<dyn GrantStore>,
    pub reads: Arc<dyn ReadStore>,
    pub conversation_hides: Arc<dyn ConversationHideStore>,
    pub friendships: Arc<dyn FriendshipStore>,
    pub friend_requests: Arc<dyn FriendRequestStore>,
    pub files: Arc<dyn FileStore>,

    pub register_user: Arc<RegisterUser>,
    pub login: Arc<Login>,
    pub logout: Arc<Logout>,
    pub verify_token: Arc<VerifyToken>,
    pub whoami: Arc<WhoAmI>,
    pub update_profile: Arc<UpdateProfile>,
    pub find_user_by_handle: Arc<FindUserByHandle>,
    pub create_agent: Arc<CreateAgent>,
    pub list_owned_agents: Arc<ListOwnedAgents>,
    pub reset_agent_token: Arc<ResetAgentToken>,
    pub delete_agent: Arc<DeleteAgent>,

    pub create_conversation: Arc<CreateConversation>,
    pub invite_member: Arc<InviteMember>,
    pub list_conversations: Arc<ListConversations>,
    pub get_conversation: Arc<GetConversation>,
    pub leave_conversation: Arc<LeaveConversation>,
    pub kick_member: Arc<KickMember>,
    pub dissolve_conversation: Arc<DissolveConversation>,
    pub rename_conversation: Arc<RenameConversation>,
    pub set_role: Arc<SetRole>,
    pub hide_messages: Arc<HideMessages>,
    pub hide_conversation: Arc<HideConversation>,

    pub send_message: Arc<SendMessage>,
    pub list_history: Arc<ListHistory>,
    pub get_message: Arc<GetMessage>,
    pub prepare_rich_message: Arc<PrepareRichMessage>,
    pub dispatch_action: Arc<DispatchAction>,
    pub get_message_state: Arc<GetMessageState>,

    pub list_preferences: Arc<ListPreferences>,
    pub get_preference: Arc<GetPreference>,
    pub set_preference: Arc<SetPreference>,
    pub delete_preference: Arc<DeletePreference>,
    pub list_grants: Arc<ListGrants>,
    pub grant_preference: Arc<GrantPreference>,
    pub revoke_preference: Arc<RevokePreference>,
    pub get_user_preferences_for_agent: Arc<GetUserPreferencesForAgent>,

    pub mark_read: Arc<MarkRead>,
    pub send_typing: Arc<SendTyping>,
    pub get_read_positions: Arc<GetReadPositions>,

    pub list_friends: Arc<ListFriends>,
    pub list_incoming_requests: Arc<ListIncomingRequests>,
    pub list_outgoing_requests: Arc<ListOutgoingRequests>,
    pub send_friend_request: Arc<SendFriendRequest>,
    pub accept_friend_request: Arc<AcceptFriendRequest>,
    pub reject_friend_request: Arc<RejectFriendRequest>,
    pub withdraw_friend_request: Arc<WithdrawFriendRequest>,
    pub remove_friend: Arc<RemoveFriend>,

    pub upload_image: Arc<UploadImage>,
}
