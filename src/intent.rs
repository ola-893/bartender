use serde::{Deserialize, Serialize};

pub const WRAP_REALM: &str = "gno.land/r/gnoland/wugnot";
pub const WRAPPED: &str = "gno.land/r/gnoland/wugnot.wugnot";
pub const GNS: &str = "gno.land/r/gnoswap/gns.GNS";
pub const LOCAL_REALM: &str = "gno.land/r/bartender/intent";
pub const ROUTER: &str = "gno.land/r/gnoswap/router";
pub const INPUT_DENOM: &str = "ugnot";
pub const INPUT_DECIMALS: u32 = 6;
pub const BPS: u64 = 10_000;
pub const EXPIRY_SECONDS: u64 = 300;
pub const ONYX: &str = crate::networks::ONYX_ID;
pub const LOCAL: &str = "bartender-local";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Market {
    pub chain: String,
    pub realm: String,
    pub input_path: String,
    pub token_path: String,
    pub symbol: String,
    pub decimals: u32,
    pub fee_tier: u32,
    pub fee_estimate_ugnot: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stake_guard: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub input_token: Option<String>,
    pub input_amount: Option<String>,
    pub output_token: Option<String>,
    pub minimum_output: Option<String>,
    pub split_percent: Option<String>,
    pub recipient: Option<String>,
    pub unsupported: Option<String>,
    #[serde(default)]
    pub stake_remainder: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderField {
    InputToken,
    OutputToken,
    Recipient,
    InputAmount,
    MinimumOutput,
    Split,
    Stake,
}

impl OrderField {
    /// Label a short answer with the field that Bartender asked for.
    pub fn reply_evidence(self, reply: &str, market: &Market) -> String {
        let answer = reply.trim().trim_end_matches('.');
        let agrees = matches!(answer.to_lowercase().as_str(), "yes" | "sí");
        match self {
            Self::InputToken if agrees => return "Input token: GNOT.".into(),
            Self::OutputToken if agrees => return format!("Output token: {}.", market.symbol),
            Self::Recipient if valid_address(answer) => return format!("Recipient: {answer}"),
            Self::MinimumOutput => {
                let mut parts = answer.split_whitespace();
                if let Some(amount) = parts.next() {
                    let symbol = parts.next();
                    if parts.next().is_none()
                        && symbol.is_none_or(|symbol| symbol.eq_ignore_ascii_case(&market.symbol))
                        && units(amount, market.decimals).is_ok()
                    {
                        return format!("Minimum output: {amount} {}.", market.symbol);
                    }
                }
            }
            Self::InputAmount if units(answer, INPUT_DECIMALS).is_ok() => {
                return format!("Input amount: {answer} GNOT.");
            }
            Self::Split if units(answer, 2).is_ok() => {
                return format!("Send {answer}% of the actual output to the recipient.");
            }
            _ => {}
        }
        reply.to_owned()
    }
}

#[derive(Debug)]
pub struct OrderProblem {
    pub field: Option<OrderField>,
    pub message: String,
}

impl OrderProblem {
    fn field(field: OrderField, message: impl Into<String>) -> Self {
        Self {
            field: Some(field),
            message: message.into(),
        }
    }

    fn unsupported(message: impl Into<String>) -> Self {
        Self {
            field: None,
            message: message.into(),
        }
    }
}

struct SwapAmounts {
    input: u64,
    minimum: u64,
    split_bps: u64,
    recipient: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Terms {
    pub chain: String,
    pub realm: String,
    pub signer: String,
    pub input_path: String,
    pub output_path: String,
    pub output_symbol: String,
    pub output_decimals: u32,
    pub input_amount: u64,
    pub minimum_output: u64,
    pub split_bps: u64,
    pub recipient: String,
    pub fee_tier: u32,
    pub expires_at: u64,
    pub nonce: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stake: Option<crate::plan::StakeTerms>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stake_origin: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Review {
    pub terms: Terms,
    pub estimated_output: u64,
    pub estimated_fee_ugnot: u64,
    pub gas_wanted: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_storage_ugnot: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct InterpretRequest {
    pub text: String,
    pub signer: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ConfirmRequest {
    pub terms: Terms,
    #[serde(default)]
    pub hash: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct WalletBalances {
    pub chain: String,
    pub address: String,
    pub gnot: u64,
    pub wrapped: u64,
    pub output: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct KegQuote {
    pub chain: String,
    pub input: u64,
    pub output: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Receipt {
    pub output: u64,
    pub recipient_amount: u64,
    pub signer_amount: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staked: Option<u64>,
}

impl Draft {
    pub fn check(&self, text: &str, market: &Market) -> Result<(), OrderProblem> {
        self.validate(text, market).map(|_| ())
    }

    pub fn resolve(
        self,
        request: &InterpretRequest,
        market: &Market,
        now: u64,
        nonce: String,
    ) -> Result<Terms, String> {
        let amounts = self
            .validate(&request.text, market)
            .map_err(|problem| problem.message)?;
        if !valid_address(&request.signer) || amounts.recipient == request.signer {
            return Err("Connect a valid signer and specify a different recipient.".into());
        }
        let stake = self.stake_remainder.as_ref().and_then(|_| {
            market
                .stake_guard
                .clone()
                .map(|guard_realm| crate::plan::StakeTerms {
                    guard_realm,
                    amount: 0,
                })
        });
        Ok(Terms {
            chain: market.chain.clone(),
            realm: market.realm.clone(),
            signer: request.signer.clone(),
            input_path: market.input_path.clone(),
            output_path: market.token_path.clone(),
            output_symbol: market.symbol.clone(),
            output_decimals: market.decimals,
            input_amount: amounts.input,
            minimum_output: amounts.minimum,
            split_bps: amounts.split_bps,
            recipient: amounts.recipient,
            fee_tier: market.fee_tier,
            expires_at: now + EXPIRY_SECONDS,
            nonce,
            stake,
            stake_origin: None,
        })
    }

    fn validate(&self, evidence: &str, market: &Market) -> Result<SwapAmounts, OrderProblem> {
        use OrderField::*;
        if self.unsupported.is_some() {
            return Err(OrderProblem::unsupported("Use one exact-input swap, one percentage split, and optionally stake the remainder for the signer."));
        }
        let text = evidence.to_ascii_lowercase();
        let stake_clause = text.rsplit(['.', '!', '?', '\n']).find(|clause| {
            clause
                .split(|ch: char| !ch.is_ascii_alphanumeric())
                .any(|word| matches!(word, "stake" | "staking" | "xgns"))
        });
        let explicit_remainder = stake_clause.is_some_and(|clause| {
            let clause = clause.trim();
            let clause = clause.rsplit_once(" and ").map_or(clause, |(_, tail)| tail);
            let clause = clause.strip_prefix("then ").unwrap_or(clause);
            ["stake the remainder", "stake the rest", "stake my share"]
                .iter()
                .any(|phrase| {
                    clause.strip_prefix(phrase).is_some_and(|suffix| {
                        matches!(
                            suffix.trim(),
                            "" | "for me" | "for the signer" | "for my wallet" | "on gnoswap"
                        )
                    })
                })
                || clause == "poner el resto en staking"
        });
        let without_stake = stake_clause.is_none_or(|clause| {
            let clause = clause.trim();
            clause.starts_with("do not stake ") || clause.starts_with("don't stake ")
        });
        match self.stake_remainder.as_deref() {
            Some("yes") if explicit_remainder && market.chain == ONYX && market.stake_guard.is_some() => {}
            Some("yes") if explicit_remainder => return Err(OrderProblem::unsupported("Swap and stake is unavailable on this Bartender server. The swap-and-split workflow is available.")),
            None if without_stake => {}
            _ => return Err(OrderProblem::field(Stake, "Say ‘stake the remainder’ to stake the full amount left after the payment for the signer.")),
        }
        let input = required(&self.input_token, InputToken, "the input token (GNOT)")?;
        if !input.eq_ignore_ascii_case("gnot") {
            return Err(OrderProblem::field(
                InputToken,
                "This pack accepts native test GNOT as input. Specify GNOT.",
            ));
        }
        let output = required(&self.output_token, OutputToken, "the output token")?;
        if (!output.eq_ignore_ascii_case(&market.symbol) && output != market.token_path)
            || !text.contains(&output.to_ascii_lowercase())
        {
            return Err(OrderProblem::field(OutputToken, format!(
                "Clarify the output token. This pack quotes {} at {} on {}. Use its symbol or exact path if that is the token you mean.",
                market.symbol, market.token_path, market.chain
            )));
        }
        let recipient = required(
            &self.recipient,
            Recipient,
            "the split recipient's full g1 address",
        )?;
        if !valid_address(recipient)
            || !evidence
                .split(|ch: char| !ch.is_ascii_alphanumeric())
                .any(|word| word == recipient)
        {
            return Err(OrderProblem::field(
                Recipient,
                "Paste the recipient's full, valid g1 address into your request.",
            ));
        }
        let input_amount = units(
            required(&self.input_amount, InputAmount, "the GNOT amount")?,
            INPUT_DECIMALS,
        )
        .map_err(|error| OrderProblem::field(InputAmount, error))?;
        let minimum_output = units(
            required(&self.minimum_output, MinimumOutput, "the minimum output")?,
            market.decimals,
        )
        .map_err(|error| OrderProblem::field(MinimumOutput, error))?;
        let split_bps = units(
            required(&self.split_percent, Split, "the percentage to send")?,
            2,
        )
        .map_err(|error| OrderProblem::field(Split, error))?;
        if !text.contains("gnot") || !mentions_amount(&text, input_amount, INPUT_DECIMALS) {
            return Err(OrderProblem::field(
                InputAmount,
                "State the amount in GNOT using digits, such as 10 GNOT.",
            ));
        }
        if !explicit_minimum(&text, minimum_output, market.decimals) {
            return Err(OrderProblem::field(
                MinimumOutput,
                "State the minimum output explicitly, for example “at least 24 GNS”.",
            ));
        }
        if !text
            .split('%')
            .take(text.matches('%').count())
            .any(|part| trailing_amount(part, split_bps, 2))
            && !text
                .split(" percent")
                .take(text.matches(" percent").count())
                .any(|part| trailing_amount(part, split_bps, 2))
        {
            return Err(OrderProblem::field(
                Split,
                "State the recipient’s percentage explicitly, for example “send 20%”.",
            ));
        }
        if input_amount < 1000 || minimum_output == 0 || !(1..BPS).contains(&split_bps) {
            let field = if input_amount < 1000 {
                InputAmount
            } else if minimum_output == 0 {
                MinimumOutput
            } else {
                Split
            };
            return Err(OrderProblem::field(
                field,
                "Use at least 0.001 GNOT, a positive minimum, and a split from 0.01% to 99.99%.",
            ));
        }
        if split(minimum_output, split_bps) == 0 {
            return Err(OrderProblem::field(Split, "Increase the minimum output or split so the recipient gets at least one base unit at the minimum."));
        }
        Ok(SwapAmounts {
            input: input_amount,
            minimum: minimum_output,
            split_bps,
            recipient: recipient.to_owned(),
        })
    }
}

fn mentions_amount(text: &str, amount: u64, decimals: u32) -> bool {
    text.split(|ch: char| !ch.is_ascii_digit() && ch != '.')
        .any(|part| units(part.trim_end_matches('.'), decimals) == Ok(amount))
}

fn trailing_amount(text: &str, amount: u64, decimals: u32) -> bool {
    let token: String = text
        .trim_end()
        .chars()
        .rev()
        .take_while(|ch| ch.is_ascii_digit() || *ch == '.')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    units(&token, decimals) == Ok(amount)
}

fn explicit_minimum(text: &str, amount: u64, decimals: u32) -> bool {
    [
        "at least",
        "minimum output is",
        "minimum output",
        "minimum return",
        "minimum",
        "no less than",
        "al menos",
        "mínimo",
        "no menos de",
        ">=",
        "≥",
    ]
    .iter()
    .any(|marker| {
        text.match_indices(marker).any(|(index, marker)| {
            let after =
                text[index + marker.len()..].trim_start_matches(|ch: char| !ch.is_alphanumeric());
            let after = after.strip_prefix("of ").unwrap_or(after);
            let token: String = after
                .chars()
                .take_while(|ch| ch.is_ascii_digit() || *ch == '.')
                .collect();
            units(token.trim_end_matches('.'), decimals) == Ok(amount)
        })
    })
}

fn required<'a>(
    value: &'a Option<String>,
    field: OrderField,
    label: &str,
) -> Result<&'a str, OrderProblem> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            OrderProblem::field(field, format!("Please specify {label} in your request."))
        })
}

pub fn valid_address(value: &str) -> bool {
    use bech32::{primitives::decode::CheckedHrpstring, Bech32};
    value.len() == 40
        && value.starts_with("g1")
        && value == value.to_ascii_lowercase()
        && CheckedHrpstring::new::<Bech32>(value)
            .is_ok_and(|address| address.byte_iter().count() == 20)
}

pub fn valid_nonce(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub fn units(value: &str, decimals: u32) -> Result<u64, String> {
    let error = || format!("Use a plain decimal amount with at most {decimals} fractional digits.");
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
        || fraction.len() > decimals as usize
        || (value.contains('.') && fraction.is_empty())
    {
        return Err(error());
    }
    let scale = 10u64.checked_pow(decimals).ok_or_else(error)?;
    let whole = whole.parse::<u64>().map_err(|_| error())?;
    let tail = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<u64>().map_err(|_| error())?
    };
    whole
        .checked_mul(scale)
        .and_then(|base| base.checked_add(tail * 10u64.pow(decimals - fraction.len() as u32)))
        .filter(|value| *value <= i64::MAX as u64)
        .ok_or_else(error)
}

pub fn human_units(amount: u64, decimals: u32) -> String {
    let scale = 10u64.pow(decimals);
    let whole = amount / scale;
    let tail = amount % scale;
    if tail == 0 {
        return whole.to_string();
    }
    let fraction = format!("{tail:0width$}", width = decimals as usize);
    format!("{whole}.{}", fraction.trim_end_matches('0'))
}

/// Integer floor, with the signer keeping the rounding remainder.
pub fn split(output: u64, bps: u64) -> u64 {
    ((u128::from(output) * u128::from(bps)) / u128::from(BPS)) as u64
}

impl Terms {
    pub fn args(&self) -> Vec<String> {
        vec![
            self.chain.clone(),
            self.signer.clone(),
            self.input_path.clone(),
            self.output_path.clone(),
            self.input_amount.to_string(),
            self.minimum_output.to_string(),
            self.split_bps.to_string(),
            self.recipient.clone(),
            self.fee_tier.to_string(),
            self.expires_at.to_string(),
            self.nonce.clone(),
        ]
    }

    pub fn wallet_message(&self) -> serde_json::Value {
        let swap_address = realm_address(&self.realm);
        let mut wallet = serde_json::json!({
            "messages": [
                {"type": "/vm.m_call", "value": {
                    "caller": self.signer, "send": format!("{}{INPUT_DENOM}", self.input_amount),
                    "pkg_path": WRAP_REALM, "func": "Deposit", "args": []
                }},
                {"type": "/vm.m_call", "value": {
                    "caller": self.signer, "send": "", "pkg_path": WRAP_REALM,
                    "func": "Approve", "args": [swap_address, self.input_amount.to_string()]
                }},
                {"type": "/vm.m_call", "value": {
                    "caller": self.signer, "send": "", "pkg_path": self.realm,
                    "func": "Execute", "args": self.args()
                }}
            ],
            "memo": self.wallet_memo()
        });
        if self.stake_origin.is_some() {
            wallet["messages"] = serde_json::json!([]);
        }
        if let (
            Some(stake),
            Some(crate::plan::Action::Stake {
                amount,
                beneficiary,
                destination,
                ..
            }),
        ) = (&self.stake, self.actions().last())
        {
            let amount = amount.to_string();
            let staker_address = realm_address(destination);
            let messages = wallet["messages"]
                .as_array_mut()
                .expect("constructed messages");
            if self.stake_origin.is_none() {
                messages.push(serde_json::json!({"type": "/vm.m_call", "value": {
                    "caller": self.signer, "send": "", "pkg_path": stake.guard_realm,
                    "func": "CheckRemainder", "args": [self.nonce, amount]
                }}));
            }
            messages.extend([
                serde_json::json!({"type": "/vm.m_call", "value": {
                    "caller": self.signer, "send": "", "pkg_path": "gno.land/r/gnoswap/gns",
                    "func": "Approve", "args": [staker_address, amount]
                }}),
                serde_json::json!({"type": "/vm.m_call", "value": {
                    "caller": self.signer, "send": "", "pkg_path": destination,
                    "func": "Delegate", "args": [beneficiary, amount, ""]
                }}),
            ]);
        }
        wallet
    }

    pub fn wallet_memo(&self) -> String {
        if self.stake_origin.is_some() {
            format!("Bartender stake {}", self.nonce)
        } else {
            format!("Bartender {}", self.nonce)
        }
    }
}

impl Review {
    pub fn unsigned_amino(&self) -> serde_json::Value {
        let wallet = self.terms.wallet_message();
        let messages: Vec<_> = wallet["messages"]
            .as_array()
            .expect("constructed messages")
            .iter()
            .map(|message| {
                let mut value = message["value"].clone();
                value["@type"] = message["type"].clone();
                value
            })
            .collect();
        serde_json::json!({
            "msg": messages, "fee": {
                "gas_wanted": self.gas_wanted.to_string(),
                "gas_fee": format!("{}{INPUT_DENOM}", self.estimated_fee_ugnot)
            },
            "signatures": null, "memo": wallet["memo"]
        })
    }
}

pub fn realm_address(path: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("pkgPath:{path}").as_bytes());
    bech32::encode::<bech32::Bech32>(bech32::Hrp::parse_unchecked("g"), &digest[..20])
        .expect("constant address prefix and 20-byte digest")
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct QuoteRequest {
    pub request: InterpretRequest,
    pub draft: Draft,
}
