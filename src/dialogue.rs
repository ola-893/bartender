use crate::intent::{units, INPUT_DECIMALS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adjustment {
    Keep,
    Half,
    Exact(u64),
    Unclear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    UseQuote(Adjustment),
    AdjustAmount(Adjustment),
    HalveInput,
    SameRecipient,
    ComparedAmount(bool),
    Review,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Correction {
    Minimum(u64),
    Split(u64),
    Recipient(String),
}

pub fn accepts_offer(text: &str) -> bool {
    let normalized = text.to_lowercase();
    let words: Vec<_> = normalized
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    matches!(
        words.as_slice(),
        ["yes" | "sure" | "proceed" | "sí" | "adelante"]
            | ["yes", "please"]
            | ["yes", "please", "do"]
            | ["go", "ahead"]
            | ["sí", "por", "favor"]
    )
}

pub fn correction(text: &str, output: &str, decimals: u32) -> Option<Correction> {
    let text = text.trim().trim_end_matches(['.', '!']);
    let lower = text.to_lowercase();
    let (start, terms) = lower.split_once(" to ")?;
    match start {
        "change the minimum"
        | "set the minimum"
        | "change the minimum output"
        | "set the minimum output" => {
            let mut words = terms.split_whitespace();
            let amount = units(words.next()?, decimals).ok()?;
            if words
                .next()
                .is_none_or(|token| token.eq_ignore_ascii_case(output))
                && words.next().is_none()
            {
                Some(Correction::Minimum(amount))
            } else {
                None
            }
        }
        "change the split"
        | "set the split"
        | "change the payment split"
        | "set the payment split" => {
            let amount = units(terms.trim_end_matches('%').trim_end_matches(" percent"), 2).ok()?;
            (amount < crate::intent::BPS).then_some(Correction::Split(amount))
        }
        "change the recipient" | "set the recipient" | "send it" => {
            crate::intent::valid_address(terms).then(|| Correction::Recipient(terms.into()))
        }
        _ => None,
    }
}

pub fn conversational_move(text: &str) -> Option<Move> {
    let lower = text.trim().trim_end_matches(['.', '?', '!']).to_lowercase();
    let input = lower
        .trim_start_matches("okay, ")
        .trim_start_matches("ok, ");
    if [
        "show me the review",
        "show the review",
        "review the order",
        "review this",
        "review",
    ]
    .contains(&input)
    {
        return Some(Move::Review);
    }
    if [
        "same wallet",
        "the same wallet",
        "use the same wallet",
        "send it to the same wallet",
        "same recipient",
        "use the same recipient",
        "same wallet as before",
        "send it to the same wallet as before",
    ]
    .contains(&input)
    {
        return Some(Move::SameRecipient);
    }
    if [
        "use the smaller one",
        "the smaller one",
        "use the smaller quote",
    ]
    .contains(&input)
    {
        return Some(Move::ComparedAmount(false));
    }
    if [
        "use the larger one",
        "the larger one",
        "use the larger quote",
    ]
    .contains(&input)
    {
        return Some(Move::ComparedAmount(true));
    }
    if let Some(tail) = [
        "use that quote",
        "use this quote",
        "draft this swap",
        "let's do that swap",
        "let’s do that swap",
        "prepara este cambio",
        "usa esa cotización",
    ]
    .iter()
    .find_map(|prefix| input.strip_prefix(prefix))
    {
        return Some(Move::UseQuote(adjustment(
            tail.trim_start_matches([',', ' ']),
        )));
    }
    if input == "make it half" || input == "halve it" {
        return Some(Move::AdjustAmount(Adjustment::Half));
    }
    if [
        "halve the input",
        "make the input half",
        "halve the swap input",
    ]
    .contains(&input)
    {
        return Some(Move::HalveInput);
    }
    if input.starts_with("swap ") && input.ends_with(" instead") && input.contains(" gnot ") {
        return Some(Move::AdjustAmount(adjustment(input)));
    }
    if [
        "change the amount to ",
        "make it ",
        "set the input to ",
        "change the input to ",
    ]
    .iter()
    .any(|prefix| input.starts_with(prefix))
    {
        let typed = input.split_whitespace().any(|word| word == "gnot")
            || input.contains("amount")
            || input.contains("input");
        if typed {
            return Some(Move::AdjustAmount(adjustment(input)));
        }
    }
    None
}

fn adjustment(text: &str) -> Adjustment {
    if text.is_empty() {
        return Adjustment::Keep;
    }
    let tokens: Vec<_> = text.split_whitespace().collect();
    if tokens.contains(&"half")
        && !tokens
            .iter()
            .any(|part| part.starts_with(|c: char| c.is_ascii_digit()))
    {
        return Adjustment::Half;
    }
    let amounts: Vec<_> = tokens
        .iter()
        .filter_map(|word| units(word, INPUT_DECIMALS).ok())
        .collect();
    match amounts.as_slice() {
        [amount] if *amount != 0 && *amount <= i64::MAX as u64 => Adjustment::Exact(*amount),
        _ => Adjustment::Unclear,
    }
}

impl Adjustment {
    pub fn resolve(self, amount: u64) -> Option<u64> {
        match self {
            Self::Keep => Some(amount),
            Self::Half if amount > 0 && amount % 2 == 0 => Some(amount / 2),
            Self::Exact(amount) => Some(amount),
            _ => None,
        }
    }
}

pub fn comparison_amounts(text: &str) -> Option<[u64; 2]> {
    let text = text.to_lowercase();
    if !text
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word == "gnot")
        || !crate::market_data::assets(&text).is_empty()
        || text.contains('%')
    {
        return None;
    }
    let amounts: Vec<_> = text
        .split_whitespace()
        .map(|word| {
            word.trim_matches(['?', '!', ',', '(', ')'])
                .trim_end_matches('.')
        })
        .filter(|word| word.starts_with(|c: char| c.is_ascii_digit() || c == '-'))
        .map(|word| units(word, INPUT_DECIMALS))
        .collect();
    match amounts.as_slice() {
        [Ok(a), Ok(b)]
            if a != b
                && [*a, *b]
                    .iter()
                    .all(|amount| (1..=i64::MAX as u64).contains(amount)) =>
        {
            Some([*a, *b])
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_unqualified_affirmation_accepts_a_pending_offer() {
        assert!(accepts_offer("yes please do"));
        assert!(accepts_offer("Proceed."));
        assert!(accepts_offer("Sí, por favor."));
        assert!(!accepts_offer("yes but make it 1"));
        assert!(!accepts_offer("yes, after I approve"));
        assert!(!accepts_offer("what can I do?"));
    }

    #[test]
    fn contextual_commands_preserve_exact_amounts() {
        assert_eq!(
            conversational_move("Use that quote, but make it half."),
            Some(Move::UseQuote(Adjustment::Half))
        );
        assert_eq!(Adjustment::Half.resolve(100_000), Some(50_000));
        assert_eq!(Adjustment::Half.resolve(100_001), None);
        assert_eq!(
            conversational_move("Change the amount to 0.05 GNOT"),
            Some(Move::AdjustAmount(Adjustment::Exact(50_000)))
        );
        assert_eq!(
            conversational_move("Okay, show me the review."),
            Some(Move::Review)
        );
        assert_eq!(
            comparison_amounts("Compare 0.05 and 0.1 GNOT?"),
            Some([50_000, 100_000])
        );
        assert_eq!(comparison_amounts("Compare 0.05 GNOT and 0.1 SOL"), None);
        assert_eq!(
            correction("Change the split to 15%.", "GNS", 6),
            Some(Correction::Split(1500))
        );
        assert_eq!(
            correction("Set the minimum to 0.42 GNS.", "GNS", 6),
            Some(Correction::Minimum(420_000))
        );
        assert_eq!(correction("Set the minimum to 0.42 SOL.", "GNS", 6), None);
    }
}
