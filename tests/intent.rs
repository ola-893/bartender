use bartender::intent::{
    units, Draft, InterpretRequest, Market, OrderField, Review, GNS, LOCAL, LOCAL_REALM, WRAPPED,
};
use bartender::workflow::Stage;

const SIGNER: &str = "g1qqarrvq4jfs6y7ml3dalmcctkqq3suzppxapre";
const RECIPIENT: &str = "g1jg8mtutu9khhfwc4nxmuhcpftf0pajdhfvsqf5";

fn market() -> Market {
    Market {
        chain: LOCAL.into(),
        realm: LOCAL_REALM.into(),
        input_path: WRAPPED.into(),
        token_path: GNS.into(),
        symbol: "Token X".into(),
        decimals: 6,
        fee_tier: 3000,
        fee_estimate_ugnot: 500_000,
    }
}

fn draft() -> Draft {
    Draft {
        input_token: Some("GNOT".into()),
        input_amount: Some("10".into()),
        output_token: Some("Token X".into()),
        minimum_output: Some("24".into()),
        split_percent: Some("20".into()),
        recipient: Some(RECIPIENT.into()),
        unsupported: None,
    }
}

fn request() -> InterpretRequest {
    InterpretRequest {
        text: format!("Swap 10 GNOT for Token X and send 20% to {RECIPIENT}. Only proceed if I receive at least 24 Token X."),
        signer: SIGNER.into(),
    }
}

#[test]
fn missing_minimum_and_address_are_rejected_even_if_the_model_guesses_them() {
    let mut request = request();
    request.text = format!(
        "Swap 10 GNOT for Token X and send 20% to {RECIPIENT}. The output might be 24 Token X."
    );
    assert!(draft()
        .resolve(&request, &market(), 100, "a".repeat(32))
        .unwrap_err()
        .contains("minimum"));
    request.text =
        "Swap 10 GNOT for Token X and send 20% to this wallet. Minimum 24 Token X.".into();
    assert!(draft()
        .resolve(&request, &market(), 100, "a".repeat(32))
        .unwrap_err()
        .contains("recipient"));
}

#[test]
fn token_x_does_not_silently_select_the_onyx_market() {
    let mut config = market();
    config.symbol = "GNS".into();
    assert!(draft()
        .resolve(&request(), &config, 100, "a".repeat(32))
        .unwrap_err()
        .contains("Clarify"));
}

#[test]
fn clarifications_add_only_the_term_the_user_answered() {
    let market = market();
    let mut draft = draft();
    let mut request = InterpretRequest {
        text: "Swap 10 GNOT for Token X. Send 20% of the output.".into(),
        signer: String::new(),
    };
    draft.recipient = None;
    draft.minimum_output = None;
    let problem = draft.check(&request.text, &market).unwrap_err();
    assert_eq!(problem.field, Some(OrderField::Recipient));
    let answer = OrderField::Recipient.reply_evidence(RECIPIENT, &market);
    assert_eq!(answer, format!("Recipient: {RECIPIENT}"));
    request.text.push_str(&format!("\n{answer}"));
    draft.recipient = Some(RECIPIENT.into());
    let problem = draft.check(&request.text, &market).unwrap_err();
    assert_eq!(problem.field, Some(OrderField::MinimumOutput));
    assert_eq!(OrderField::Recipient.reply_evidence("24", &market), "24");
    assert_eq!(
        OrderField::MinimumOutput.reply_evidence("0.1 GNOT", &market),
        "0.1 GNOT"
    );
    let answer = OrderField::MinimumOutput.reply_evidence("24", &market);
    request.text.push_str(&format!("\n{answer}"));
    draft.minimum_output = Some("24".into());
    assert!(draft.check(&request.text, &market).is_ok());
    assert!(draft
        .clone()
        .resolve(&request, &market, 100, "a".repeat(32))
        .is_err());
    request.signer = SIGNER.into();
    let terms = draft
        .resolve(&request, &market, 100, "a".repeat(32))
        .unwrap();
    assert_eq!(terms.input_amount, 10_000_000);
    assert_eq!(terms.minimum_output, 24_000_000);
    assert_eq!(terms.split_bps, 2000);
    assert_eq!(terms.recipient, RECIPIENT);
}

#[test]
fn signing_requires_a_current_review_and_serializes_its_exact_terms() {
    let terms = draft()
        .resolve(&request(), &market(), 100, "a".repeat(32))
        .unwrap();
    assert!(Stage::Draft.begin_signing(100).is_err());
    let review = Review {
        terms: terms.clone(),
        estimated_output: 30_000_003,
        estimated_fee_ugnot: 180_000,
        gas_wanted: 180_000_000,
    };
    let mut stage = Stage::Reviewing(review);
    assert!(stage.begin_signing(terms.expires_at).is_err());
    let reviewed = stage.begin_signing(terms.expires_at - 1).unwrap();
    assert!(stage.begin_signing(terms.expires_at - 1).is_err());
    let tx = reviewed.terms.wallet_message();
    assert_eq!(tx["messages"][0]["value"]["send"], "10000000ugnot");
    assert_eq!(
        tx["messages"][2]["value"]["args"],
        serde_json::json!(terms.args())
    );
    assert_eq!(tx["messages"][2]["value"]["args"][5], "24000000");
    assert_eq!(tx["messages"][2]["value"]["args"][6], "2000");
    let unsigned = reviewed.unsigned_amino();
    assert_eq!(unsigned["fee"]["gas_fee"], "180000ugnot");
    assert_eq!(unsigned["fee"]["gas_wanted"], "180000000");
    assert_eq!(unsigned["msg"][2]["args"], serde_json::json!(terms.args()));
}

#[test]
fn amount_parser_preserves_base_units_and_rejects_rounding_or_overflow() {
    assert_eq!(units("10.000001", 6), Ok(10_000_001));
    for amount in ["1.0000001", "1e4", "-1", "9,000", "9223372036854.775808"] {
        assert!(units(amount, 6).is_err());
    }
    assert_eq!(units("9223372036854.775807", 6), Ok(i64::MAX as u64));
}
