//! What the chat panel asks of the live view.

use bsr_shell_core::json::Json;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChatTab {
    Chat,
    Queue,
    About,
}

/// Where a command's refusal shows, and its note on success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// The composer's error line.
    Composer,
    /// The Queue tab's box.
    Queue,
    /// The moderation drawer's note; refusals on the composer's line too.
    Tools,
    /// Only the asking editor's own line.
    Form,
}

/// The channel commands the panel sends (PROTOCOL 2.2-2.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChannelAction {
    Chat,
    Pin,
    Unpin,
    DeleteMessage,
    Timeout,
    Untimeout,
    Ban,
    Unban,
    SetRole,
    ChatSettings,
    ClearChat,
    CreatePoll,
    EndPoll,
    RevealQuiz,
    ResetQuizLeaderboard,
    RequestSettings,
    SetCommand,
    DeleteCommand,
    DeleteEmote,
    RenameEmote,
    SetAbout,
    Request,
    QueueNext,
    QueueDone,
    QueueMove,
    QueueRemove,
    QueueClear,
    QueueBlock,
    RequestBan,
    SongMessage,
}

impl ChannelAction {
    pub(crate) fn as_str(self) -> &'static str {
        use ChannelAction as A;
        match self {
            A::Chat => "chat",
            A::Pin => "pin",
            A::Unpin => "unpin",
            A::DeleteMessage => "deleteMessage",
            A::Timeout => "timeout",
            A::Untimeout => "untimeout",
            A::Ban => "ban",
            A::Unban => "unban",
            A::SetRole => "setRole",
            A::ChatSettings => "chatSettings",
            A::ClearChat => "clearChat",
            A::CreatePoll => "createPoll",
            A::EndPoll => "endPoll",
            A::RevealQuiz => "revealQuiz",
            A::ResetQuizLeaderboard => "resetQuizLeaderboard",
            A::RequestSettings => "requestSettings",
            A::SetCommand => "setCommand",
            A::DeleteCommand => "deleteCommand",
            A::DeleteEmote => "deleteEmote",
            A::RenameEmote => "renameEmote",
            A::SetAbout => "setAbout",
            A::Request => "request",
            A::QueueNext => "queueNext",
            A::QueueDone => "queueDone",
            A::QueueMove => "queueMove",
            A::QueueRemove => "queueRemove",
            A::QueueClear => "queueClear",
            A::QueueBlock => "queueBlock",
            A::RequestBan => "requestBan",
            A::SongMessage => "songMessage",
        }
    }

    /// The moderation list changes with it.
    pub(super) fn changes_mod_list(self) -> bool {
        use ChannelAction as A;
        matches!(
            self,
            A::Ban | A::Unban | A::Timeout | A::Untimeout | A::SetRole
        )
    }
}

#[derive(Clone, Debug)]
pub(crate) struct CommandRequest {
    /// Its outcome comes back under this number.
    pub(crate) ticket: Option<u64>,
    pub(crate) action: ChannelAction,
    pub(crate) fields: Vec<(String, Json)>,
    pub(crate) route: Route,
    /// Said on success.
    pub(crate) done: Option<String>,
}

impl CommandRequest {
    pub(crate) fn new(action: ChannelAction, fields: Vec<(String, Json)>, route: Route) -> Self {
        CommandRequest {
            ticket: None,
            action,
            fields,
            route,
            done: None,
        }
    }

    pub(crate) fn ticket(mut self, ticket: u64) -> Self {
        self.ticket = Some(ticket);
        self
    }

    pub(crate) fn done(mut self, text: String) -> Self {
        self.done = Some(text);
        self
    }
}

#[derive(Clone, Debug)]
pub(crate) enum LiveAction {
    Tab(ChatTab),
    ModDrawer,
    /// The quiz leaderboard shown or hidden.
    Board,
    /// The message list is scrolled to its end (or not).
    AtBottom(bool),
    Send {
        ticket: u64,
        fields: Vec<(String, Json)>,
    },
    Vote(Json),
    Command(CommandRequest),
    /// The `@` dropdown's query (None: closed).
    Chatters(Option<String>),
    PickEmoteFile,
    UploadEmote {
        code: String,
        global: bool,
    },
    ToolsNote(String),
    QueueNote(String),
}
