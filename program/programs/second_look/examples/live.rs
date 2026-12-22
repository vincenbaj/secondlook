//! Runs the story on a real network: `cargo run --example live -- <rpc-url> <mint> <keys-dir>`
//! Refuses anything but devnet or a local network.
use anchor_lang::{prelude::Pubkey, solana_program::instruction::Instruction, InstructionData, ToAccountMetas};
use anchor_spl::associated_token::get_associated_token_address as ata;
use base64::{engine::general_purpose::STANDARD, Engine};
use second_look::{accounts as acc, instruction as ix};
use serde_json::{json, Value};
use solana_keypair::{read_keypair_file, Keypair};
use solana_message::Message;
use solana_signer::Signer;
use solana_transaction::Transaction;
use std::{process::Command, str::FromStr, thread::sleep, time::Duration};

const U: u64 = 1_000_000;
struct Net { url: String }
impl Net {
    fn rpc(&self, method: &str, params: Value) -> Value {
        let body = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}).to_string();
        for _ in 0..8 {
            let o = Command::new("curl").args(["-s", "-m", "15", "-H", "Content-Type: application/json", "-d", &body, &self.url]).output().unwrap();
            if let Ok(v) = serde_json::from_slice::<Value>(&o.stdout) { if v["error"]["code"] != 429 { return v; } }
            sleep(Duration::from_secs(2));
        }
        panic!("the network did not answer {method}");
    }
    fn tx(&self, who: &Keypair, a: impl ToAccountMetas, d: impl InstructionData) -> String {
        let h = self.rpc("getLatestBlockhash", json!([{"commitment":"confirmed"}]));
        let hash = h["result"]["value"]["blockhash"].as_str().unwrap().parse().unwrap();
        let i = Instruction { program_id: second_look::ID, accounts: a.to_account_metas(None), data: d.data() };
        let t = Transaction::new(&[who], Message::new(&[i], Some(&who.pubkey())), hash);
        STANDARD.encode(bincode::serialize(&t).unwrap())
    }
    fn send(&self, label: &str, who: &Keypair, a: impl ToAccountMetas, d: impl InstructionData) {
        let t = self.tx(who, a, d);
        let r = self.rpc("sendTransaction", json!([t, {"encoding":"base64","preflightCommitment":"confirmed"}]));
        let sig = r["result"].as_str().unwrap_or_else(|| panic!("{label}: {r}")).to_string();
        for _ in 0..40 {
            let s = self.rpc("getSignatureStatuses", json!([[sig]]))["result"]["value"][0].clone();
            assert!(s["err"].is_null(), "{label}: {s}");
            if s["confirmationStatus"] == "confirmed" || s["confirmationStatus"] == "finalized" { println!("OK      {label}\n        {sig}"); return; }
            sleep(Duration::from_secs(1));
        }
        panic!("{label}: not confirmed");
    }
    /// Asks the network to try it without sending, and expects this exact refusal.
    fn refused(&self, label: &str, why: &str, who: &Keypair, a: impl ToAccountMetas, d: impl InstructionData) {
        let r = self.rpc("simulateTransaction", json!([self.tx(who, a, d), {"encoding":"base64","commitment":"confirmed"}]));
        assert!(!r["result"]["value"]["err"].is_null() && r["result"]["value"]["logs"].to_string().contains(why), "{label}: {r}");
        println!("REFUSED {label} ({why})");
    }
    fn balance(&self, a: Pubkey) -> String {
        self.rpc("getTokenAccountBalance", json!([a.to_string(), {"commitment":"confirmed"}]))["result"]["value"]["uiAmountString"].as_str().unwrap().into()
    }
    fn exists(&self, a: Pubkey) -> bool {
        !self.rpc("getAccountInfo", json!([a.to_string(), {"encoding":"base64","commitment":"confirmed"}]))["result"]["value"].is_null()
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let net = Net { url: a[1].clone() };
    assert!(net.url == "https://api.devnet.solana.com" || net.url.starts_with("http://127.0.0.1:"), "devnet or local only");
    let mint = Pubkey::from_str(&a[2]).unwrap();
    let key = |n: &str| read_keypair_file(format!("{}/{n}.json", a[3])).unwrap();
    let (rosa, maya, shop, scam) = (key("rosa"), key("maya"), key("shop").pubkey(), key("scam").pubkey());
    let (token, system) = (anchor_spl::token::ID, anchor_lang::system_program::ID);
    let pda = |s: &[&[u8]]| Pubkey::find_program_address(s, &second_look::ID).0;
    let vault = pda(&[b"vault", rosa.pubkey().as_ref(), mint.as_ref()]);
    let money = ata(&vault, &mint);
    println!("Program {}\nVault   {vault}\n", second_look::ID);
    if !a.get(4).is_some_and(|s| s == "story") {
        if !net.exists(vault) {
            net.send("Rosa creates her vault with Maya as guardian, 500 a day", &rosa, acc::CreateVault { owner: rosa.pubkey(), mint, vault, vault_tokens: money,
                token_program: token, associated_token_program: anchor_spl::associated_token::ID, system_program: system }, ix::CreateVault { guardian: maya.pubkey(), daily_limit: 500 * U });
        }
        return;
    }
    let before = net.balance(money);
    println!("Vault balance: {before} test USDC");
    let held = pda(&[b"held", vault.as_ref(), &0u64.to_le_bytes()]);
    let trusted = pda(&[b"trusted", vault.as_ref(), &0u32.to_le_bytes(), shop.as_ref()]);
    let pay = |to: Pubkey, t: Option<Pubkey>| acc::PayNow { owner: rosa.pubkey(), vault, mint, vault_tokens: money, destination: ata(&to, &mint), trusted: t, token_program: token };
    net.refused("Rosa tries to pay the scammer 2,400 at once", "NotTrusted", &rosa, pay(scam, None), ix::PayNow { amount: 2_400 * U });
    net.send("The payment is put on hold for 24 hours", &rosa, acc::RequestPayment { owner: rosa.pubkey(), vault, vault_tokens: money, held, system_program: system }, ix::RequestPayment { recipient: scam, amount: 2_400 * U });
    net.refused("Someone tries to release it early", "StillOnHold", &rosa, acc::ReleasePayment { vault, owner: rosa.pubkey(), mint, vault_tokens: money, destination: ata(&scam, &mint), held, token_program: token }, ix::ReleasePayment {});
    net.send("Maya stops the payment", &maya, acc::StopPayment { signer: maya.pubkey(), vault, owner: rosa.pubkey(), held }, ix::StopPayment {});
    assert_eq!(net.balance(money), before);
    assert_eq!(net.balance(ata(&scam, &mint)), "0");
    println!("        Vault still has {before}; the scammer has 0");
    net.send("Maya trusts the pharmacy", &maya, acc::TrustRecipient { guardian: maya.pubkey(), vault, trusted, system_program: system }, ix::Trust { recipient: shop });
    net.send("Rosa pays the pharmacy 45 at once", &rosa, pay(shop, Some(trusted)), ix::PayNow { amount: 45 * U });
    net.refused("Rosa tries 456 more, over the daily limit", "OverDailyLimit", &rosa, pay(shop, Some(trusted)), ix::PayNow { amount: 456 * U });
    println!("\nVault: {}  Pharmacy: {}  Scammer: {}", net.balance(money), net.balance(ata(&shop, &mint)), net.balance(ata(&scam, &mint)));
}
