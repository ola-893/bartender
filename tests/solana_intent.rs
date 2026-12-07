use bartender::solana::{address, resolve, Clarify, InterpretedSol, ModelDraft};

const RECIPIENT: &str = "DV5Xn6zvenuLamwQRL2dizyVh6C8RzkQVE3e1N7K1kpH";

fn draft(amount: Option<&str>, recipient: Option<&str>) -> ModelDraft {
    ModelDraft {
        amount: amount.map(str::to_owned),
        recipient: recipient.map(str::to_owned),
        unsupported: None,
    }
}

#[test]
fn solana_addresses_require_exact_base58_public_keys() {
    assert!(address(RECIPIENT).is_ok());
    for value in [
        "",
        "0OIl",
        "g1xmuye",
        "111111111111111111111111111111111111111111111",
    ] {
        assert!(address(value).is_err(), "{value}");
    }
}

#[test]
fn amount_is_exact_and_recipient_must_come_from_the_conversation() {
    let mut turns = vec!["Send 0.01 devnet SOL to this address.".into()];
    assert!(matches!(
        resolve(&turns, draft(Some("0.01"), Some(RECIPIENT))),
        InterpretedSol::Clarify(Clarify::Recipient)
    ));
    turns.push(RECIPIENT.into());
    let InterpretedSol::Send(order) = resolve(&turns, draft(Some("0.01"), None)) else {
        panic!("The literal address reply should complete the draft");
    };
    assert_eq!(order.lamports, 10_000_000);
    assert_eq!(order.recipient, RECIPIENT);
    assert!(matches!(
        resolve(&turns, draft(Some("0.1"), None)),
        InterpretedSol::Clarify(Clarify::Amount)
    ));
}

#[test]
fn wrong_network_and_ambiguous_amount_are_clarified() {
    let mainnet = vec![format!("Send 0.01 mainnet SOL to {RECIPIENT}")];
    assert!(matches!(
        resolve(&mainnet, draft(Some("0.01"), Some(RECIPIENT))),
        InterpretedSol::Clarify(Clarify::Network)
    ));
    let ambiguous = vec![format!("Send 0.01 SOL or 0.02 SOL to {RECIPIENT}")];
    assert!(matches!(
        resolve(&ambiguous, draft(Some("0.01"), Some(RECIPIENT))),
        InterpretedSol::Clarify(Clarify::Amount)
    ));
}
