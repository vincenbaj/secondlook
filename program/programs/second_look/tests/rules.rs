//! Runs the compiled program in a local Solana VM, with time travel.
use anchor_lang::{
    prelude::{Clock, Pubkey}, solana_program::instruction::Instruction, AccountDeserialize, InstructionData, ToAccountMetas,
};
use anchor_spl::{associated_token::get_associated_token_address as ata, token::TokenAccount};
use litesvm::LiteSVM;
use litesvm_token::{CreateAssociatedTokenAccount, CreateMint, MintTo};
use second_look::{accounts as acc, instruction as ix, Held, Vault, HOLD_SECONDS, REMOVAL_SECONDS};
use solana_keypair::Keypair;
use solana_message::Message;
use solana_signer::Signer;
use solana_transaction::Transaction;

const USDC: u64 = 1_000_000;
const LIMIT: u64 = 500 * USDC;
const START: u64 = 5_000 * USDC;
const TOKEN: Pubkey = anchor_spl::token::ID;
const SYSTEM: Pubkey = anchor_lang::system_program::ID;
type R = Result<(), String>;

struct T { svm: LiteSVM, rosa: Keypair, maya: Keypair, bad: Keypair, shop: Pubkey, scam: Pubkey, mint: Pubkey, vault: Pubkey }

impl T {
    fn new() -> T {
        let mut svm = LiteSVM::new();
        svm.add_program_from_file(second_look::ID, concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/deploy/second_look.so")).unwrap();
        let mut c: Clock = svm.get_sysvar();
        c.unix_timestamp = 1_800_000_000;
        svm.set_sysvar(&c);
        let (rosa, maya, bad) = (Keypair::new(), Keypair::new(), Keypair::new());
        for k in [&rosa, &maya, &bad] { svm.airdrop(&k.pubkey(), 10_000_000_000).unwrap(); }
        let mint = CreateMint::new(&mut svm, &rosa).decimals(6).token_program_id(&TOKEN).send().unwrap();
        let vault = Pubkey::find_program_address(&[b"vault", rosa.pubkey().as_ref(), mint.as_ref()], &second_look::ID).0;
        let (shop, scam) = (Pubkey::new_unique(), bad.pubkey());
        for o in [shop, scam, maya.pubkey(), rosa.pubkey()] {
            CreateAssociatedTokenAccount::new(&mut svm, &rosa, &mint).owner(&o).token_program_id(&TOKEN).send().unwrap();
        }
        let mut t = T { svm, rosa, maya, bad, shop, scam, mint, vault };
        t.create(t.maya.pubkey()).unwrap();
        MintTo::new(&mut t.svm, &t.rosa, &t.mint, &ata(&t.vault, &t.mint), START).token_program_id(&TOKEN).send().unwrap();
        t
    }
    fn go(&mut self, who: &Keypair, a: impl ToAccountMetas, d: impl InstructionData) -> R {
        let i = Instruction { program_id: second_look::ID, accounts: a.to_account_metas(None), data: d.data() };
        self.svm.expire_blockhash();
        let tx = Transaction::new(&[who], Message::new(&[i], Some(&who.pubkey())), self.svm.latest_blockhash());
        self.svm.send_transaction(tx).map(|_| ()).map_err(|e| format!("{:?} {}", e.err, e.meta.logs.join("\n")))
    }
    fn skip(&mut self, s: i64) { let mut c: Clock = self.svm.get_sysvar(); c.unix_timestamp += s; self.svm.set_sysvar(&c); }
    fn create(&mut self, guardian: Pubkey) -> R {
        let k = self.rosa.insecure_clone();
        self.go(&k, acc::CreateVault { owner: k.pubkey(), mint: self.mint, vault: self.vault, vault_tokens: ata(&self.vault, &self.mint),
            token_program: TOKEN, associated_token_program: anchor_spl::associated_token::ID, system_program: SYSTEM },
            ix::CreateVault { guardian, daily_limit: LIMIT })
    }
    fn v(&self) -> Vault { Vault::try_deserialize(&mut &self.svm.get_account(&self.vault).unwrap().data[..]).unwrap() }
    fn bal(&self, o: Pubkey) -> u64 { TokenAccount::try_deserialize(&mut &self.svm.get_account(&ata(&o, &self.mint)).unwrap().data[..]).unwrap().amount }
    fn trust_key(&self, r: Pubkey) -> Pubkey { Pubkey::find_program_address(&[b"trusted", self.vault.as_ref(), &self.v().epoch.to_le_bytes(), r.as_ref()], &second_look::ID).0 }
    fn held_key(&self, id: u64) -> Pubkey { Pubkey::find_program_address(&[b"held", self.vault.as_ref(), &id.to_le_bytes()], &second_look::ID).0 }
    fn trust(&mut self, who: &Keypair, r: Pubkey) -> R {
        let a = acc::TrustRecipient { guardian: who.pubkey(), vault: self.vault, trusted: self.trust_key(r), system_program: SYSTEM };
        self.go(who, a, ix::Trust { recipient: r })
    }
    fn untrust(&mut self, who: &Keypair, r: Pubkey) -> R {
        let a = acc::UntrustRecipient { guardian: who.pubkey(), vault: self.vault, trusted: self.trust_key(r) };
        self.go(who, a, ix::Untrust { recipient: r })
    }
    fn pay_as(&mut self, who: &Keypair, to: Pubkey, trusted: Option<Pubkey>, amount: u64) -> R {
        let a = acc::PayNow { owner: who.pubkey(), vault: self.vault, mint: self.mint, vault_tokens: ata(&self.vault, &self.mint),
            destination: ata(&to, &self.mint), trusted, token_program: TOKEN };
        self.go(who, a, ix::PayNow { amount })
    }
    /// Pays as Rosa and passes the trust record only if it exists.
    fn pay(&mut self, to: Pubkey, amount: u64) -> R {
        let k = self.trust_key(to);
        let t = self.svm.get_account(&k).filter(|a| !a.data.is_empty()).map(|_| k);
        let r = self.rosa.insecure_clone();
        self.pay_as(&r, to, t, amount)
    }
    fn hold_as(&mut self, who: &Keypair, to: Pubkey, amount: u64) -> Result<u64, String> {
        let id = self.v().next_id;
        let a = acc::RequestPayment { owner: who.pubkey(), vault: self.vault, vault_tokens: ata(&self.vault, &self.mint), held: self.held_key(id), system_program: SYSTEM };
        self.go(who, a, ix::RequestPayment { recipient: to, amount }).map(|_| id)
    }
    fn hold(&mut self, to: Pubkey, amount: u64) -> Result<u64, String> { let r = self.rosa.insecure_clone(); self.hold_as(&r, to, amount) }
    fn stop(&mut self, who: &Keypair, id: u64) -> R {
        let a = acc::StopPayment { signer: who.pubkey(), vault: self.vault, owner: self.rosa.pubkey(), held: self.held_key(id) };
        self.go(who, a, ix::StopPayment {})
    }
    fn release_to(&mut self, id: u64, to: Pubkey) -> R {
        let b = self.bad.insecure_clone(); // anyone can call it
        let a = acc::ReleasePayment { vault: self.vault, owner: self.rosa.pubkey(), mint: self.mint, vault_tokens: ata(&self.vault, &self.mint),
            destination: ata(&to, &self.mint), held: self.held_key(id), token_program: TOKEN };
        self.go(&b, a, ix::ReleasePayment {})
    }
    fn approve_to(&mut self, who: &Keypair, id: u64, to: Pubkey) -> R {
        let a = acc::ApprovePayment { guardian: who.pubkey(), vault: self.vault, owner: self.rosa.pubkey(), mint: self.mint,
            vault_tokens: ata(&self.vault, &self.mint), destination: ata(&to, &self.mint), held: self.held_key(id), token_program: TOKEN };
        self.go(who, a, ix::ApprovePayment {})
    }
    fn own(&mut self, who: &Keypair, d: impl InstructionData) -> R { let a = acc::OwnerOnly { owner: who.pubkey(), vault: self.vault }; self.go(who, a, d) }
    fn keys(&self) -> (Keypair, Keypair, Keypair) { (self.rosa.insecure_clone(), self.maya.insecure_clone(), self.bad.insecure_clone()) }
}
#[track_caller]
fn fails<X: std::fmt::Debug>(r: Result<X, String>, why: &str) { let e = r.expect_err("should have failed"); assert!(e.contains(why), "wanted {why}, got {e}"); }

#[test]
fn guardian_stops_scam_and_money_stays() {
    let mut t = T::new(); let (_, maya, _) = t.keys(); let scam = t.scam;
    fails(t.pay(scam, 2_400 * USDC), "NotTrusted");
    let id = t.hold(scam, 2_400 * USDC).unwrap();
    assert_eq!(t.v().reserved, 2_400 * USDC);
    t.stop(&maya, id).unwrap();
    assert_eq!((t.bal(t.vault), t.bal(scam), t.v().reserved, t.v().held_count), (START, 0, 0, 0));
    t.skip(HOLD_SECONDS);
    fails(t.release_to(id, scam), "AccountNotInitialized");
}
#[test]
fn hold_releases_only_after_24_hours_and_once() {
    let mut t = T::new(); let scam = t.scam;
    let id = t.hold(scam, 100 * USDC).unwrap();
    fails(t.release_to(id, scam), "StillOnHold");
    t.skip(HOLD_SECONDS - 1);
    fails(t.release_to(id, scam), "StillOnHold");
    t.skip(1);
    fails(t.release_to(id, t.shop), "ConstraintTokenOwner");
    t.release_to(id, scam).unwrap();
    assert_eq!(t.bal(scam), 100 * USDC);
    fails(t.release_to(id, scam), "AccountNotInitialized");
}
#[test]
fn small_test_payment_does_not_earn_trust() {
    let mut t = T::new(); let scam = t.scam;
    let id = t.hold(scam, 25 * USDC).unwrap();
    t.skip(HOLD_SECONDS); t.release_to(id, scam).unwrap();
    fails(t.pay(scam, 25 * USDC), "NotTrusted");
}
#[test]
fn trusted_payments_are_instant_until_the_limit() {
    let mut t = T::new(); let (_, maya, _) = t.keys(); let shop = t.shop;
    t.trust(&maya, shop).unwrap();
    t.pay(shop, 300 * USDC).unwrap();
    t.pay(shop, 200 * USDC).unwrap();
    fails(t.pay(shop, 1), "OverDailyLimit");
    t.skip(HOLD_SECONDS - 1);
    fails(t.pay(shop, 1), "OverDailyLimit");
    t.skip(2 * 3600);
    t.pay(shop, 500 * USDC).unwrap();
    t.skip(400 * 24 * 3600);
    t.pay(shop, 500 * USDC).unwrap();
    t.skip(26 * 3600);
    t.untrust(&maya, shop).unwrap();
    fails(t.pay(shop, 1), "NotTrusted");
}
#[test]
fn trust_record_for_one_wallet_cannot_be_used_for_another() {
    let mut t = T::new(); let (rosa, maya, _) = t.keys(); let (shop, scam) = (t.shop, t.scam);
    t.trust(&maya, shop).unwrap(); let k = t.trust_key(shop);
    fails(t.pay_as(&rosa, scam, Some(k), USDC), "ConstraintSeeds");
}
#[test]
fn guardian_cannot_move_money() {
    let mut t = T::new(); let (_, maya, _) = t.keys(); let m = maya.pubkey();
    t.trust(&maya, m).unwrap(); let k = t.trust_key(m);
    fails(t.pay_as(&maya, m, Some(k), USDC), "NotAllowed");
    fails(t.hold_as(&maya, m, USDC), "NotAllowed");
    let id = t.hold(t.shop, USDC).unwrap(); t.skip(HOLD_SECONDS);
    fails(t.release_to(id, m), "ConstraintTokenOwner");
}
#[test]
fn strangers_and_owner_cannot_use_guardian_powers() {
    let mut t = T::new(); let (rosa, _, bad) = t.keys(); let scam = t.scam;
    fails(t.trust(&rosa, scam), "NotAllowed");
    fails(t.trust(&bad, scam), "NotAllowed");
    let id = t.hold(scam, USDC).unwrap();
    fails(t.stop(&bad, id), "NotAllowed");
    fails(t.pay_as(&bad, scam, None, USDC), "NotAllowed");
    fails(t.own(&bad, ix::RequestRemoval {}), "NotAllowed");
    t.stop(&rosa, id).unwrap();
}
#[test]
fn removal_takes_72_hours_and_waits_for_holds() {
    let mut t = T::new(); let (rosa, maya, _) = t.keys(); let scam = t.scam;
    fails(t.own(&rosa, ix::FinishRemoval {}), "NoRemovalPending");
    fails(t.own(&rosa, ix::AddGuardian { guardian: scam }), "HasGuardian");
    t.own(&rosa, ix::RequestRemoval {}).unwrap();
    fails(t.own(&rosa, ix::RequestRemoval {}), "RemovalPending");
    fails(t.own(&maya, ix::CancelRemoval {}), "NotAllowed");
    t.skip(REMOVAL_SECONDS - 1);
    fails(t.own(&rosa, ix::FinishRemoval {}), "RemovalTooEarly");
    fails(t.pay(scam, USDC), "NotTrusted");
    let id = t.hold(scam, USDC).unwrap(); t.skip(1);
    fails(t.own(&rosa, ix::FinishRemoval {}), "PaymentsOnHold");
    t.stop(&maya, id).unwrap();
    t.own(&rosa, ix::FinishRemoval {}).unwrap();
    t.pay(scam, 600 * USDC).unwrap();
    let id = t.hold(scam, USDC).unwrap();
    fails(t.stop(&maya, id), "NotAllowed");
    fails(t.trust(&maya, scam), "NotAllowed");
}
#[test]
fn cancelled_removal_keeps_guardian() {
    let mut t = T::new(); let (rosa, _, _) = t.keys();
    t.own(&rosa, ix::RequestRemoval {}).unwrap(); t.own(&rosa, ix::CancelRemoval {}).unwrap();
    t.skip(REMOVAL_SECONDS); fails(t.own(&rosa, ix::FinishRemoval {}), "NoRemovalPending");
    assert_eq!(t.v().guardian, t.maya.pubkey());
}
#[test]
fn new_guardian_starts_with_no_trusted_wallets() {
    let mut t = T::new(); let (rosa, maya, _) = t.keys(); let shop = t.shop;
    t.trust(&maya, shop).unwrap(); let old = t.trust_key(shop);
    t.own(&rosa, ix::RequestRemoval {}).unwrap(); t.skip(REMOVAL_SECONDS); t.own(&rosa, ix::FinishRemoval {}).unwrap();
    t.own(&rosa, ix::AddGuardian { guardian: maya.pubkey() }).unwrap();
    fails(t.pay(shop, USDC), "NotTrusted");
    fails(t.pay_as(&rosa, shop, Some(old), USDC), "ConstraintSeeds");
}
#[test]
fn held_money_cannot_be_spent_twice() {
    let mut t = T::new(); let (_, maya, _) = t.keys(); let (shop, scam) = (t.shop, t.scam);
    t.trust(&maya, shop).unwrap();
    fails(t.hold(scam, START + 1), "NotEnoughMoney");
    let id = t.hold(scam, START - USDC).unwrap();
    fails(t.pay(shop, 2 * USDC), "NotEnoughMoney");
    fails(t.hold(scam, 2 * USDC), "NotEnoughMoney");
    t.pay(shop, USDC).unwrap(); t.skip(HOLD_SECONDS);
    t.release_to(id, scam).unwrap();
    assert_eq!((t.bal(t.vault), t.v().reserved), (0, 0));
}
#[test]
fn bad_inputs_are_refused() {
    let mut t = T::new(); let (_, maya, _) = t.keys(); let (shop, scam, vault) = (t.shop, t.scam, t.vault);
    t.trust(&maya, shop).unwrap();
    fails(t.pay(shop, 0), "ZeroAmount");
    fails(t.hold(scam, 0), "ZeroAmount");
    fails(t.hold(vault, USDC), "BadRecipient");
    fails(t.create(scam), "already in use");
}
#[test]
fn held_record_from_another_vault_is_refused() {
    let mut t = T::new(); let (_, maya, bad) = t.keys(); let id = t.hold(t.scam, USDC).unwrap();
    let h = Held::try_deserialize(&mut &t.svm.get_account(&t.held_key(id)).unwrap().data[..]).unwrap();
    assert_eq!((h.vault, h.recipient, h.amount), (t.vault, t.scam, USDC));
    // The attacker makes their own vault and tries to use its powers on Rosa's payment.
    let (rk, rv) = (t.rosa.insecure_clone(), t.vault);
    t.rosa = bad.insecure_clone();
    t.vault = Pubkey::find_program_address(&[b"vault", bad.pubkey().as_ref(), t.mint.as_ref()], &second_look::ID).0;
    fails(t.create(bad.pubkey()), "BadGuardian");
    fails(t.create(Pubkey::default()), "BadGuardian");
    t.create(maya.pubkey()).unwrap();
    let theirs = t.vault; t.vault = rv; let held = t.held_key(id); t.vault = theirs;
    MintTo::new(&mut t.svm, &rk, &t.mint, &ata(&theirs, &t.mint), START).token_program_id(&TOKEN).send().unwrap();
    let a = acc::ApprovePayment { guardian: maya.pubkey(), vault: theirs, owner: bad.pubkey(), mint: t.mint, vault_tokens: ata(&theirs, &t.mint),
        destination: ata(&t.scam, &t.mint), held, token_program: TOKEN };
    fails(t.go(&maya, a, ix::ApprovePayment {}), "Constraint");
    let a = acc::StopPayment { signer: bad.pubkey(), vault: theirs, owner: bad.pubkey(), held };
    fails(t.go(&bad, a, ix::StopPayment {}), "Constraint");
    t.rosa = rk; t.vault = rv; t.stop(&maya, id).unwrap();
}
#[test]
fn guardian_approves_one_urgent_payment() {
    let mut t = T::new(); let (_, maya, _) = t.keys(); let shop = t.shop;
    let other = t.hold(shop, 10 * USDC).unwrap();
    let id = t.hold(shop, 2_000 * USDC).unwrap(); // over the daily limit
    t.approve_to(&maya, id, shop).unwrap();
    assert_eq!((t.bal(shop), t.bal(t.vault)), (2_000 * USDC, START - 2_000 * USDC));
    assert_eq!((t.v().reserved, t.v().held_count), (10 * USDC, 1));
    fails(t.approve_to(&maya, id, shop), "AccountNotInitialized");
    fails(t.stop(&maya, id), "AccountNotInitialized");
    fails(t.release_to(other, shop), "StillOnHold");
    fails(t.pay(shop, USDC), "NotTrusted");
    // Like any held payment, it leaves the instant limit alone.
    t.trust(&maya, shop).unwrap(); t.pay(shop, LIMIT).unwrap();
    fails(t.pay(shop, 1), "OverDailyLimit");
}
#[test]
fn only_the_guardian_can_approve_and_never_redirect() {
    let mut t = T::new(); let (rosa, maya, bad) = t.keys(); let (shop, scam) = (t.shop, t.scam);
    let id = t.hold(shop, 100 * USDC).unwrap();
    fails(t.approve_to(&rosa, id, shop), "NotAllowed");
    fails(t.approve_to(&bad, id, shop), "NotAllowed");
    fails(t.approve_to(&maya, id, maya.pubkey()), "ConstraintTokenOwner");
    fails(t.approve_to(&maya, id, scam), "ConstraintTokenOwner");
    assert_eq!((t.bal(t.vault), t.bal(shop)), (START, 0));
    t.stop(&rosa, id).unwrap();
    fails(t.approve_to(&maya, id, shop), "AccountNotInitialized");
}
#[test]
fn removed_guardian_cannot_approve() {
    let mut t = T::new(); let (rosa, maya, _) = t.keys(); let scam = t.scam;
    t.own(&rosa, ix::RequestRemoval {}).unwrap(); t.skip(REMOVAL_SECONDS); t.own(&rosa, ix::FinishRemoval {}).unwrap();
    let id = t.hold(scam, USDC).unwrap();
    fails(t.approve_to(&maya, id, scam), "NotAllowed");
    fails(t.approve_to(&rosa, id, scam), "NotAllowed");
}
