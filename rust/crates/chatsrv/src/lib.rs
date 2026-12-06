//! 组合根。
//!
//! 这是唯一允许「同时看到所有层」的地方：它读配置、建数据库、装配 store
//! 和用例、起 HTTP 服务。其它模块都不能 import 这里——它们只看到接口。

pub mod system;

use std::sync::Arc;

use chat_adapter_http::deps::AppDeps;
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
use chat_capability::BroadcastEventBus;
use chat_common::errors::Result;
use chat_common::Config;
use chat_store_sqlite::conversation_hide_store::SqliteConversationHideStore;
use chat_store_sqlite::conversation_store::SqliteConversationStore;
use chat_store_sqlite::database::Database;
use chat_store_sqlite::file_store::SqliteFileStore;
use chat_store_sqlite::friend_request_store::SqliteFriendRequestStore;
use chat_store_sqlite::friendship_store::SqliteFriendshipStore;
use chat_store_sqlite::grant_store::SqliteGrantStore;
use chat_store_sqlite::message_store::SqliteMessageStore;
use chat_store_sqlite::preference_store::SqlitePreferenceStore;
use chat_store_sqlite::read_store::SqliteReadStore;
use chat_store_sqlite::state_store::SqliteStateStore;
use chat_store_sqlite::token_store::SqliteTokenStore;
use chat_store_sqlite::user_store::SqliteUserStore;

/// 装配结果。
pub struct Container {
    pub deps: AppDeps,
}

/// 按配置装配整套依赖。
pub async fn build(config: Config) -> Result<Container> {
    config
        .ensure_dirs()
        .map_err(|e| chat_store_sqlite::database::storage_error("创建数据目录", e))?;

    let db = Database::open(config.database_path()).await?;
    let pool = db.pool().clone();

    let clock: Arc<dyn chat_capability::Clock> = Arc::new(system::clock::SystemClock::new());
    let ids: Arc<dyn chat_capability::IdGenerator> = Arc::new(system::ids::UlidGenerator::new());
    let events: Arc<dyn chat_capability::EventBus> =
        Arc::new(BroadcastEventBus::with_default_capacity());

    let users = Arc::new(SqliteUserStore::new(pool.clone()));
    let tokens = Arc::new(SqliteTokenStore::new(
        pool.clone(),
        clock.clone(),
        ids.clone(),
    ));
    let conversations = Arc::new(SqliteConversationStore::new(pool.clone()));
    let messages = Arc::new(SqliteMessageStore::new(pool.clone()));
    let states = Arc::new(SqliteStateStore::new(pool.clone()));
    let preferences = Arc::new(SqlitePreferenceStore::new(pool.clone()));
    let grants = Arc::new(SqliteGrantStore::new(pool.clone()));
    let reads = Arc::new(SqliteReadStore::new(pool.clone()));
    let conversation_hides = Arc::new(SqliteConversationHideStore::new(pool.clone()));
    let friendships = Arc::new(SqliteFriendshipStore::new(pool.clone()));
    let friend_requests = Arc::new(SqliteFriendRequestStore::new(pool.clone()));
    let files = Arc::new(SqliteFileStore::new(
        pool.clone(),
        config.data_dir.join("files"),
    ));

    let limits = config.limits.clone();

    let connections = chat_adapter_http::ConnectionRegistry::new();

    let deps = AppDeps {
        config: config.clone(),
        connections: connections.clone(),
        login_throttle: Arc::new(chat_adapter_http::throttle::LoginThrottle::new()),
        clock: clock.clone(),
        ids: ids.clone(),
        events: events.clone(),

        users: users.clone(),
        tokens: tokens.clone(),
        conversations: conversations.clone(),
        messages: messages.clone(),
        states: states.clone(),
        preferences: preferences.clone(),
        grants: grants.clone(),
        reads: reads.clone(),
        conversation_hides: conversation_hides.clone(),
        friendships: friendships.clone(),
        friend_requests: friend_requests.clone(),
        files: files.clone(),

        register_user: Arc::new(RegisterUser::new(
            users.clone(),
            ids.clone(),
            clock.clone(),
            config.allow_open_registration,
        )),
        login: Arc::new(Login::new(
            users.clone(),
            tokens.clone(),
            clock.clone(),
            config.token_ttl_seconds,
        )),
        logout: Arc::new(Logout::new(tokens.clone())),
        verify_token: Arc::new(VerifyToken::new(tokens.clone(), clock.clone())),
        whoami: Arc::new(WhoAmI::new(users.clone())),
        update_profile: Arc::new(UpdateProfile::new(users.clone())),
        find_user_by_handle: Arc::new(FindUserByHandle::new(users.clone())),
        create_agent: Arc::new(CreateAgent::new(
            users.clone(),
            tokens.clone(),
            ids.clone(),
            clock.clone(),
            limits.clone(),
        )),
        list_owned_agents: Arc::new(ListOwnedAgents::new(users.clone())),
        reset_agent_token: Arc::new(ResetAgentToken::new(users.clone(), tokens.clone())),
        delete_agent: Arc::new(DeleteAgent::new(
            users.clone(),
            tokens.clone(),
            clock.clone(),
        )),

        create_conversation: Arc::new(CreateConversation::new(
            conversations.clone(),
            users.clone(),
            friendships.clone(),
            ids.clone(),
            clock.clone(),
            events.clone(),
        )),
        invite_member: Arc::new(InviteMember::new(
            conversations.clone(),
            users.clone(),
            clock.clone(),
            events.clone(),
        )),
        list_conversations: Arc::new(ListConversations::new(
            conversations.clone(),
            users.clone(),
            messages.clone(),
            reads.clone(),
            conversation_hides.clone(),
        )),
        hide_messages: Arc::new(HideMessages::new(
            conversations.clone(),
            messages.clone(),
            conversation_hides.clone(),
        )),
        hide_conversation: Arc::new(HideConversation::new(
            conversations.clone(),
            conversation_hides.clone(),
        )),
        get_conversation: Arc::new(GetConversation::new(conversations.clone(), users.clone())),
        leave_conversation: Arc::new(LeaveConversation::new(
            conversations.clone(),
            clock.clone(),
            events.clone(),
        )),
        kick_member: Arc::new(KickMember::new(
            conversations.clone(),
            clock.clone(),
            events.clone(),
        )),
        dissolve_conversation: Arc::new(DissolveConversation::new(
            conversations.clone(),
            clock.clone(),
            events.clone(),
        )),
        rename_conversation: Arc::new(RenameConversation::new(
            conversations.clone(),
            events.clone(),
        )),
        set_role: Arc::new(SetRole::new(conversations.clone(), events.clone())),

        send_message: Arc::new(SendMessage::new(
            conversations.clone(),
            messages.clone(),
            files.clone(),
            ids.clone(),
            clock.clone(),
            events.clone(),
            limits.clone(),
        )),
        list_history: Arc::new(ListHistory::new(
            conversations.clone(),
            messages.clone(),
            states.clone(),
            conversation_hides.clone(),
            limits.clone(),
        )),
        get_message: Arc::new(GetMessage::new(
            conversations.clone(),
            messages.clone(),
            states.clone(),
        )),
        prepare_rich_message: Arc::new(PrepareRichMessage::new(limits.clone())),
        dispatch_action: Arc::new(DispatchAction::new(
            conversations.clone(),
            messages.clone(),
            states.clone(),
            events.clone(),
            clock.clone(),
        )),
        get_message_state: Arc::new(GetMessageState::new(
            conversations.clone(),
            messages.clone(),
            states.clone(),
        )),

        list_preferences: Arc::new(ListPreferences::new(preferences.clone())),
        get_preference: Arc::new(GetPreference::new(preferences.clone())),
        set_preference: Arc::new(SetPreference::new(preferences.clone(), clock.clone())),
        delete_preference: Arc::new(DeletePreference::new(preferences.clone())),
        list_grants: Arc::new(ListGrants::new(grants.clone())),
        grant_preference: Arc::new(GrantPreference::new(
            grants.clone(),
            users.clone(),
            clock.clone(),
        )),
        revoke_preference: Arc::new(RevokePreference::new(grants.clone())),
        get_user_preferences_for_agent: Arc::new(GetUserPreferencesForAgent::new(
            preferences.clone(),
            grants.clone(),
        )),

        mark_read: Arc::new(MarkRead::new(
            conversations.clone(),
            reads.clone(),
            clock.clone(),
            events.clone(),
        )),
        send_typing: Arc::new(SendTyping::new(conversations.clone(), events.clone())),
        get_read_positions: Arc::new(GetReadPositions::new(conversations.clone(), reads.clone())),

        list_friends: Arc::new(ListFriends::new(friendships.clone(), users.clone())),
        list_incoming_requests: Arc::new(ListIncomingRequests::new(
            friend_requests.clone(),
            users.clone(),
        )),
        list_outgoing_requests: Arc::new(ListOutgoingRequests::new(
            friend_requests.clone(),
            users.clone(),
        )),
        send_friend_request: Arc::new(SendFriendRequest::new(
            friend_requests.clone(),
            friendships.clone(),
            users.clone(),
            clock.clone(),
            events.clone(),
            ids.clone(),
        )),
        accept_friend_request: Arc::new(AcceptFriendRequest::new(
            friend_requests.clone(),
            friendships.clone(),
            users.clone(),
            clock.clone(),
            events.clone(),
        )),
        reject_friend_request: Arc::new(RejectFriendRequest::new(
            friend_requests.clone(),
            clock.clone(),
            events.clone(),
        )),
        withdraw_friend_request: Arc::new(WithdrawFriendRequest::new(
            friend_requests.clone(),
            clock.clone(),
        )),
        remove_friend: Arc::new(RemoveFriend::new(friendships.clone(), events.clone())),

        upload_image: Arc::new(UploadImage::new(files.clone(), ids.clone(), limits.clone())),
    };

    Ok(Container { deps })
}
