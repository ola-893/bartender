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
pub const ONYX: &str = "onyx-1";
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
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Review {
    pub terms: Terms,
    pub estimated_output: u64,
    pub estimated_fee_ugnot: u64,
    pub gas_wanted: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct InterpretRequest {
    pub text: String,
    pub signer: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ConfirmRequest {
    pub terms: Terms,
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
}

impl Draft {
    pub fn resolve(
        self,
        request: &InterpretRequest,
        market: &Market,
        now: u64,
        nonce: String,
    ) -> Result<Terms, String> {
        if self.unsupported.is_some() {
            return Err("Use one exact-input swap and one percentage split. Remove other conditions and try again.".into());
        }
        let input = required(self.input_token, "the input token (GNOT)")?;
        if !input.eq_ignore_ascii_case("gnot") {
            return Err("This pack accepts native test GNOT as input. Specify GNOT.".into());
        }
        let output = required(self.output_token, "the output token")?;
        if (!output.eq_ignore_ascii_case(&market.symbol) && output != market.token_path)
            || !request
                .text
                .to_ascii_lowercase()
                .contains(&output.to_ascii_lowercase())
        {
            return Err(format!(
                "Clarify the output token. This pack quotes {} at {} on {}. Use its symbol or exact path if that is the token you mean.",
                market.symbol, market.token_path, market.chain
            ));
        }
        let recipient = required(self.recipient, "the split recipient's full g1 address")?;
        if !valid_address(&recipient)
            || !request
                .text
                .split(|ch: char| !ch.is_ascii_alphanumeric())
                .any(|word| word == recipient)
        {
            return Err("Paste the recipient's full, valid g1 address into your request.".into());
        }
        if !valid_address(&request.signer) || recipient == request.signer {
            return Err("Connect a valid signer and specify a different recipient.".into());
        }
        let input_amount = units(
            &required(self.input_amount, "the GNOT amount")?,
            INPUT_DECIMALS,
        )?;
        let minimum_output = units(
            &required(self.minimum_output, "the minimum output")?,
            market.decimals,
        )?;
        let split_bps = units(&required(self.split_percent, "the percentage to send")?, 2)?;
        let text = request.text.to_ascii_lowercase();
        if !text.contains("gnot") || !mentions_amount(&text, input_amount, INPUT_DECIMALS) {
            return Err("State the amount in GNOT using digits, such as 10 GNOT.".into());
        }
        if !explicit_minimum(&text, minimum_output, market.decimals) {
            return Err(
                "State the minimum output explicitly, for example “at least 24 GNS”.".into(),
            );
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
            return Err(
                "State the recipient’s percentage explicitly, for example “send 20%”.".into(),
            );
        }
        if input_amount < 1000 || minimum_output == 0 || !(1..BPS).contains(&split_bps) {
            return Err(
                "Use at least 0.001 GNOT, a positive minimum, and a split from 0.01% to 99.99%."
                    .into(),
            );
        }
        if split(minimum_output, split_bps) == 0 {
            return Err("Increase the minimum output or split so the recipient gets at least one base unit at the minimum.".into());
        }
        Ok(Terms {
            chain: market.chain.clone(),
            realm: market.realm.clone(),
            signer: request.signer.clone(),
            input_path: market.input_path.clone(),
            output_path: market.token_path.clone(),
            output_symbol: market.symbol.clone(),
            output_decimals: market.decimals,
            input_amount,
            minimum_output,
            split_bps,
            recipient,
            fee_tier: market.fee_tier,
            expires_at: now + EXPIRY_SECONDS,
            nonce,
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
        "minimum output",
        "minimum return",
        "minimum",
        "no less than",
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

fn required(value: Option<String>, field: &str) -> Result<String, String> {
    value
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.trim().to_owned())
        .ok_or_else(|| format!("Please specify {field} in your request."))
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
        let realm_address = realm_address(&self.realm);
        serde_json::json!({
            "messages": [
                {"type": "/vm.m_call", "value": {
                    "caller": self.signer, "send": format!("{}{INPUT_DENOM}", self.input_amount),
                    "pkg_path": WRAP_REALM, "func": "Deposit", "args": []
                }},
                {"type": "/vm.m_call", "value": {
                    "caller": self.signer, "send": "", "pkg_path": WRAP_REALM,
                    "func": "Approve", "args": [realm_address, self.input_amount.to_string()]
                }},
                {"type": "/vm.m_call", "value": {
                    "caller": self.signer, "send": "", "pkg_path": self.realm,
                    "func": "Execute", "args": self.args()
                }}
            ],
            "memo": format!("Bartender {}", self.nonce)
        })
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
