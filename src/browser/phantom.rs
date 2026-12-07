use crate::networks::SOLANA_DEVNET_ID;
use crate::solana::{address, Review};
use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use std::cell::RefCell;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

thread_local! {
    static PHANTOM: RefCell<Option<JsValue>> = const { RefCell::new(None) };
}

fn get(value: &JsValue, key: &str) -> JsValue {
    Reflect::get(value, &key.into()).unwrap_or(JsValue::UNDEFINED)
}

fn set(value: &JsValue, key: &str, property: &JsValue) -> Result<(), String> {
    Reflect::set(value, &key.into(), property)
        .ok()
        .filter(|set| *set)
        .map(|_| ())
        .ok_or_else(|| "Could not prepare a Phantom wallet request.".into())
}

pub fn discover() -> Result<(), JsValue> {
    let window =
        web_sys::window().ok_or_else(|| JsValue::from_str("Browser window unavailable"))?;
    // Wallet Standard supports extensions that register either before or after
    // the app announces readiness. Hold these callbacks for the page lifetime.
    let register = Closure::<dyn FnMut(JsValue) -> JsValue>::new(|wallet| {
        if get(&wallet, "name").as_string().as_deref() == Some("Phantom") {
            PHANTOM.with(|current| *current.borrow_mut() = Some(wallet));
        }
        Closure::once_into_js(|| {})
    });
    let api = Object::new();
    Reflect::set(&api, &"register".into(), register.as_ref())?;
    let callback_api = api.clone();
    let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        if let Ok(callback) = get(event.as_ref(), "detail").dyn_into::<Function>() {
            let _ = callback.call1(&JsValue::UNDEFINED, &callback_api);
        }
    });
    window.add_event_listener_with_callback(
        "wallet-standard:register-wallet",
        listener.as_ref().unchecked_ref(),
    )?;
    let init = web_sys::CustomEventInit::new();
    init.set_detail(api.as_ref());
    let event = web_sys::CustomEvent::new_with_event_init_dict("wallet-standard:app-ready", &init)?;
    window.dispatch_event(&event)?;
    register.forget();
    listener.forget();
    Ok(())
}

fn wallet() -> Result<JsValue, String> {
    PHANTOM
        .with(|current| current.borrow().clone())
        .ok_or_else(|| "Install or unlock Phantom in Chrome and reload Bartender.".into())
}

fn feature(wallet: &JsValue, name: &str) -> Result<JsValue, String> {
    let feature = get(&get(wallet, "features"), name);
    if feature.is_undefined() || feature.is_null() {
        return Err(
            "Phantom does not expose Solana transaction signing. Update the extension.".into(),
        );
    }
    Ok(feature)
}

async fn invoke(feature: &JsValue, method: &str, input: &JsValue) -> Result<JsValue, String> {
    let function = get(feature, method)
        .dyn_into::<Function>()
        .map_err(|_| "Phantom does not expose the requested wallet action.")?;
    let result = function.call1(feature, input).map_err(wallet_error)?;
    JsFuture::from(Promise::resolve(&result))
        .await
        .map_err(wallet_error)
}

fn wallet_error(error: JsValue) -> String {
    let message = get(&error, "message")
        .as_string()
        .or_else(|| error.as_string())
        .unwrap_or_default();
    if get(&error, "code").as_f64() == Some(4001.0)
        || message.to_ascii_lowercase().contains("reject")
        || message.to_ascii_lowercase().contains("cancel")
    {
        return "Phantom approval was declined. Your order is still ready to review.".into();
    }
    if message.is_empty() {
        "Phantom did not complete the wallet request.".into()
    } else {
        format!("Phantom: {}", message.chars().take(250).collect::<String>())
    }
}

fn devnet_account(accounts: &JsValue) -> Result<(String, JsValue), String> {
    if !Array::is_array(accounts) {
        return Err("Phantom did not return its wallet accounts.".into());
    }
    for account in accounts.unchecked_ref::<Array>().iter() {
        let chains = get(&account, "chains");
        let features = get(&account, "features");
        let (Some(chains), Some(features)) =
            (chains.dyn_ref::<Array>(), features.dyn_ref::<Array>())
        else {
            continue;
        };
        if !chains.includes(&SOLANA_DEVNET_ID.into(), 0)
            || !features.includes(&"solana:signTransaction".into(), 0)
        {
            continue;
        }
        let key = get(&account, "address")
            .as_string()
            .ok_or("Phantom omitted the Solana address.")?;
        let bytes = Uint8Array::new(&get(&account, "publicKey")).to_vec();
        if bytes != address(&key)? {
            return Err("Phantom returned inconsistent Solana account details.".into());
        }
        return Ok((key, account));
    }
    Err("Switch Phantom to Developer Settings → Testnet Mode → Solana Devnet, then connect.".into())
}

pub async fn connect(silent: bool) -> Result<String, String> {
    let wallet = wallet()?;
    let options = Object::new();
    set(&options, "silent", &silent.into())?;
    let connected = invoke(&feature(&wallet, "standard:connect")?, "connect", &options).await?;
    let (address, _) = devnet_account(&get(&connected, "accounts"))?;
    Ok(address)
}

pub async fn sign(review: &Review) -> Result<Vec<u8>, String> {
    let wallet = wallet()?;
    let (signer, account) = devnet_account(&get(&wallet, "accounts"))?;
    if signer != review.signer {
        return Err(
            "The Phantom account changed after review. Reconnect and review the transfer again."
                .into(),
        );
    }
    let input = Object::new();
    set(&input, "account", &account)?;
    set(&input, "chain", &SOLANA_DEVNET_ID.into())?;
    set(
        &input,
        "transaction",
        &Uint8Array::from(review.transaction.as_slice()),
    )?;
    let signed = invoke(
        &feature(&wallet, "solana:signTransaction")?,
        "signTransaction",
        &input,
    )
    .await?;
    let bytes = get(&Array::from(&signed).get(0), "signedTransaction");
    if !bytes.is_instance_of::<Uint8Array>() {
        return Err("Phantom returned no signed Solana transaction.".into());
    }
    let bytes = Uint8Array::new(&bytes).to_vec();
    if bytes.first() != Some(&1) || bytes.get(65..) != review.transaction.get(65..) {
        return Err("Phantom changed the reviewed transaction. Create a new review.".into());
    }
    Ok(bytes)
}
