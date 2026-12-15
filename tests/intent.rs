use bartender::intent::{
    units, Draft, InterpretRequest, Market, OrderField, Review, GNS, LOCAL, LOCAL_REALM, WRAPPED,
};
use bartender::workflow::{SigningFailure, Stage};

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
        stake_guard: None,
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
        stake_remainder: None,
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
    draft.minimum_output = Some("24".into());
    let order_with_minimum = format!("{}\nMinimum output is 24 Token X.", request.text);
    assert!(draft.check(&order_with_minimum, &market).is_ok());
    assert_eq!(OrderField::Recipient.reply_evidence("24", &market), "24");
    assert_eq!(
        OrderField::MinimumOutput.reply_evidence("0.1 GNOT", &market),
        "0.1 GNOT"
    );
    let answer = OrderField::MinimumOutput.reply_evidence("24", &market);
    request.text.push_str(&format!("\n{answer}"));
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
fn wallet_preflight_failure_restores_review_but_uncertain_submission_does_not() {
    let terms = draft()
        .resolve(&request(), &market(), 100, "a".repeat(32))
        .unwrap();
    let review = Review {
        terms,
        estimated_output: 30_000_003,
        estimated_fee_ugnot: 180_000,
        gas_wanted: 180_000_000,
        estimated_storage_ugnot: None,
    };
    let mut stage = Stage::Reviewing(review.clone());
    stage.begin_signing(101).unwrap();
    let locked = "Unlock the Adena extension.";
    assert_eq!(
        stage.signing_failed(SigningFailure::BeforeSubmission(locked.into())),
        Some(locked.into())
    );
    assert!(matches!(&stage, Stage::Reviewing(saved) if saved == &review));
    assert!(stage.begin_signing(review.terms.expires_at).is_err());
    stage.begin_signing(102).unwrap();
    stage.signing_failed(SigningFailure::SubmissionUnknown(
        "Wallet disconnected".into(),
    ));
    assert!(matches!(&stage, Stage::Confirming { review: saved, hash: None } if saved == &review));
    assert!(stage.begin_signing(103).is_err());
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
        estimated_storage_ugnot: None,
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

#[test]
fn staking_plan_uses_the_swap_output_then_the_payment_remainder() {
    use bartender::intent::ONYX;
    use bartender::plan::{Action, OutputRef, STAKER, STAKE_UNIT};

    let mut market = market();
    market.chain = ONYX.into();
    market.stake_guard = Some("gno.land/r/bartender/stake_guard".into());
    let mut order = request();
    order.text.push_str(" Stake the remainder for me.");
    let mut draft = draft();
    assert_eq!(
        draft.check(&order.text, &market).unwrap_err().field,
        Some(OrderField::Stake)
    );
    draft.stake_remainder = Some("yes".into());
    let rejected = order
        .text
        .replace("Stake the remainder for me.", "Do not stake the remainder.");
    assert_eq!(
        draft.check(&rejected, &market).unwrap_err().field,
        Some(OrderField::Stake)
    );
    let mut terms = draft.resolve(&order, &market, 100, "a".repeat(32)).unwrap();
    terms.stake.as_mut().unwrap().amount = STAKE_UNIT;
    let actions = terms.actions();
    assert!(matches!(
        actions.as_slice(),
        [
            Action::Swap { .. },
            Action::Send {
                input: OutputRef::SwapOutput(0),
                ..
            },
            Action::Stake {
                input: OutputRef::SendRemainder(1),
                amount: STAKE_UNIT,
                beneficiary: SIGNER,
                destination: STAKER
            }
        ]
    ));
    let tx = terms.wallet_message();
    assert_eq!(tx["messages"][3]["value"]["func"], "CheckRemainder");
    assert_eq!(
        tx["messages"][5]["value"]["args"],
        serde_json::json!([SIGNER, "1000000", ""])
    );
    let mut review = Review {
        terms,
        estimated_output: 30_000_003,
        estimated_fee_ugnot: 250_000,
        gas_wanted: 250_000_000,
        estimated_storage_ugnot: None,
    };
    assert!(Stage::Reviewing(review.clone()).begin_signing(101).is_err());
    review.estimated_storage_ugnot = Some(2_601_900);
    assert!(Stage::Reviewing(review).begin_signing(101).is_ok());
}

#[test]
fn discovery_uses_exact_base_units_and_rechecks_refreshes() {
    use bartender::remainder::{
        after_payment, asks_about_remainder, stake_limit, OptionStatus, RemainderOptions,
    };

    let initial = after_payment(1_111_357, 1_002);
    assert_eq!(initial, 1_000_000);
    assert!(stake_limit(initial).is_ok());

    let refreshed = after_payment(1_111_293, 1_002);
    assert_eq!(refreshed, 999_942);
    assert!(matches!(
        stake_limit(refreshed),
        Err(OptionStatus::BelowMinimum)
    ));
    assert!(matches!(
        stake_limit(1_000_001),
        Err(OptionStatus::Fractional)
    ));
    assert!(Stage::Choosing(RemainderOptions {
        output: 1_111_293,
        remainder: refreshed,
        keep: OptionStatus::Unavailable("test".into()),
        stake: OptionStatus::BelowMinimum,
        previous_remainder: Some(initial),
    })
    .begin_signing(100)
    .is_err());
    assert!(asks_about_remainder(
        "What can I do with the GNS left after the payment?"
    ));
    assert!(!asks_about_remainder("Stake the remainder for me."));
}

#[test]
fn stake_only_batch_cannot_repeat_the_swap_or_payment() {
    use bartender::plan::{StakeTerms, STAKER};

    let mut terms = draft()
        .resolve(&request(), &market(), 100, "a".repeat(32))
        .unwrap();
    terms.stake_origin = Some(terms.nonce);
    terms.nonce = "b".repeat(32);
    terms.stake = Some(StakeTerms {
        guard_realm: "gno.land/r/bartender/stake_guard".into(),
        amount: 1_000_000,
    });
    let tx = terms.wallet_message();
    let calls = tx["messages"].as_array().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["value"]["func"], "Approve");
    assert_eq!(calls[1]["value"]["func"], "Delegate");
    assert_eq!(calls[1]["value"]["pkg_path"], STAKER);
    assert_eq!(
        calls[1]["value"]["args"],
        serde_json::json!([SIGNER, "1000000", ""])
    );
    assert_eq!(tx["memo"], format!("Bartender stake {}", "b".repeat(32)));
}
