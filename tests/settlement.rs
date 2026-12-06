//! Signs and broadcasts to a disposable loopback chain using the official wallet.
use std::io::Write;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bartender::intent::{
    realm_address, Terms, GNS, LOCAL, LOCAL_REALM, ROUTER, WRAPPED, WRAP_REALM,
};
use bartender::local::{ChainRpc, SwapPack};
use bartender::plan::{StakeTerms, STAKER, STAKE_UNIT};
use serde_json::{json, Value};
use uuid::Uuid;

const PASS: &str = "temporary test key only";
const RECIPIENT: &str = "g1jg8mtutu9khhfwc4nxmuhcpftf0pajdhfvsqf5";

struct Node(Child);

impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Directory(PathBuf);

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Wallet {
    binary: String,
    directory: Directory,
    signer: String,
}

impl Wallet {
    fn new() -> Self {
        let binary = std::env::var("GNOKEY").unwrap_or_else(|_| "gnokey".into());
        let path = std::env::temp_dir().join(format!("bartender-{}", Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        let directory = Directory(path);
        let mut add = Command::new(&binary);
        add.args(["add", "-nobackup", "-insecure-password-stdin", "-home"])
            .arg(&directory.0)
            .arg("tester");
        let output = with_password(add, &format!("{PASS}\n{PASS}\n"));
        assert!(output.status.success(), "{}", logs(&output));
        let text = logs(&output);
        let signer = text
            .split_whitespace()
            .find(|word| bartender::intent::valid_address(word))
            .expect("generated signer")
            .to_owned();
        Self {
            binary,
            directory,
            signer,
        }
    }

    async fn broadcast(&self, endpoint: &str, rpc: &ChainRpc, messages: &Value) -> Output {
        let account: Value = serde_json::from_str(
            &rpc.query(&format!("auth/accounts/{}", self.signer), "")
                .await
                .unwrap(),
        )
        .unwrap();
        let account = account.get("BaseAccount").unwrap_or(&account);
        assert_eq!(
            account["address"], self.signer,
            "genesis account: {account}"
        );

        let tx = if messages.get("msg").is_some() {
            messages.clone()
        } else {
            let amino: Vec<Value> = messages["messages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|msg| {
                    let mut value = msg["value"].clone();
                    value["@type"] = msg["type"].clone();
                    value
                })
                .collect();
            json!({
                "msg": amino, "fee": {"gas_wanted": "50000000", "gas_fee": "500000ugnot"},
                "signatures": null, "memo": messages["memo"]
            })
        };
        let path = self.directory.0.join("transaction.json");
        std::fs::write(&path, serde_json::to_vec(&tx).unwrap()).unwrap();
        let mut sign = Command::new(&self.binary);
        sign.args([
            "sign",
            "-insecure-password-stdin",
            "-chainid",
            LOCAL,
            "-home",
        ])
        .arg(&self.directory.0)
        .args(["-tx-path"])
        .arg(&path)
        .args([
            "-account-number",
            account["account_number"].as_str().unwrap_or("0"),
            "-account-sequence",
            account["sequence"].as_str().unwrap_or("0"),
            "tester",
        ]);
        let signed = with_password(sign, &format!("{PASS}\n"));
        assert!(signed.status.success(), "signing failed: {}", logs(&signed));
        Command::new(&self.binary)
            .args(["broadcast", "-remote", endpoint])
            .arg(&path)
            .output()
            .unwrap()
    }
}

fn with_password(mut command: Command, input: &str) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn logs(out: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

async fn required_failure(
    wallet: &Wallet,
    endpoint: &str,
    rpc: &ChainRpc,
    terms: &Terms,
    error: &str,
) {
    let output = wallet
        .broadcast(endpoint, rpc, &terms.wallet_message())
        .await;
    let log = logs(&output);
    assert!(
        !output.status.success() && log.contains(error),
        "expected {error:?}: {log}"
    );
}

fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

async fn query(rpc: &ChainRpc, expression: &str) -> String {
    rpc.query("vm/qeval", expression).await.unwrap()
}

async fn snapshot(rpc: &ChainRpc, signer: &str) -> Vec<String> {
    let realm = realm_address(LOCAL_REALM);
    let router = realm_address(ROUTER);
    let addresses = [signer, RECIPIENT, &realm, &router];
    let mut result = Vec::new();
    for address in addresses {
        for token in [WRAP_REALM, "gno.land/r/gnoswap/gns"] {
            result.push(query(rpc, &format!("{token}.BalanceOf(\"{address}\")")).await);
        }
    }
    for (owner, spender) in [(signer, realm.as_str()), (realm.as_str(), router.as_str())] {
        result.push(
            query(
                rpc,
                &format!("{WRAP_REALM}.Allowance(\"{owner}\",\"{spender}\")"),
            )
            .await,
        );
    }
    let backing = realm_address(WRAP_REALM);
    result.push(
        rpc.query(&format!("bank/balances/{backing}"), "")
            .await
            .unwrap(),
    );
    result
}

#[tokio::test]
#[ignore = "requires gnodev and gnokey v1.8.1"]
async fn signed_batch_executes_and_rolls_back_on_chain() {
    let wallet = Wallet::new();
    let port = TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let listener = format!("127.0.0.1:{port}");
    let endpoint = format!("http://{listener}");
    let gnodev = std::env::var("GNODEV").unwrap_or_else(|_| "gnodev".into());
    let logfile = wallet.directory.0.join("node.log");
    let log = std::fs::File::create(&logfile).unwrap();
    let node = Command::new(gnodev)
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
        .args([
            "local",
            "-chain-id",
            LOCAL,
            "-no-examples",
            "-no-watch",
            "-no-web",
            "-unsafe-api=false",
            "-empty-blocks=true",
            "-node-rpc-listener",
            &listener,
            "-add-account",
            &format!("{}=1000000000ugnot", wallet.signer),
        ])
        .args([
            "gno/realm",
            "gno/fixtures/wugnot",
            "gno/fixtures/gns",
            "gno/fixtures/router",
            "gno/stake_guard",
            "gno/fixtures/gov_staker",
        ])
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .spawn()
        .unwrap();
    let _node = Node(node);
    let rpc = ChainRpc::new(&endpoint, LOCAL.into()).unwrap();
    let account_query = format!("auth/accounts/{}", wallet.signer);
    let mut ready = false;
    for _ in 0..60 {
        if rpc.require_chain().await.is_ok()
            && rpc
                .query(&account_query, "")
                .await
                .is_ok_and(|account| account.contains(&wallet.signer))
        {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(
        ready,
        "local node failed: {}",
        std::fs::read_to_string(logfile).unwrap()
    );

    let terms = Terms {
        chain: LOCAL.into(),
        realm: LOCAL_REALM.into(),
        signer: wallet.signer.clone(),
        input_path: WRAPPED.into(),
        output_path: GNS.into(),
        output_symbol: "Token X".into(),
        output_decimals: 6,
        input_amount: 10_000_000,
        minimum_output: 24_000_000,
        split_bps: 2000,
        recipient: RECIPIENT.into(),
        fee_tier: 3000,
        expires_at: timestamp() + 300,
        nonce: "a".repeat(32),
        stake: None,
        stake_origin: None,
    };

    let output = wallet
        .broadcast(&endpoint, &rpc, &terms.wallet_message())
        .await;
    let log = logs(&output);
    assert!(
        output.status.success() && log.contains("TX HASH"),
        "successful batch: {log}"
    );
    println!("Signed local settlement {log}");
    let settlement = query(
        &rpc,
        &format!(
            "{LOCAL_REALM}.Receipt(\"{}\",\"{}\")",
            wallet.signer, terms.nonce
        ),
    )
    .await;
    assert!(settlement.contains("|10000000|24000000|2000|30000003|6000000|24000003"));
    let baseline = snapshot(&rpc, &wallet.signer).await;
    assert_eq!(baseline[1], "(24000003 int64)");
    assert_eq!(baseline[3], "(6000000 int64)");
    assert_eq!(baseline[4], "(0 int64)");
    assert_eq!(baseline[5], "(0 int64)");
    assert_eq!(baseline[8], "(0 int64)");
    assert_eq!(baseline[9], "(0 int64)");

    let mut rejection = terms.clone();
    required_failure(&wallet, &endpoint, &rpc, &rejection, "duplicate execution").await;
    assert_eq!(snapshot(&rpc, &wallet.signer).await, baseline);

    rejection.nonce = "b".repeat(32);
    rejection.minimum_output = 30_000_004;
    required_failure(&wallet, &endpoint, &rpc, &rejection, "minimum output").await;
    assert_eq!(snapshot(&rpc, &wallet.signer).await, baseline);

    rejection.nonce = "c".repeat(32);
    rejection.minimum_output = terms.minimum_output;
    rejection.expires_at = timestamp() - 5;
    required_failure(&wallet, &endpoint, &rpc, &rejection, "expiry").await;
    assert_eq!(snapshot(&rpc, &wallet.signer).await, baseline);

    rejection.nonce = "e".repeat(32);
    rejection.expires_at = terms.expires_at;
    let mut missing_approval = rejection.wallet_message();
    missing_approval["messages"]
        .as_array_mut()
        .unwrap()
        .remove(1);
    let output = wallet.broadcast(&endpoint, &rpc, &missing_approval).await;
    assert!(
        !output.status.success() && logs(&output).contains("expected the exact input allowance")
    );
    assert_eq!(snapshot(&rpc, &wallet.signer).await, baseline);

    let mut wrong_signer = rejection.wallet_message();
    wrong_signer["messages"][2]["value"]["args"][1] = json!(RECIPIENT);
    let output = wallet.broadcast(&endpoint, &rpc, &wrong_signer).await;
    assert!(
        !output.status.success()
            && logs(&output).contains("signer does not match transaction caller")
    );
    assert_eq!(snapshot(&rpc, &wallet.signer).await, baseline);

    let mut staking = terms.clone();
    staking.nonce = "f".repeat(32);
    staking.input_amount = 370_287;
    staking.minimum_output = 1_110_000;
    staking.split_bps = 998;
    staking.stake = Some(StakeTerms {
        guard_realm: "gno.land/r/bartender/stake_guard".into(),
        amount: STAKE_UNIT,
    });
    let stake_query = format!("{STAKER}.BalanceOf(\"{}\")", wallet.signer);
    let stake_allowance = format!(
        "gno.land/r/gnoswap/gns.Allowance(\"{}\",\"{}\")",
        wallet.signer,
        realm_address(STAKER)
    );
    assert_eq!(query(&rpc, &stake_query).await, "(0 int64)");
    let mut late_failure = staking.wallet_message();
    late_failure["messages"][4]["value"]["args"][1] = json!("999999");
    let output = wallet.broadcast(&endpoint, &rpc, &late_failure).await;
    assert!(
        !output.status.success()
            && logs(&output).contains("insufficient fixture staking allowance")
    );
    assert_eq!(snapshot(&rpc, &wallet.signer).await, baseline);
    assert_eq!(query(&rpc, &stake_query).await, "(0 int64)");
    assert_eq!(query(&rpc, &stake_allowance).await, "(0 int64)");
    let receipt = format!(
        "{LOCAL_REALM}.Receipt(\"{}\",\"{}\")",
        wallet.signer, staking.nonce
    );
    assert_eq!(query(&rpc, &receipt).await, "(\"\" string)");

    let mut changed = staking.clone();
    changed.input_amount += 1;
    required_failure(&wallet, &endpoint, &rpc, &changed, "actual swap remainder").await;
    assert_eq!(snapshot(&rpc, &wallet.signer).await, baseline);

    let output = wallet
        .broadcast(&endpoint, &rpc, &staking.wallet_message())
        .await;
    assert!(output.status.success(), "{}", logs(&output));
    assert_eq!(query(&rpc, &stake_query).await, "(1000000 int64)");
    assert_eq!(query(&rpc, &stake_allowance).await, "(0 int64)");
    assert!(query(&rpc, &receipt)
        .await
        .contains("|1110864|110864|1000000"));
    let paid = snapshot(&rpc, &wallet.signer).await;
    assert_eq!(paid[1], baseline[1]);
    assert_eq!(paid[3], "(6110864 int64)");

    let block = json!({"messages":[{"type":"/vm.m_call","value":{
        "caller":wallet.signer,"send":"","pkg_path":"gno.land/r/gnoswap/gns",
        "func":"BlockRecipient","args":[&wallet.signer]
    }}],"memo":"inject failure on the second split transfer"});
    let output = wallet.broadcast(&endpoint, &rpc, &block).await;
    assert!(output.status.success(), "{}", logs(&output));
    rejection.nonce = "d".repeat(32);
    rejection.expires_at = terms.expires_at;
    required_failure(
        &wallet,
        &endpoint,
        &rpc,
        &rejection,
        "fixture split transfer rejected",
    )
    .await;
    assert_eq!(
        snapshot(&rpc, &wallet.signer).await,
        paid,
        "wrap, pool swap, first split, and allowances rolled back"
    );
    for nonce in ["b".repeat(32), "c".repeat(32), "d".repeat(32)] {
        let receipt = query(
            &rpc,
            &format!("{LOCAL_REALM}.Receipt(\"{}\",\"{nonce}\")", wallet.signer),
        )
        .await;
        assert_eq!(receipt, "(\"\" string)");
    }
}

#[tokio::test]
#[ignore = "queries the configured public testnet RPC"]
async fn onyx_quotes_verified_route() {
    let pack = SwapPack::from_env().unwrap();
    assert_eq!(pack.market().chain, "onyx-1");
    let output = pack.quote(10_000_000).await.unwrap();
    assert!(output > 0);
    println!("GnoSwap quoted {output} GNS base units");
}
