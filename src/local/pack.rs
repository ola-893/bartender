use std::time::{SystemTime, UNIX_EPOCH};

use crate::intent::{
    split, valid_address, valid_nonce, Draft, InterpretRequest, KegQuote, Market, Receipt, Review,
    Terms, WalletBalances, GNS, LOCAL, LOCAL_REALM, ONYX, ROUTER, WRAPPED, WRAP_REALM,
};
use crate::plan::STAKE_UNIT;
use uuid::Uuid;

use super::{stake, ChainRpc};

#[derive(Clone)]
pub struct SwapPack {
    market: Market,
    rpc: ChainRpc,
    gas_wanted: u64,
}

impl SwapPack {
    pub fn from_env() -> anyhow::Result<Self> {
        let chain = std::env::var("BARTENDER_CHAIN").unwrap_or_else(|_| ONYX.into());
        let (default_rpc, realm, symbol, default_gas_wanted) = match chain.as_str() {
            LOCAL => ("http://127.0.0.1:27657", LOCAL_REALM, "Token X", 50_000_000),
            ONYX => ("https://rpc.onyx.testnets.gno.land", "", "GNS", 180_000_000),
            _ => anyhow::bail!("Only {ONYX} and {LOCAL} are supported."),
        };
        let realm = std::env::var("BARTENDER_REALM").unwrap_or_else(|_| realm.into());
        if !realm.is_empty() {
            anyhow::ensure!(
                valid_realm(&realm),
                "Set BARTENDER_REALM to an exact gno.land/r/<namespace>/<realm> path."
            );
        }
        let stake_guard = std::env::var("BARTENDER_STAKE_REALM")
            .ok()
            .filter(|path| !path.is_empty());
        if let Some(path) = &stake_guard {
            anyhow::ensure!(chain == ONYX && !realm.is_empty() && valid_realm(path) && path.ends_with("/stake_guard"),
                "Set BARTENDER_STAKE_REALM to a deployed stake_guard realm on Onyx with BARTENDER_REALM configured.");
        }
        let origin = std::env::var("BARTENDER_RPC").unwrap_or_else(|_| default_rpc.into());
        if chain == LOCAL {
            let url = reqwest::Url::parse(&origin)?;
            anyhow::ensure!(
                matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")),
                "Local fixtures require a loopback RPC"
            );
        }
        let gas_wanted: u64 = std::env::var("BARTENDER_GAS_WANTED")
            .unwrap_or_else(|_| default_gas_wanted.to_string())
            .parse()?;
        anyhow::ensure!(
            (1..=i64::MAX as u64).contains(&gas_wanted),
            "BARTENDER_GAS_WANTED must be a positive signed 64-bit gas limit"
        );
        Ok(Self {
            gas_wanted,
            rpc: ChainRpc::new(&origin, chain.clone())?,
            market: Market {
                chain,
                realm,
                symbol: symbol.into(),
                input_path: WRAPPED.into(),
                token_path: GNS.into(),
                decimals: 6,
                fee_tier: 3000,
                fee_estimate_ugnot: std::env::var("BARTENDER_FEE_ESTIMATE_UGNOT")
                    .unwrap_or_else(|_| "500000".into())
                    .parse()?,
                stake_guard,
            },
        })
    }

    pub fn market(&self) -> &Market {
        &self.market
    }

    pub async fn keg(&self) -> Result<KegQuote, String> {
        self.rpc.require_chain().await?;
        let input = 1_000_000;
        Ok(KegQuote {
            chain: self.market.chain.clone(),
            input,
            output: self.quote(input).await?,
        })
    }

    pub async fn balances(&self, address: String) -> Result<WalletBalances, String> {
        if !valid_address(&address) {
            return Err("Enter a valid public Gno wallet address.".into());
        }
        self.rpc.require_chain().await?;
        let bank = format!("bank/balances/{address}");
        let wrapped = format!("{WRAP_REALM}.BalanceOf(\"{address}\")");
        let output = format!("gno.land/r/gnoswap/gns.BalanceOf(\"{address}\")");
        let (bank, wrapped, output) = tokio::try_join!(
            self.rpc.query(&bank, ""),
            self.rpc.query("vm/qeval", &wrapped),
            self.rpc.query("vm/qeval", &output),
        )?;
        let bank: String = serde_json::from_str(&bank)
            .map_err(|_| "Invalid native balance data returned by the node.")?;
        Ok(WalletBalances {
            chain: self.market.chain.clone(),
            address,
            gnot: bank
                .trim()
                .split(',')
                .find_map(|coin| coin.trim().strip_suffix("ugnot"))
                .map(str::parse)
                .transpose()
                .map_err(|_| "Invalid native GNOT balance returned by the node.")?
                .unwrap_or(0),
            wrapped: gno_balance(&wrapped)?,
            output: gno_balance(&output)?,
        })
    }

    pub async fn review(&self, draft: Draft, request: &InterpretRequest) -> Result<Review, String> {
        let mut terms = draft.resolve(
            request,
            &self.market,
            now()?,
            Uuid::new_v4().simple().to_string(),
        )?;
        self.rpc.require_chain().await?;
        let estimated_output = self.quote(terms.input_amount).await?;
        if estimated_output < terms.minimum_output {
            return Err(format!(
                "The pool quotes {} {} for this input, below your minimum. Change the request or check again later.",
                crate::intent::human_units(estimated_output, self.market.decimals), self.market.symbol
            ));
        }
        if self.market.realm.is_empty() {
            return Err(format!(
                "Live quote: {} {}. Set BARTENDER_REALM to your deployed Onyx Bartender realm before preparing a wallet transaction.",
                crate::intent::human_units(estimated_output, self.market.decimals), self.market.symbol
            ));
        }
        self.require_realm().await?;
        terms.expires_at = now()? + crate::intent::EXPIRY_SECONDS;
        if let Some(stake) = &mut terms.stake {
            let remainder = estimated_output - split(estimated_output, terms.split_bps);
            if remainder < STAKE_UNIT || remainder % STAKE_UNIT != 0 {
                return Err(format!("GnoSwap stakes whole GNS only. The quoted remainder is {} GNS. Change the input or split and get a new quote.", crate::intent::human_units(remainder, self.market.decimals)));
            }
            stake.amount = remainder;
        }
        let with_stake = terms.stake.is_some();
        let mut review = Review {
            terms,
            estimated_output,
            estimated_fee_ugnot: self.market.fee_estimate_ugnot.max(if with_stake {
                250_000
            } else {
                0
            }),
            gas_wanted: self
                .gas_wanted
                .max(if with_stake { 250_000_000 } else { 0 }),
            estimated_storage_ugnot: None,
        };
        if with_stake {
            stake::require_guard(&self.rpc, &review.terms).await?;
            review.estimated_storage_ugnot = Some(stake::simulate(&self.rpc, &review).await?);
        }
        Ok(review)
    }

    pub async fn quote(&self, amount: u64) -> Result<u64, String> {
        let route = format!("{WRAPPED}:{GNS}:{}", self.market.fee_tier);
        let query = format!(
            "{ROUTER}.DrySwapRoute(\"{WRAPPED}\",\"{GNS}\",\"{amount}\",\"EXACT_IN\",\"{route}\",\"100\",\"0\")"
        );
        let text = self.rpc.query("vm/qeval", &query).await?;
        let mut lines = text.lines();
        let input = lines
            .next()
            .and_then(gno_string)
            .and_then(|n| n.parse::<u64>().ok());
        let output = lines
            .next()
            .and_then(gno_string)
            .and_then(|n| n.parse::<u64>().ok());
        match (input, output, lines.next()) {
            (Some(input), Some(output), Some("(undefined)"))
                if input == amount && output > 0 && output <= i64::MAX as u64 => Ok(output),
            _ => Err("GnoSwap did not return a liquid quote for the full input. Try a smaller amount or check the configured pool.".into()),
        }
    }

    async fn require_realm(&self) -> Result<(), String> {
        let files = self
            .rpc
            .query("vm/qfile", &format!("{}/", self.market.realm))
            .await
            .map_err(|error| {
                format!(
                    "Bartender realm is unavailable at {}. Deploy it on {}. {error}",
                    self.market.realm, self.market.chain
                )
            })?;
        let mut files: Vec<_> = files
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        files.sort_unstable();
        if files != ["gnomod.toml", "intent.gno"] {
            return Err("The deployed Bartender package contains unexpected files. Use the reviewed realm build.".into());
        }
        let source = self
            .rpc
            .query("vm/qfile", &format!("{}/intent.gno", self.market.realm))
            .await
            .map_err(|error| {
                format!(
                    "Bartender realm is unavailable at {}. Deploy it on {}. {error}",
                    self.market.realm, self.market.chain
                )
            })?;
        if source.trim() != include_str!("../../gno/realm/intent.gno").trim() {
            return Err("The deployed intent.gno differs from this checkout. Use the reviewed Bartender realm build.".into());
        }
        Ok(())
    }

    pub async fn confirm(
        &self,
        terms: &Terms,
        hash: Option<&str>,
    ) -> Result<Option<Receipt>, String> {
        if terms.chain != self.market.chain
            || terms.realm != self.market.realm
            || terms.input_path != WRAPPED
            || terms.output_path != GNS
            || terms.fee_tier != self.market.fee_tier
            || !valid_address(&terms.signer)
            || !valid_address(&terms.recipient)
            || !valid_nonce(&terms.nonce)
            || !(1..crate::intent::BPS).contains(&terms.split_bps)
        {
            return Err("The confirmation request does not match the configured route.".into());
        }
        self.rpc.require_chain().await?;
        self.require_realm().await?;
        if let Some(stake) = &terms.stake {
            if self.market.stake_guard.as_deref() != Some(&stake.guard_realm)
                || stake.amount < STAKE_UNIT
                || stake.amount % STAKE_UNIT != 0
            {
                return Err("The staking confirmation does not match the configured plan.".into());
            }
            let hash = hash
                .ok_or("Adena must report a transaction hash to confirm the staking position.")?;
            let tx = self.rpc.transaction(hash).await?;
            let result = tx
                .pointer("/tx_result/ResponseBase")
                .ok_or("Onyx did not report a transaction result.")?;
            if result.get("Error").is_some_and(|error| !error.is_null()) {
                return Err("Onyx rejected the staking transaction. Check the transaction in Adena and request a fresh quote.".into());
            }
            stake::verify_events(terms, &result["Events"])?;
        }
        let query = format!(
            "{}.Receipt(\"{}\",\"{}\")",
            terms.realm, terms.signer, terms.nonce
        );
        for attempt in 0..4 {
            if attempt != 0 {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
            let response = self.rpc.query("vm/qeval", &query).await?;
            if let Some(receipt) = receipt_from_query(terms, &response)? {
                return Ok(Some(receipt));
            }
        }
        Ok(None)
    }
}

fn receipt_from_query(terms: &Terms, response: &str) -> Result<Option<Receipt>, String> {
    let error = || "The on-chain receipt did not match the reviewed intent.".to_owned();
    let value = gno_string(response.trim()).ok_or_else(error)?;
    if value.is_empty() {
        return Ok(None);
    }
    let parts: Vec<_> = value.split('|').collect();
    if parts.len() != 8 || parts[0] != terms.recipient {
        return Err(error());
    }
    let numbers = parts[1..]
        .iter()
        .map(|value| value.parse::<u64>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| error())?;
    let [expiry, input, minimum, bps, output, sent, kept] = numbers.as_slice() else {
        return Err(error());
    };
    if *expiry != terms.expires_at
        || *input != terms.input_amount
        || *minimum != terms.minimum_output
        || *bps != terms.split_bps
        || *output < *minimum
        || *sent != split(*output, *bps)
        || sent.checked_add(*kept) != Some(*output)
        || terms
            .stake
            .as_ref()
            .is_some_and(|stake| stake.amount != *kept)
    {
        return Err(error());
    }
    Ok(Some(Receipt {
        output: *output,
        recipient_amount: *sent,
        signer_amount: if terms.stake.is_some() { 0 } else { *kept },
        staked: terms.stake.as_ref().map(|stake| stake.amount),
    }))
}

fn gno_balance(response: &str) -> Result<u64, String> {
    response
        .trim()
        .strip_prefix('(')
        .and_then(|value| value.strip_suffix(" int64)"))
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| "Invalid token balance returned by the node.".into())
}

fn gno_string(line: &str) -> Option<&str> {
    line.strip_prefix("(\"")?.strip_suffix("\" string)")
}

fn valid_realm(path: &str) -> bool {
    path.len() <= 180
        && path.strip_prefix("gno.land/r/").is_some_and(|suffix| {
            let segments: Vec<_> = suffix.split('/').collect();
            segments.len() >= 2
                && segments.iter().all(|segment| {
                    !segment.is_empty()
                        && segment
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                })
        })
}

fn now() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|t| t.as_secs())
        .map_err(|_| "Check your system clock.".into())
}
