# Second Look: Solana program

A token vault that holds risky payments for 24 hours so a trusted relative can stop them.

**Status:** prototype. Unaudited, so never use it with real money.

## Rules the program enforces
- An instant payment needs a recipient the guardian trusts **and** room in the daily limit. Everything else must be held.
- The owner or guardian can stop a held payment at any time before it is released.
- Only the guardian can approve a held payment early. It covers that one payment and doesn't make the recipient trusted.
- After 24 hours anyone can release a held payment, but only to the original recipient.
- The guardian can never start, redirect or withdraw a payment.
- Removing the guardian takes 72 hours and waits for held payments to settle.
- A new guardian starts with an empty trusted list.
- The daily limit is fixed when the vault is created.

## Known limits
- One vault per owner and token, and one guardian.
- Only instant payments count towards the daily limit. The web demo also counts held ones.
- If a scammer fools the guardian too, an approved payment goes out at once and can't be undone.
- If nobody acts within 24 hours, a held payment can go out.
- The web demo uses this program only for its two scam-payment stories, with shared demo wallets. The two-phone page uses it for everything.
- There are no alerts or AI explanations here. Those belong in the app.

## Run it
Needs Rust and the Solana CLI (built with 1.100.1 and 4.4.2).

- Build: `cargo build-sbf`
- Test: `cargo test --test rules` (16 tests, including attacks and time travel)
- Deploy your own copy and run the story: create `target/deploy/second_look-keypair.json` with `solana-keygen new`, put its address in `declare_id!`, rebuild, then run `./run-live.sh` (needs about 1 devnet SOL in the deployer wallet)

Test wallets live in `keys/`, which git ignores. Never share that folder.
