//! What a saved ReeSabers setup's GET answered before its body is read (bsr-shell-reesabers' profile): the page loads
//! its ReeSabers package for a body only.

use bsr_shell_reesabers::{answer_status, AnswerStatus};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub enum ReeSabersAnswer {
    /// The package reads the body.
    Body,
    LoggedOut,
    /// None saved.
    Empty,
    Unread,
}

/// GET /user/reesabers's or GET /player/{id}/reesabers's status (none: the request failed).
#[wasm_bindgen]
pub fn reesabers_answer(status: Option<u16>) -> ReeSabersAnswer {
    match answer_status(status) {
        AnswerStatus::Body => ReeSabersAnswer::Body,
        AnswerStatus::LoggedOut => ReeSabersAnswer::LoggedOut,
        AnswerStatus::Empty => ReeSabersAnswer::Empty,
        AnswerStatus::Unread => ReeSabersAnswer::Unread,
    }
}
