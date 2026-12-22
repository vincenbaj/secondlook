# Second Look

A Solana wallet concept that holds risky payments for 24 hours, so someone you trust can stop a scam before the money is gone.

- **Try the demo:** https://secondlooksol.vercel.app
- **Program on devnet:** [F9NAihyEcqEuV3xd8Q4GR2Cdt4qzK4NeLyinmSK49Xt3](https://explorer.solana.com/address/F9NAihyEcqEuV3xd8Q4GR2Cdt4qzK4NeLyinmSK49Xt3?cluster=devnet)

## How it works
1. Payments to trusted addresses, within a daily limit, go through at once.
2. Anything else is held for 24 hours.
3. A trusted relative can stop a held payment, but can never move the money.
4. Removing the relative takes 72 hours, so a scammer can't rush someone into switching protection off.

## See it on devnet
- [A 2,400 test USDC scam payment is put on hold](https://explorer.solana.com/tx/3pQHNvw1LbbkYun5DpYHqYuSzaPjtEqqZtjGoqvx89X5UkeqP38zaAER6uddNxbhG9qw3KGTrFqUAtpZmWcDkLSN?cluster=devnet)
- [The relative stops it](https://explorer.solana.com/tx/4Wrpqu3ZiQhMJZU1qDD2vN9MqLFtYHrAfcPvirCEcw7Mkr614XZUxW91j7evhqrtum8xx5zYqPqTV9mfeg5Z3mHb?cluster=devnet)
- [A trusted payment goes through at once](https://explorer.solana.com/tx/2qVpmEbzpVbknPFYutFDvfVmdeLwEqThvsYVXgLrZAsnx4JxE8CDD5bNiiDsaZ2EnNJtEkCDtFkjF9NkyZSkDDKL?cluster=devnet)

## What's here
- `web/`: the clickable demo. Its payments are simulated and its warnings are pre-written.
- `program/`: the Solana program, its tests and [its rules and known limits](program/README.md).

## Status
Early prototype. The demo and the program are not connected yet, alerts and AI explanations are not built, and the program has not been audited. Don't use it with real money.
