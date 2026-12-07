#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    Bitcoin,
    Profit,
    PoolQuote,
    Slippage,
    Fees,
    Staking,
    Help,
}

/// Keep questions out of the order draft, even when they name a supported asset.
pub fn question(text: &str) -> Option<Question> {
    let lower = text.trim().to_lowercase();
    let words: Vec<_> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let start = words.strip_prefix(&["please"]).unwrap_or(&words);
    let request = match start {
        ["can" | "could" | "would" | "will", "you", tail @ ..]
        | ["i", "want", "to", tail @ ..]
        | ["quiero" | "puedes" | "podrías", tail @ ..] => tail
            .strip_prefix(&["please"])
            .or_else(|| tail.strip_prefix(&["por", "favor"]))
            .unwrap_or(tail),
        _ => start,
    };
    if matches!(
        request.first().copied(),
        Some(
            "swap"
                | "barter"
                | "send"
                | "transfer"
                | "stake"
                | "buy"
                | "sell"
                | "cambia"
                | "cambiar"
                | "envía"
                | "enviar"
                | "transfiere"
                | "transferir"
        )
    ) {
        return None;
    }
    let is_question = lower.contains('?')
        || matches!(
            start,
            [
                "what" | "why" | "how" | "explain" | "qué" | "cómo" | "cuál" | "explica",
                ..
            ] | ["can" | "could" | "should", "i", ..]
                | ["tell", "me", ..]
                | ["show", "me", ..]
                | ["keg", "price"]
                | ["fees" | "slippage" | "staking" | "comisiones" | "deslizamiento"]
        );
    if !is_question {
        return None;
    }
    let mentions = |terms: &[&str]| terms.iter().any(|term| words.contains(term));
    Some(if mentions(&["bitcoin", "btc"]) {
        Question::Bitcoin
    } else if mentions(&["slippage", "deslizamiento"]) || lower.contains("price impact") {
        Question::Slippage
    } else if mentions(&["fee", "fees", "commission", "comisión", "comisiones", "gas"]) {
        Question::Fees
    } else if mentions(&["stake", "staking", "unstake", "unstaking", "xgns"]) {
        Question::Staking
    } else if mentions(&["quote", "cotización", "price", "precio"])
        && mentions(&["pool", "gnoswap", "keg", "barril", "gnot", "gns"])
    {
        Question::PoolQuote
    } else if mentions(&[
        "profit",
        "profitable",
        "hedge",
        "ganancia",
        "ganancias",
        "beneficio",
    ]) {
        Question::Profit
    } else {
        Question::Help
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advisory_questions_do_not_become_orders() {
        assert_eq!(
            question("since bitcoin is falling presently....... are there anyway i can capitalize on this and make profit by performing defi activities on Gno.land ??"),
            Some(Question::Bitcoin)
        );
        assert_eq!(
            question("Is Solana a way to profit?"),
            Some(Question::Profit)
        );
        assert_eq!(
            question("¿Cuál es la cotización de GnoSwap?"),
            Some(Question::PoolQuote)
        );
        assert_eq!(question("What about fees?"), Some(Question::Fees));
        assert_eq!(question("How does staking work"), Some(Question::Staking));
        assert_eq!(question("What is slippage?"), Some(Question::Slippage));
    }

    #[test]
    fn orders_and_clarifying_replies_still_reach_the_intent_flow() {
        for message in [
            "Could you please send 0.01 devnet SOL to this address?",
            "Swap 10 test GNOT for GNS. Send 20% to this wallet. Minimum output: 24 GNS?",
            "Send test GNOT from Gno to my AtomOne address.",
            "¿Puedes enviar 0.01 SOL a esta dirección?",
            "0.4 GNS",
            "yes",
        ] {
            assert_eq!(question(message), None, "{message}");
        }
    }
}
