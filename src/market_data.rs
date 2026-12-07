use serde::{Deserialize, Serialize};

pub const SOURCE: &str = "Kraken";
pub const DEFAULT_WINDOW_MINUTES: u32 = 24 * 60;
const MAX_WINDOW_MINUTES: u32 = 365 * 24 * 60;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum MarketAsset {
    Btc,
    Eth,
    Sol,
}

impl MarketAsset {
    pub fn pair(self) -> &'static str {
        match self {
            Self::Btc => "BTC/USD",
            Self::Eth => "ETH/USD",
            Self::Sol => "SOL/USD",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct MarketReference {
    pub asset: MarketAsset,
    pub source: String,
    pub window_minutes: Option<u32>,
    #[serde(default)]
    pub today_utc: bool,
    pub data: MarketData,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum MarketData {
    Live {
        price_usd: f64,
        change_percent: f64,
        observed_at_unix: u64,
        baseline_at_unix: u64,
        candle_minutes: u32,
    },
    Stale,
    Unavailable,
    UnsupportedWindow,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MarketGoal {
    FurtherDrop,
    BuyDip,
    ReduceExposure,
    Compare,
    Unclear,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum MarketWindow {
    TodayUtc,
    Rolling(u32),
}

pub fn window(text: &str) -> Option<MarketWindow> {
    if is_today(text) {
        Some(MarketWindow::TodayUtc)
    } else {
        window_minutes(text).map(MarketWindow::Rolling)
    }
}

fn is_today(text: &str) -> bool {
    let text = text.to_lowercase();
    text.split(|ch: char| !ch.is_alphabetic())
        .any(|word| matches!(word, "today" | "hoy"))
}

pub fn assets(text: &str) -> Vec<MarketAsset> {
    let lower = text.to_lowercase();
    let words: Vec<_> = lower.split(|c: char| !c.is_ascii_alphabetic()).collect();
    [
        (MarketAsset::Btc, ["btc", "bitcoin", "xbt"]),
        (MarketAsset::Eth, ["eth", "ethereum", "ether"]),
        (MarketAsset::Sol, ["sol", "solana", "solusd"]),
    ]
    .into_iter()
    .filter(|(_, aliases)| aliases.iter().any(|alias| words.contains(alias)))
    .map(|(asset, _)| asset)
    .collect()
}

pub fn asks_for_market(text: &str) -> bool {
    if assets(text).is_empty() {
        return false;
    }
    let lower = text.to_lowercase();
    has_window(text)
        || lower.split(|c: char| !c.is_alphanumeric()).any(|word| {
            matches!(
                word,
                "price"
                    | "prices"
                    | "priced"
                    | "market"
                    | "ticker"
                    | "ohlc"
                    | "worth"
                    | "falling"
                    | "fell"
                    | "rising"
                    | "rose"
                    | "down"
                    | "up"
                    | "change"
                    | "usd"
                    | "precio"
                    | "precios"
                    | "bajando"
                    | "subiendo"
                    | "cayendo"
            )
        })
}

fn minutes_per(unit: &str) -> Option<u32> {
    Some(match unit {
        "m" | "min" | "mins" | "minute" | "minutes" | "minuto" | "minutos" => 1,
        "h" | "hr" | "hrs" | "hour" | "hours" | "hora" | "horas" => 60,
        "d" | "day" | "days" | "día" | "días" => 1440,
        "w" | "week" | "weeks" | "semana" | "semanas" => 10_080,
        "month" | "months" | "mes" | "meses" => 43_200,
        "y" | "year" | "years" | "año" | "años" => MAX_WINDOW_MINUTES,
        _ => return None,
    })
}

/// Resolve a rolling window or reject an explicit window we cannot represent.
pub fn window_minutes(text: &str) -> Option<u32> {
    requested_window(text)
        .ok()
        .map(|window| window.unwrap_or(DEFAULT_WINDOW_MINUTES))
}

pub fn has_window(text: &str) -> bool {
    requested_window(text) != Ok(None)
}

fn requested_window(text: &str) -> Result<Option<u32>, ()> {
    let lower = text.to_lowercase();
    let words: Vec<_> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '.' && c != '-')
        .filter(|word| !word.is_empty() && *word != ".")
        .collect();
    let mut windows = Vec::new();
    for (index, word) in words.iter().enumerate() {
        let word = word.trim_end_matches('.');
        let number_end = word.find(|c: char| c.is_alphabetic()).unwrap_or(word.len());
        let (number, suffix) = word.split_at(number_end);
        if number.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '.')) {
            let unit = if suffix.is_empty() {
                words
                    .get(index + 1)
                    .copied()
                    .unwrap_or_default()
                    .trim_end_matches('.')
            } else {
                suffix
            };
            if matches!(
                unit,
                "s" | "sec" | "second" | "seconds" | "segundo" | "segundos"
            ) {
                return Err(());
            }
            if let Some(minutes) = minutes_per(unit) {
                let thousandths = crate::intent::units(number, 3).map_err(|_| ())?;
                let scaled = thousandths.checked_mul(u64::from(minutes)).ok_or(())?;
                if scaled % 1000 != 0 {
                    return Err(());
                }
                windows.push(u32::try_from(scaled / 1000).map_err(|_| ())?);
            }
        } else if index > 0 && matches!(words[index - 1], "last" | "past" | "previous" | "a" | "an")
        {
            if let Some(minutes) = minutes_per(word) {
                windows.push(minutes);
            }
        }
    }
    if words.iter().any(|&word| {
        matches!(
            word.trim_end_matches('.'),
            "today" | "yesterday" | "ytd" | "hoy" | "ayer"
        )
    }) || words.windows(2).any(|pair| {
        matches!(pair[0], "since" | "desde" | "this")
            && (pair[1].starts_with(|c: char| c.is_ascii_digit())
                || matches!(
                    pair[1].trim_end_matches('.'),
                    "monday"
                        | "tuesday"
                        | "wednesday"
                        | "thursday"
                        | "friday"
                        | "saturday"
                        | "sunday"
                        | "week"
                        | "month"
                        | "year"
                ))
    }) {
        return Err(());
    }
    windows.sort_unstable();
    windows.dedup();
    match windows.as_slice() {
        [] => Ok(None),
        [minutes] if (1..=MAX_WINDOW_MINUTES).contains(minutes) => Ok(Some(*minutes)),
        _ => Err(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_reference_pairs_and_rolling_windows() {
        assert_eq!(
            assets("Bitcoin, ETH and SOL/USD"),
            vec![MarketAsset::Btc, MarketAsset::Eth, MarketAsset::Sol]
        );
        assert!(asks_for_market("ETH/USD over the last week?"));
        assert_eq!(
            window_minutes("Since Bitcoin is falling, can I capitalize?"),
            Some(1440)
        );
        assert_eq!(window_minutes("BTC in the past 6h"), Some(360));
        assert_eq!(window_minutes("SOL over the last 7 days."), Some(10_080));
        assert_eq!(window_minutes("ETH over the last hour"), Some(60));
        assert_eq!(window_minutes("BTC last 1.5h"), Some(90));
        assert_eq!(window_minutes("BTC last 20 seconds"), None);
        assert_eq!(window_minutes("BTC last 1.23h"), None);
        assert_eq!(window_minutes("BTC in the past 0 minutes"), None);
        assert_eq!(window_minutes("BTC since Monday"), None);
        assert_eq!(window_minutes("BTC today"), None);
        assert_eq!(window("Is BTC down today?"), Some(MarketWindow::TodayUtc));
    }
}
