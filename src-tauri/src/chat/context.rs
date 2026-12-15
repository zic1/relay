//! Fits a conversation into a model's context window.
//!
//! Token counts are estimated (no tokenizer per provider): about one token per three
//! characters, which over-counts English prose and code a little, plus a fixed cost per
//! message. The budget also leaves room for the answer and a safety margin, so an estimate
//! that runs low is still absorbed. When the window is unknown, the whole history is sent and
//! a provider error, if any, is shown as is.
//!
//! Trimming drops the oldest messages first, never the message being answered, and the number
//! dropped is recorded on the answer so the user can see it happened.

use crate::providers::chat::{Role, Turn};
use crate::providers::types::{ProviderError, ProviderErrorKind};

/// Fixed overhead per message (role markers, separators).
const PER_MESSAGE_TOKENS: u64 = 6;
/// Room kept for the answer when the model's output limit isn't known.
const DEFAULT_OUTPUT_RESERVE: u64 = 4096;
/// The answer never takes more than this share of the window in the budget.
const MAX_OUTPUT_SHARE: f64 = 0.5;
/// Share of the window kept free for estimation error.
const SAFETY_SHARE: f64 = 0.1;

pub fn estimate_tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(3) + PER_MESSAGE_TOKENS
}

#[derive(Debug, PartialEq, Eq)]
pub struct Fitted {
    pub turns: Vec<Turn>,
    /// Earlier messages left out to fit the window.
    pub omitted: usize,
}

/// Tokens available for the conversation itself, or `None` if the window is unknown.
pub fn budget(
    context_window: Option<u64>,
    max_output: Option<u64>,
    system: Option<&str>,
) -> Option<u64> {
    let window = context_window.filter(|w| *w > 0)?;
    let output_cap = (window as f64 * MAX_OUTPUT_SHARE) as u64;
    let reserve = max_output.unwrap_or(DEFAULT_OUTPUT_RESERVE).min(output_cap);
    let safety = (window as f64 * SAFETY_SHARE) as u64;
    let system = system.map(estimate_tokens).unwrap_or(0);
    Some(window.saturating_sub(reserve + safety + system))
}

/// Keeps the newest turns that fit in `budget`. The last turn (the message being answered)
/// is always kept; if it alone doesn't fit, nothing is sent and the error says why. The kept
/// history always starts with a user message, as every protocol requires.
pub fn fit(
    turns: Vec<Turn>,
    budget: Option<u64>,
    model_name: &str,
) -> Result<Fitted, ProviderError> {
    let Some(budget) = budget else {
        return Ok(Fitted { turns, omitted: 0 });
    };
    let total = turns.len();
    let mut used = 0u64;
    let mut start = total;
    for (i, turn) in turns.iter().enumerate().rev() {
        let cost = estimate_tokens(&turn.text);
        if used + cost > budget {
            if i + 1 == total {
                return Err(ProviderError::new(
                    ProviderErrorKind::InvalidRequest,
                    format!(
                        "This message is too long for {model_name}: about {} tokens with its attachments, and about {budget} fit \
                         alongside room for the answer. Shorten it, attach fewer files, or choose a model with a larger context window.",
                        cost
                    ),
                ));
            }
            break;
        }
        used += cost;
        start = i;
    }
    // An assistant message can't open the conversation.
    while start < total && turns[start].role == Role::Assistant {
        start += 1;
    }
    Ok(Fitted {
        omitted: start,
        turns: turns.into_iter().skip(start).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(role: Role, chars: usize) -> Turn {
        Turn {
            role,
            text: "x".repeat(chars),
        }
    }

    fn convo(n: usize, chars: usize) -> Vec<Turn> {
        (0..n)
            .map(|i| {
                turn(
                    if i % 2 == 0 {
                        Role::User
                    } else {
                        Role::Assistant
                    },
                    chars,
                )
            })
            .collect()
    }

    #[test]
    fn unknown_window_sends_everything() {
        let turns = convo(41, 3000);
        let fitted = fit(turns.clone(), budget(None, None, None), "m").unwrap();
        assert_eq!(fitted, Fitted { turns, omitted: 0 });
    }

    #[test]
    fn everything_fits_in_a_large_window() {
        let turns = convo(9, 300);
        let fitted = fit(turns.clone(), budget(Some(200_000), Some(8192), None), "m").unwrap();
        assert_eq!(fitted.omitted, 0);
        assert_eq!(fitted.turns, turns);
    }

    #[test]
    fn oldest_messages_are_dropped_first_and_counted() {
        // 21 turns of ~1006 tokens; the window leaves room for about 5.
        let turns = convo(21, 3000);
        let b = budget(Some(8000), Some(1000), None).unwrap();
        assert_eq!(b, 8000 - 1000 - 800);
        let fitted = fit(turns.clone(), Some(b), "m").unwrap();
        // 6 * 1006 = 6036 fits in 6200, 7 * 1006 doesn't. The 6 newest start with an
        // assistant turn, which is dropped too.
        assert_eq!(fitted.turns.len(), 5);
        assert_eq!(fitted.omitted, 16);
        assert_eq!(fitted.turns.first().unwrap().role, Role::User);
        assert_eq!(
            fitted.turns.last(),
            turns.last(),
            "the message being answered is always sent"
        );
    }

    #[test]
    fn instructions_and_output_reserve_shrink_the_budget() {
        let without = budget(Some(10_000), Some(2000), None).unwrap();
        let with = budget(Some(10_000), Some(2000), Some(&"i".repeat(3000))).unwrap();
        assert_eq!(without - with, 1006);
        // A huge output limit takes at most half the window.
        assert_eq!(
            budget(Some(10_000), Some(1_000_000), None).unwrap(),
            10_000 - 5000 - 1000
        );
    }

    #[test]
    fn a_message_too_long_on_its_own_is_refused() {
        let turns = vec![
            turn(Role::User, 100),
            turn(Role::Assistant, 100),
            turn(Role::User, 30_000),
        ];
        let err = fit(turns, budget(Some(8000), Some(1000), None), "Tiny").unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::InvalidRequest);
        assert!(err.message.contains("too long for Tiny"), "{}", err.message);
    }
}
