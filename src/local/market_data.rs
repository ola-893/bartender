use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::{header, Client};
use serde::Deserialize;
use serde_json::Value;

use crate::market_data::{MarketAsset, MarketData, MarketReference, MarketWindow, SOURCE};

const API: &str = "https://api.kraken.com/0/public";
const FRESH_SECONDS: u64 = 180;

#[derive(Clone)]
pub struct Kraken {
    client: Client,
}

impl Kraken {
    pub fn new() -> anyhow::Result<Self> {
        Ok(Self {
            client: Client::builder()
                .timeout(Duration::from_secs(8))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        })
    }

    pub async fn reference(
        &self,
        asset: MarketAsset,
        window: Option<MarketWindow>,
    ) -> MarketReference {
        let today_utc = window == Some(MarketWindow::TodayUtc);
        let data = match window {
            Some(window) => match self.fetch(asset, window).await {
                Ok(data) | Err(data) => data,
            },
            None => MarketData::UnsupportedWindow,
        };
        MarketReference {
            asset,
            source: SOURCE.into(),
            window_minutes: match window {
                Some(MarketWindow::Rolling(minutes)) => Some(minutes),
                _ => None,
            },
            today_utc,
            data,
        }
    }

    async fn fetch(
        &self,
        asset: MarketAsset,
        window: MarketWindow,
    ) -> Result<MarketData, MarketData> {
        let (pair, key) = match asset {
            MarketAsset::Btc => ("XBTUSD", "XXBTZUSD"),
            MarketAsset::Eth => ("ETHUSD", "XETHZUSD"),
            MarketAsset::Sol => ("SOLUSD", "SOLUSD"),
        };
        let start = unix_time()?;
        let parameters = [("pair", pair)];
        let MarketWindow::Rolling(window) = window else {
            let (ticker, minute_bars) = tokio::try_join!(
                self.get("Ticker", &parameters, key),
                self.candles(pair, key, 1, start.saturating_sub(FRESH_SECONDS + 60)),
            )?;
            let observed_at = unix_time()?;
            // A request straddling UTC midnight can carry yesterday's open.
            if start / 86400 != observed_at / 86400 {
                return Err(MarketData::Unavailable);
            }
            require_recent(&minute_bars, observed_at)?;
            let ticker: Ticker =
                serde_json::from_value(ticker).map_err(|_| MarketData::Unavailable)?;
            return observation(
                &ticker.c[0],
                &ticker.o,
                observed_at / 86400 * 86400,
                0,
                observed_at,
            );
        };
        let candle_minutes = interval(window).ok_or(MarketData::UnsupportedWindow)?;
        let cutoff = start.saturating_sub(u64::from(window) * 60);
        let (ticker, history, minute_bars) = tokio::try_join!(
            self.get("Ticker", &parameters, key),
            self.candles(
                pair,
                key,
                candle_minutes,
                cutoff.saturating_sub(u64::from(candle_minutes) * 120)
            ),
            async {
                if candle_minutes == 1 {
                    Ok(None)
                } else {
                    self.candles(pair, key, 1, start.saturating_sub(FRESH_SECONDS + 60))
                        .await
                        .map(Some)
                }
            },
        )?;
        let ticker: Ticker = serde_json::from_value(ticker).map_err(|_| MarketData::Unavailable)?;
        calculate(
            &ticker.c[0],
            &history,
            minute_bars.as_deref().unwrap_or(&history),
            cutoff,
            candle_minutes,
            unix_time()?,
        )
    }

    async fn candles(
        &self,
        pair: &str,
        key: &str,
        interval: u32,
        since: u64,
    ) -> Result<Vec<Candle>, MarketData> {
        let parameters = [
            ("pair", pair),
            ("interval", &interval.to_string()),
            ("since", &since.to_string()),
        ];
        let value = self.get("OHLC", &parameters, key).await?;
        serde_json::from_value(value).map_err(|_| MarketData::Unavailable)
    }

    async fn get(
        &self,
        endpoint: &str,
        params: &[(&str, &str)],
        key: &str,
    ) -> Result<Value, MarketData> {
        let response = self
            .client
            .get(format!("{API}/{endpoint}"))
            .query(params)
            .header(header::CACHE_CONTROL, "no-cache")
            .send()
            .await
            .map_err(|_| MarketData::Unavailable)?
            .error_for_status()
            .map_err(|_| MarketData::Unavailable)?;
        if response
            .headers()
            .get(header::AGE)
            .and_then(|header| header.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .is_some_and(|age| age > FRESH_SECONDS)
        {
            return Err(MarketData::Stale);
        }
        let mut body: ApiResponse = response.json().await.map_err(|_| MarketData::Unavailable)?;
        if !body.error.is_empty() {
            return Err(MarketData::Unavailable);
        }
        let data = body.result.get_mut(key).ok_or(MarketData::Unavailable)?;
        Ok(data.take())
    }
}

#[derive(Deserialize)]
struct ApiResponse {
    error: Vec<String>,
    result: Value,
}

#[derive(Deserialize)]
struct Ticker {
    c: [String; 2],
    o: String,
}

// Kraken OHLC rows are [start, open, high, low, close, vwap, volume, trades].
type Candle = (
    u64,
    serde::de::IgnoredAny,
    serde::de::IgnoredAny,
    serde::de::IgnoredAny,
    String,
    serde::de::IgnoredAny,
    serde::de::IgnoredAny,
    u64,
);

fn unix_time() -> Result<u64, MarketData> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_secs())
        .map_err(|_| MarketData::Unavailable)
}

fn interval(window_minutes: u32) -> Option<u32> {
    // Leave room in Kraken's 720-candle history for the baseline and current candle.
    [1, 5, 15, 30, 60, 240, 1440]
        .into_iter()
        .find(|&minutes| window_minutes <= minutes * 717)
}

fn price(value: &str) -> Result<f64, MarketData> {
    value
        .parse::<f64>()
        .ok()
        .filter(|price| price.is_finite() && *price > 0.0)
        .ok_or(MarketData::Unavailable)
}

fn calculate(
    last_trade: &str,
    history: &[Candle],
    recent: &[Candle],
    cutoff: u64,
    candle_minutes: u32,
    observed_at: u64,
) -> Result<MarketData, MarketData> {
    let interval_seconds = u64::from(candle_minutes) * 60;
    require_recent(recent, observed_at)?;
    let (baseline_at, baseline) = history
        .iter()
        .filter_map(|bar| {
            let close_at = bar.0.checked_add(interval_seconds)?;
            (close_at <= cutoff).then_some((close_at, bar.4.as_str()))
        })
        .max_by_key(|(close_at, _)| *close_at)
        .ok_or(MarketData::Unavailable)?;
    if cutoff - baseline_at >= interval_seconds {
        return Err(MarketData::Unavailable);
    }
    observation(
        last_trade,
        baseline,
        baseline_at,
        candle_minutes,
        observed_at,
    )
}

fn require_recent(recent: &[Candle], observed_at: u64) -> Result<(), MarketData> {
    let recent_trade = recent
        .iter()
        .filter(|bar| bar.7 > 0 && bar.0 <= observed_at)
        .map(|bar| bar.0)
        .max()
        .ok_or(MarketData::Stale)?;
    if observed_at - recent_trade > FRESH_SECONDS {
        return Err(MarketData::Stale);
    }
    Ok(())
}

fn observation(
    last_trade: &str,
    baseline: &str,
    baseline_at: u64,
    candle_minutes: u32,
    observed_at: u64,
) -> Result<MarketData, MarketData> {
    let price_usd = price(last_trade)?;
    let change_percent = (price_usd / price(baseline)? - 1.0) * 100.0;
    if !change_percent.is_finite() {
        return Err(MarketData::Unavailable);
    }
    Ok(MarketData::Live {
        price_usd,
        change_percent,
        observed_at_unix: observed_at,
        baseline_at_unix: baseline_at,
        candle_minutes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn candle(start: u64, close: &str, count: u64) -> Candle {
        serde_json::from_value(json!([
            start, "999", "999", "999", close, "999", "1", count
        ]))
        .unwrap()
    }

    #[test]
    fn calculates_rising_and_falling_changes_from_the_completed_baseline() {
        let history = [candle(3600, "100", 10), candle(3900, "111", 10)];
        let recent = [candle(90_300, "100", 5)];
        for (last_trade, expected) in [("90", -10.0), ("110", 10.0)] {
            let data = calculate(last_trade, &history, &recent, 4000, 5, 90_400).unwrap();
            assert!(matches!(data, MarketData::Live {
                change_percent, baseline_at_unix: 3900, observed_at_unix: 90_400,
                ..
            } if (change_percent - expected).abs() < 1e-9));
        }
    }

    #[test]
    fn rejects_stale_empty_and_invalid_evidence() {
        let history = [candle(3600, "100", 10)];
        let recent = [candle(90_000, "100", 3), candle(90_360, "100", 0)];
        assert_eq!(
            calculate("120", &history, &recent, 4000, 5, 90_400),
            Err(MarketData::Stale)
        );
        let recent = [candle(90_360, "100", 1)];
        assert_eq!(
            calculate("120", &[], &recent, 4000, 5, 90_400),
            Err(MarketData::Unavailable)
        );
        assert_eq!(
            calculate("NaN", &history, &recent, 4000, 5, 90_400),
            Err(MarketData::Unavailable)
        );
        assert_eq!(
            calculate("120", &history, &recent, 4800, 5, 90_400),
            Err(MarketData::Unavailable)
        );
    }
}
