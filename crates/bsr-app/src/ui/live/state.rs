//! The chat panel's own state between frames: the composer (its text, reply, picked names, dropdown), the open menu,
//! the editors' fields, the commands awaiting their outcome, the list's scroll; and the --ui-script steps that act on
//! it (`live:<step>`).

use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use std::time::Instant;

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::compose::{ComposeContext, Picked};
use bsr_shell_live::chat::tools::CommandForm;
use bsr_shell_live::chat::ChatUser;

/// The message a reply answers.
#[derive(Clone, Debug)]
pub(super) struct ReplyTarget {
    pub(super) id: Json,
    pub(super) name: String,
    pub(super) text: String,
}

/// What follows a command's success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reaction {
    Sent,
    CommandSaved,
    PollCreated,
    AboutSaved,
    Requested,
}

#[derive(Clone, Debug)]
pub(super) enum MenuKind {
    /// A name's menu: the message it was clicked in.
    User {
        user: ChatUser,
        reply: ReplyTarget,
    },
    Timeout(ChatUser),
    Reveal,
    Queue(Json),
}

#[derive(Clone, Debug)]
pub(super) struct OpenMenu {
    pub(super) at: egui::Pos2,
    pub(super) kind: MenuKind,
    /// The pass it opened in: that pass's click is the one that opened it.
    pub(super) pass: u64,
}

#[derive(Clone, Debug)]
pub(super) struct PollForm {
    pub(super) quiz: bool,
    pub(super) question: String,
    pub(super) options: [String; 5],
    pub(super) correct: Option<usize>,
    pub(super) duration: usize,
    pub(super) hide_votes: bool,
    pub(super) reveal: usize,
}

impl Default for PollForm {
    fn default() -> PollForm {
        PollForm {
            quiz: false,
            question: String::new(),
            options: Default::default(),
            correct: None,
            duration: 1,
            hide_votes: true,
            reveal: 2,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct CommandEditor {
    /// An existing command's name can't change.
    pub(super) existing: bool,
    pub(super) form: CommandForm,
    pub(super) error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct AboutEditor {
    pub(super) description: String,
    pub(super) links: Vec<(String, String)>,
    pub(super) error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Rename {
    pub(super) code: String,
    pub(super) new_code: String,
    pub(super) global: bool,
}

#[derive(Clone, Debug)]
pub(super) struct QueueNotePrompt {
    pub(super) id: Json,
    pub(super) song: String,
    pub(super) text: String,
}

/// The message list's scroll.
#[derive(Default)]
pub(super) struct ListScroll {
    /// The messages' height last frame (they sit at the list's bottom while shorter than it).
    pub(super) content_h: f32,
    pub(super) at_bottom: bool,
    pub(super) to_bottom: bool,
    pub(super) to_top: bool,
}

pub(crate) struct ChatUi {
    pub(super) text: String,
    /// The caret, in chars.
    pub(super) caret: usize,
    pub(super) reply_to: Option<ReplyTarget>,
    pub(super) picked: Vec<Picked>,
    /// What the caret is in while the dropdown is open.
    pub(super) drop: Option<ComposeContext>,
    pub(super) drop_at: usize,
    /// The text and caret the dropdown last followed (it changes with them only).
    pub(super) drop_seen: (String, usize),
    /// The `@` query last asked for (None: closed).
    pub(super) asked: Option<String>,
    pub(super) picker_open: bool,
    pub(super) menu: Option<OpenMenu>,
    pub(super) focus: bool,
    pub(super) caret_to: Option<usize>,
    pub(super) awaiting: Vec<(u64, Reaction)>,
    pub(super) next_ticket: u64,
    pub(super) poll_collapsed: Option<bool>,
    pub(super) history_open: bool,
    pub(super) queue_key: String,
    pub(super) queue_difficulty: usize,
    pub(super) queue_busy: bool,
    pub(super) poll_form: Option<PollForm>,
    pub(super) command_form: Option<CommandEditor>,
    pub(super) about_form: Option<AboutEditor>,
    pub(super) upload_code: String,
    pub(super) upload_global: bool,
    pub(super) rename: Option<Rename>,
    pub(super) queue_note: Option<QueueNotePrompt>,
    pub(super) armed: HashSet<String>,
    pub(super) slow_mode: Option<f64>,
    pub(super) numbers: HashMap<&'static str, String>,
    pub(super) select_open: Option<String>,
    pub(super) list: ListScroll,
    /// The moderation drawer's height last frame.
    pub(super) drawer_h: f32,
    /// The tab drawn last frame.
    pub(super) tab: Option<crate::app::live::ChatTab>,
    pub(super) shown: bool,
    pub(super) actions_for: Option<usize>,
    pub(super) script: Vec<LiveScript>,
    pub(super) started: Instant,
}

impl Default for ChatUi {
    fn default() -> ChatUi {
        ChatUi {
            text: String::new(),
            caret: 0,
            reply_to: None,
            picked: Vec::new(),
            drop: None,
            drop_at: 0,
            drop_seen: (String::new(), 0),
            asked: None,
            picker_open: false,
            menu: None,
            focus: false,
            caret_to: None,
            awaiting: Vec::new(),
            next_ticket: 1,
            poll_collapsed: None,
            history_open: false,
            queue_key: String::new(),
            queue_difficulty: 0,
            queue_busy: false,
            poll_form: None,
            command_form: None,
            about_form: None,
            upload_code: String::new(),
            upload_global: false,
            rename: None,
            queue_note: None,
            armed: HashSet::new(),
            slow_mode: None,
            numbers: HashMap::new(),
            select_open: None,
            list: ListScroll {
                at_bottom: true,
                ..ListScroll::default()
            },
            drawer_h: 0.0,
            tab: None,
            shown: false,
            actions_for: None,
            script: Vec::new(),
            started: Instant::now(),
        }
    }
}

impl ChatUi {
    pub(super) fn ticket(&mut self, reaction: Reaction) -> u64 {
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        self.awaiting.push((ticket, reaction));
        ticket
    }

    /// The composer emptied after a send.
    pub(super) fn sent(&mut self) {
        self.text.clear();
        self.caret = 0;
        self.reply_to = None;
        self.picked.clear();
    }
}

/// --ui-script `live:<step>` steps for what a pointer would do in the chat panel.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LiveScript {
    /// The composer's text, the caret at its end.
    Type(String),
    Send,
    /// Chat, queue, about.
    Tab(String),
    Drawer,
    Picker,
    /// The n-th option of the poll.
    Vote(usize),
    /// The n-th shown message's actions.
    Actions(usize),
    /// The n-th shown message's name menu.
    User(usize),
    /// The open menu closed.
    CloseMenu,
    Reply(usize),
    /// The dropdown's n-th item picked.
    Pick(usize),
    PollForm,
    CommandForm,
    AboutForm,
    Board,
    /// The message list scrolled to its top.
    ScrollUp,
}

impl FromStr for LiveScript {
    type Err = ();

    fn from_str(text: &str) -> Result<LiveScript, ()> {
        let (name, arg) = text.split_once(':').unwrap_or((text, ""));
        let n = || arg.parse::<usize>().map_err(|_| ());
        Ok(match name {
            "type" => LiveScript::Type(arg.to_owned()),
            "send" => LiveScript::Send,
            "tab" => LiveScript::Tab(arg.to_owned()),
            "mod" => LiveScript::Drawer,
            "picker" => LiveScript::Picker,
            "vote" => LiveScript::Vote(n()?),
            "actions" => LiveScript::Actions(n()?),
            "user" => LiveScript::User(n()?),
            "close" => LiveScript::CloseMenu,
            "reply" => LiveScript::Reply(n()?),
            "pick" => LiveScript::Pick(n()?),
            "poll" => LiveScript::PollForm,
            "command" => LiveScript::CommandForm,
            "about" => LiveScript::AboutForm,
            "board" => LiveScript::Board,
            "up" => LiveScript::ScrollUp,
            _ => return Err(()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::LiveScript;

    #[test]
    fn script_steps() {
        assert_eq!(
            "type:hi @Mod".parse(),
            Ok(LiveScript::Type("hi @Mod".into()))
        );
        assert_eq!("vote:1".parse(), Ok(LiveScript::Vote(1)));
        assert_eq!("tab:queue".parse(), Ok(LiveScript::Tab("queue".into())));
        assert_eq!("vote:x".parse::<LiveScript>(), Err(()));
        assert_eq!("nope".parse::<LiveScript>(), Err(()));
    }
}
