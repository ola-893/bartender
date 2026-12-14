use js_sys::{Function, Promise, Reflect, JSON};
use serde_json::Value;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::intent::{valid_address, Terms};
use crate::workflow::SigningFailure;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Account {
    pub address: String,
    pub chain: String,
}

async fn call(method: &str, argument: Option<JsValue>) -> Result<Value, String> {
    let window = web_sys::window().ok_or("A browser window is required.")?;
    let adena = Reflect::get(&window, &"adena".into()).map_err(|_| "Cannot read Adena.")?;
    if adena.is_null() || adena.is_undefined() {
        return Err("Install or unlock the Adena browser extension, then reload Bartender.".into());
    }
    let function = Reflect::get(&adena, &method.into())
        .ok()
        .and_then(|value| value.dyn_into::<Function>().ok())
        .ok_or_else(|| format!("Adena does not expose {method}. Update the extension."))?;
    let request = if let Some(argument) = argument {
        function.call1(&adena, &argument)
    } else {
        function.call0(&adena)
    }
    .map_err(|_| format!("Adena could not start {method}."))?;
    let result = JsFuture::from(Promise::resolve(&request))
        .await
        .map_err(|_| format!("Adena closed or rejected {method}."))?;
    let encoded = JSON::stringify(&result)
        .ok()
        .and_then(|value| value.as_string())
        .ok_or("Adena returned an invalid response.")?;
    let response: Value =
        serde_json::from_str(&encoded).map_err(|_| "Adena returned an invalid response.")?;
    // The site's Adena permission can outlive a reload or network switch.
    let already_connected = method == "AddEstablish"
        && response.get("type").and_then(Value::as_str) == Some("ALREADY_CONNECTED");
    if response.get("code").and_then(Value::as_u64) != Some(0) && !already_connected {
        let error = response
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("request was declined");
        return Err(format!(
            "Adena {method}: {}",
            error.chars().take(300).collect::<String>()
        ));
    }
    Ok(response.get("data").cloned().unwrap_or(Value::Null))
}

pub async fn connect() -> Result<Account, String> {
    call("AddEstablish", Some(JsValue::from_str("Bartender"))).await?;
    account().await
}

async fn account() -> Result<Account, String> {
    let data = call("GetAccount", None).await?;
    let address = data
        .get("address")
        .and_then(Value::as_str)
        .filter(|value| valid_address(value))
        .ok_or("Adena did not return a valid Gno account.")?;
    let chain = data
        .get("chainId")
        .and_then(Value::as_str)
        .ok_or("Adena did not report its chain ID.")?;
    Ok(Account {
        address: address.into(),
        chain: chain.into(),
    })
}

pub async fn sign(terms: Terms) -> Result<Option<String>, SigningFailure> {
    sign_message(
        &terms.signer,
        &terms.chain,
        terms.expires_at,
        terms.wallet_message(),
    )
    .await
}

pub async fn sign_message(
    signer: &str,
    chain: &str,
    expires: u64,
    message: Value,
) -> Result<Option<String>, SigningFailure> {
    let before_submission = SigningFailure::BeforeSubmission;
    let current = account().await.map_err(|error| {
        if error == "Adena GetAccount: Adena is Locked." {
            before_submission(
                "Unlock the Adena extension in Chrome, then sign again from this review.".into(),
            )
        } else {
            before_submission(error)
        }
    })?;
    if current.address != signer || current.chain != chain {
        return Err(before_submission("Adena account or network changed after the quote. Switch it back or request a new quote.".into()));
    }
    if super::now() >= expires {
        return Err(before_submission(
            "This review expired. Request a fresh quote.".into(),
        ));
    }
    let payload = JSON::parse(&message.to_string())
        .map_err(|_| before_submission("The wallet request could not be encoded.".into()))?;
    let data = call("DoContract", Some(payload))
        .await
        .map_err(SigningFailure::SubmissionUnknown)?;
    let hash = data
        .get("hash")
        .or_else(|| data.get("txHash"))
        .and_then(Value::as_str)
        .filter(|hash| {
            (40..=64).contains(&hash.len())
                && hash.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=' | b'-' | b'_')
                })
        })
        .map(str::to_owned);
    Ok(hash)
}

pub fn export(review: crate::intent::Review) -> Result<(), String> {
    download(
        review.unsigned_amino(),
        &format!("bartender-{}.json", review.terms.nonce),
    )
}

pub fn download(tx: Value, name: &str) -> Result<(), String> {
    let failed = || {
        "Could not download the reviewed transaction. Check browser download permissions."
            .to_owned()
    };
    let json = serde_json::to_string_pretty(&tx).map_err(|_| failed())?;
    let uri = format!(
        "data:application/json;charset=utf-8,{}",
        js_sys::encode_uri_component(&json)
    );
    let doc = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(failed)?;
    let link = doc
        .create_element("a")
        .map_err(|_| failed())?
        .dyn_into::<web_sys::HtmlAnchorElement>()
        .map_err(|_| failed())?;
    link.set_href(&uri);
    link.set_download(name);
    link.click();
    Ok(())
}
