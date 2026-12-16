use crate::exploration::Topic;
use crate::intent::{units, INPUT_DECIMALS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderLane {
    Gno,
    Solana,
    Ibc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageRoute {
    Explore(Topic),
    Draft(OrderLane),
    Clarify(OrderLane),
    ChooseQuote,
}

pub fn route(text: &str, active: Option<OrderLane>, pending: bool) -> MessageRoute {
    let lower = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    if matches!(
        lower.as_str(),
        "draft this swap"
            | "use that quote"
            | "use this quote"
            | "let’s do that swap"
            | "let's do that swap"
            | "prepara este cambio"
            | "usa esa cotización"
    ) {
        return MessageRoute::ChooseQuote;
    }
    if active == Some(OrderLane::Solana) && crate::solana::corrects_destination(text) {
        return MessageRoute::Draft(OrderLane::Solana);
    }
    if pending {
        if let Some(lane) = active {
            let (value, _) = lower.split_once(' ').unwrap_or((&lower, ""));
            if units(value.trim_end_matches('%'), 9).is_ok()
                || crate::intent::valid_address(text.trim().trim_end_matches(['.', '!', '?']))
                || (lane == OrderLane::Solana
                    && crate::solana::address(text.trim().trim_end_matches(['.', '!', '?']))
                        .is_ok())
            {
                return MessageRoute::Clarify(lane);
            }
        }
    }
    if let Some(topic) = question(text) {
        return MessageRoute::Explore(topic);
    }
    let lane = if crate::ibc::is_transfer_order(text) {
        OrderLane::Ibc
    } else if crate::solana::mentions_sol(text) {
        OrderLane::Solana
    } else if lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| matches!(word, "gnot" | "barter" | "swap" | "cambia" | "cambiar"))
    {
        OrderLane::Gno
    } else {
        active.unwrap_or(OrderLane::Gno)
    };
    if pending && active == Some(lane) && !is_order(&lower) {
        MessageRoute::Clarify(lane)
    } else if active.is_some() || is_order(&lower) || lane == OrderLane::Ibc {
        MessageRoute::Draft(lane)
    } else {
        MessageRoute::Explore(Topic::Help)
    }
}

fn request_words<'a>(words: &'a [&'a str]) -> &'a [&'a str] {
    let start = words.strip_prefix(&["please"]).unwrap_or(words);
    match start {
        ["can" | "could" | "would" | "will", "you", tail @ ..]
        | ["i", "want" | "need", "to", tail @ ..]
        | ["i", "d", "like", "to", tail @ ..]
        | ["let", "s", tail @ ..]
        | ["quiero" | "puedes" | "podrías", tail @ ..] => tail
            .strip_prefix(&["please"])
            .or_else(|| tail.strip_prefix(&["por", "favor"]))
            .unwrap_or(tail),
        _ => start,
    }
}

fn is_order(text: &str) -> bool {
    let words: Vec<_> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    matches!(
        request_words(&words).first().copied(),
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
    )
}

fn requests_pool_quote(words: &[&str]) -> bool {
    matches!(request_words(words), ["quote" | "cotiza", ..])
        || words
            .iter()
            .any(|word| matches!(*word, "gnot" | "gns" | "gnoswap" | "pool" | "keg" | "onyx"))
            && words
                .iter()
                .any(|word| matches!(*word, "quote" | "cotización" | "price" | "precio"))
        || words.contains(&"gnot")
            && (matches!(words, ["how", "much" | "many", ..])
                || words
                    .iter()
                    .any(|word| matches!(*word, "get" | "receive" | "recibiría" | "worth" | "buy")))
}

/// Read-only requests take precedence over transaction terms.
pub fn question(text: &str) -> Option<Topic> {
    let lower = text.trim().to_lowercase();
    let words: Vec<_> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    if matches!(
        request_words(&words),
        ["what", "is", "your", "name"]
            | ["what", "s", "your", "name"]
            | ["what", "are", "you", "called"]
            | ["what", "should", "i", "call", "you"]
            | ["who", "are", "you"]
            | ["tell", "me", "your", "name"]
            | ["cuál", "es", "tu", "nombre"]
            | ["cómo", "te", "llamas"]
            | ["quién", "eres"]
    ) {
        return Some(Topic::Identity);
    }
    if matches!(
        words.as_slice(),
        ["hi" | "hey" | "hello" | "hola"]
            | ["hi" | "hey" | "hello", "how", "are", "you"]
            | ["how", "are", "you"]
            | ["hola", "cómo", "estás"]
            | ["cómo", "estás"]
    ) {
        return Some(Topic::Greeting);
    }
    let mentions = |terms: &[&str]| terms.iter().any(|term| words.contains(term));
    let bitcoin = mentions(&["bitcoin", "btc", "wbtc"]);
    if bitcoin && mentions(&["short", "shorting", "corto"])
        || lower.contains("profit from a further drop")
        || lower.contains("profit from more downside")
    {
        return Some(Topic::ShortBitcoin);
    }
    if bitcoin && mentions(&["buy", "comprar"]) || lower.contains("buy the dip") {
        return Some(Topic::BuyBitcoin);
    }
    if lower.contains("reduce exposure") || lower.contains("reduce my exposure") {
        return Some(Topic::ReduceExposure);
    }
    if is_order(&lower) && !bitcoin {
        return None;
    }
    if crate::market_data::asks_for_market(text) {
        return Some(
            if bitcoin
                && mentions(&[
                    "defi",
                    "profit",
                    "capitalize",
                    "strategy",
                    "hedge",
                    "exposure",
                    "ganancia",
                ])
            {
                Topic::Bitcoin
            } else {
                Topic::MarketReference
            },
        );
    }
    if lower.contains("new to defi")
        || lower.contains("new to decentralized finance")
        || matches!(
            words.as_slice(),
            ["what", "is", "defi", ..] | ["how", "does", "defi", "work"] | ["qué", "es", "defi"]
        )
    {
        return Some(Topic::DefiBasics);
    }
    if (mentions(&["what", "which", "qué", "cuáles"])
        && mentions(&["chain", "chains", "network", "networks", "cadenas", "redes"]))
        || matches!(words.as_slice(), ["where", "does", "this", "run"])
    {
        return Some(Topic::Networks);
    }
    if lower.contains("yield farming")
        || lower.contains("liquidity mining")
        || lower.contains("just swaps")
    {
        return Some(Topic::Strategies);
    }
    if (lower.contains("to work") && mentions(&["money", "funds", "tokens", "crypto"]))
        || lower.contains("get started")
        || lower.contains("por dónde empiezo")
    {
        return Some(Topic::GettingStarted);
    }
    if (mentions(&["defi", "activities", "actions", "actividades"])
        && mentions(&["help", "perform", "support", "puedes"]))
        || matches!(words.as_slice(), ["what", "can", "you", "do"])
    {
        return Some(Topic::Capabilities);
    }
    let is_question = lower.contains('?')
        || bitcoin
        || matches!(
            words.as_slice(),
            [
                "what" | "why" | "how" | "explain" | "qué" | "cómo" | "cuál" | "explica",
                ..
            ] | ["compare", ..]
                | ["can" | "could" | "should", "i", ..]
                | ["tell", "me", ..]
                | ["show", "me", ..]
                | ["quote" | "cotiza", ..]
                | ["keg", "price"]
                | ["fees" | "slippage" | "staking" | "comisiones" | "deslizamiento"]
        );
    if !is_question {
        return None;
    }
    Some(if mentions(&["compare", "versus"]) && mentions(&["gnot"]) {
        Topic::Compare
    } else if mentions(&["gns", "gnot", "sol"])
        && !mentions(&["fee", "fees", "staking", "stake", "get", "receive", "quote"])
        && (lower.starts_with("what is ")
            || lower.starts_with("what's ")
            || lower.starts_with("explain "))
    {
        Topic::Token
    } else if bitcoin {
        Topic::Bitcoin
    } else if mentions(&["slippage", "deslizamiento"]) || lower.contains("price impact") {
        Topic::Slippage
    } else if mentions(&["fee", "fees", "commission", "comisión", "comisiones", "gas"]) {
        Topic::Fees
    } else if mentions(&["stake", "staking", "unstake", "unstaking", "xgns"]) {
        Topic::Staking
    } else if requests_pool_quote(&words) {
        Topic::PoolQuote
    } else if mentions(&[
        "supported",
        "supports",
        "assets",
        "capabilities",
        "admite",
        "activos",
    ]) {
        Topic::Capabilities
    } else if mentions(&[
        "profit",
        "profitable",
        "hedge",
        "ganancia",
        "ganancias",
        "beneficio",
    ]) {
        Topic::Profit
    } else {
        Topic::Help
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuoteInput {
    Amount(u64),
    NotRequested,
    UnsupportedPair,
    InvalidAmount,
}

pub fn quote_input(text: &str, output: &str) -> QuoteInput {
    let text = text
        .to_lowercase()
        .replace("→", " to ")
        .replace("->", " to ");
    let tokens: Vec<_> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    if !requests_pool_quote(&tokens) {
        return QuoteInput::NotRequested;
    }
    let output = output.to_lowercase();
    let words: Vec<_> = text
        .split_whitespace()
        .map(|word| {
            word.trim_matches(['¿', '?', '!', ',', '(', ')', '"', '“', '”', ':', '$'])
                .trim_end_matches('.')
        })
        .collect();
    let same_output = |word: &str| word == output;
    let named_other_asset = words.iter().any(|word| {
        matches!(
            *word,
            "sol"
                | "solana"
                | "btc"
                | "bitcoin"
                | "eth"
                | "ethereum"
                | "usdc"
                | "usdt"
                | "atone"
                | "atomone"
        )
    });
    let wrong_direction = words.windows(3).any(|parts| {
        (parts[0] == "gnot"
            && matches!(parts[1], "to" | "for" | "into" | "por")
            && !same_output(parts[2])
            && !output.starts_with(&format!("{} ", parts[2])))
            || (parts[2] == "gnot" && matches!(parts[1], "to" | "into" | "por"))
            || (same_output(parts[2])
                && matches!(parts[1], "to" | "for" | "into" | "por")
                && !matches!(
                    parts[0],
                    "gnot" | "quote" | "price" | "cotización" | "precio"
                ))
    });
    let shorthand_asset = matches!(words.as_slice(), ["quote" | "cotiza", asset]
        if !matches!(*asset, "gnot" | "gnoswap" | "pool"));
    let explicit_other_pair = words.windows(4).any(|parts| {
        matches!(parts[0], "quote" | "cotiza")
            && matches!(parts[2], "to" | "for" | "into" | "por")
            && parts[1] != "gnot"
    });
    if named_other_asset || wrong_direction || shorthand_asset || explicit_other_pair {
        return QuoteInput::UnsupportedPair;
    }
    let amounts: Vec<_> = words
        .windows(2)
        .filter(|parts| {
            parts[1] == "gnot" || matches!(parts[1], "test" | "testnet") && words.contains(&"gnot")
        })
        .filter(|parts| {
            parts[0].starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '.'))
        })
        .map(|parts| units(parts[0], INPUT_DECIMALS))
        .collect();
    match amounts.as_slice() {
        [Ok(amount)] if (1..=i64::MAX as u64).contains(amount) => QuoteInput::Amount(*amount),
        [] if !words
            .iter()
            .any(|word| word.starts_with(|c: char| c.is_ascii_digit())) =>
        {
            QuoteInput::Amount(1_000_000)
        }
        _ => QuoteInput::InvalidAmount,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beginner_conversation_keeps_distinct_read_only_goals() {
        for (message, topic) in [
            ("Hi, how are you ?", Topic::Greeting),
            ("what is your name...", Topic::Identity),
            (
                "I'm new to defi and heard I can put my money to work.",
                Topic::DefiBasics,
            ),
            (
                "why type of defi activities can you help me perform ??",
                Topic::Capabilities,
            ),
            (
                "also on what chains will these defi activities be performed ?",
                Topic::Networks,
            ),
            (
                "so is it trading, yield farming or just swaps ??",
                Topic::Strategies,
            ),
            (
                "alright help me put my money to work",
                Topic::GettingStarted,
            ),
        ] {
            assert_eq!(route(message, None, false), MessageRoute::Explore(topic));
            assert_eq!(quote_input(message, "GNS"), QuoteInput::NotRequested);
        }
        assert_eq!(
            route("Can you send 0.01 devnet SOL?", None, false),
            MessageRoute::Draft(OrderLane::Solana)
        );
    }

    #[test]
    fn advisory_questions_do_not_become_orders() {
        assert_eq!(
            question("since bitcoin is falling presently....... are there anyway i can capitalize on this and make profit by performing defi activities on Gno.land ??"),
            Some(Topic::Bitcoin)
        );
        assert_eq!(question("Is Solana a way to profit?"), Some(Topic::Profit));
        assert_eq!(
            question("¿Cuál es la cotización de GnoSwap?"),
            Some(Topic::PoolQuote)
        );
        assert_eq!(question("What about fees?"), Some(Topic::Fees));
        assert_eq!(question("How does staking work"), Some(Topic::Staking));
        assert_eq!(question("What is slippage?"), Some(Topic::Slippage));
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

    #[test]
    fn exploration_does_not_consume_a_pending_clarification() {
        assert_eq!(
            route(
                "Change the recipient to definitely-not-a-solana-address.",
                Some(OrderLane::Solana),
                false
            ),
            MessageRoute::Draft(OrderLane::Solana)
        );
        assert_eq!(
            route("Short BTC on Gno", Some(OrderLane::Gno), true),
            MessageRoute::Explore(Topic::ShortBitcoin)
        );
        assert_eq!(
            route("What fees apply?", Some(OrderLane::Solana), true),
            MessageRoute::Explore(Topic::Fees)
        );
        assert_eq!(
            route("0.4 GNS?", Some(OrderLane::Gno), true),
            MessageRoute::Clarify(OrderLane::Gno)
        );
        assert_eq!(
            route(
                "I’d like to swap 0.1 GNOT for GNS.",
                Some(OrderLane::Solana),
                false
            ),
            MessageRoute::Draft(OrderLane::Gno)
        );
        assert_eq!(
            route("Use that quote", None, false),
            MessageRoute::ChooseQuote
        );
    }

    #[test]
    fn quote_requests_check_pair_direction_and_exact_amount() {
        assert_eq!(
            quote_input("Quote 0.1 test GNOT for GNS", "GNS"),
            QuoteInput::Amount(100_000)
        );
        assert_eq!(
            quote_input("Quote -0.1 GNOT for GNS", "GNS"),
            QuoteInput::InvalidAmount
        );
        assert_eq!(
            quote_input("Quote GNS to GNOT", "GNS"),
            QuoteInput::UnsupportedPair
        );
        assert_eq!(
            quote_input("Quote 0.1 GNOT for WETH", "GNS"),
            QuoteInput::UnsupportedPair
        );
        assert_eq!(
            quote_input("Quote BTC for GNS", "GNS"),
            QuoteInput::UnsupportedPair
        );
        assert_eq!(
            quote_input("Quote DOGE for DAI", "GNS"),
            QuoteInput::UnsupportedPair
        );
        assert_eq!(
            quote_input("Quote 0.0000001 GNOT", "GNS"),
            QuoteInput::InvalidAmount
        );
    }

    #[test]
    fn identity_questions_stay_read_only_even_during_an_order() {
        for message in [
            "what is your name ??",
            "What's your name?",
            "Who are you?",
            "Can you tell me your name?",
            "¿Cómo te llamas?",
        ] {
            assert_eq!(
                route(message, Some(OrderLane::Solana), true),
                MessageRoute::Explore(Topic::Identity),
                "{message}"
            );
            assert_eq!(quote_input(message, "GNS"), QuoteInput::NotRequested);
        }
        assert_eq!(
            quote_input("How's your day?", "GNS"),
            QuoteInput::NotRequested
        );
        assert_eq!(
            quote_input("What's the price of coffee?", "GNS"),
            QuoteInput::NotRequested
        );
        assert_eq!(
            quote_input("Where can I get GNS?", "GNS"),
            QuoteInput::NotRequested
        );
        assert_eq!(
            quote_input("Keg price", "GNS"),
            QuoteInput::Amount(1_000_000)
        );
        assert_eq!(
            quote_input("What would 0.1 GNOT get me on Onyx?", "GNS"),
            QuoteInput::Amount(100_000)
        );
        assert_eq!(
            quote_input("How much GNS for 0.1 GNOT?", "GNS"),
            QuoteInput::Amount(100_000)
        );
    }
}
