use bsr_shell_reesabers::{answer_status, AnswerStatus};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub enum ReeSabersAnswer {
    Body,
    LoggedOut,
    Empty,
    Unread,
}

#[wasm_bindgen]
pub fn reesabers_answer(status: Option<u16>) -> ReeSabersAnswer {
    match answer_status(status) {
        AnswerStatus::Body => ReeSabersAnswer::Body,
        AnswerStatus::LoggedOut => ReeSabersAnswer::LoggedOut,
        AnswerStatus::Empty => ReeSabersAnswer::Empty,
        AnswerStatus::Unread => ReeSabersAnswer::Unread,
    }
}
