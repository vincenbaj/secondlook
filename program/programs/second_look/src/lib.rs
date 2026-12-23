//! Second Look: a token vault that holds risky payments so a trusted relative can stop them.
//!
//! The owner spends. The guardian can stop held payments, approve them early and
//! choose trusted recipients. The guardian can't start a payment or change where
//! one goes.
use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token::{self, Mint, Token, TokenAccount, TransferChecked},
};

declare_id!("F9NAihyEcqEuV3xd8Q4GR2Cdt4qzK4NeLyinmSK49Xt3");

/// How long a risky payment waits.
pub const HOLD_SECONDS: i64 = 24 * 60 * 60;
/// How long removing the guardian takes. Longer than any hold, on purpose.
pub const REMOVAL_SECONDS: i64 = 72 * 60 * 60;
/// Hourly spending slots. 25 slots always cover at least the last full 24 hours.
const SLOTS: usize = 25;

#[program]
pub mod second_look {
    use super::*;

    /// Creates a vault for one token. The daily limit can't be changed later,
    /// because raising it would be an easy way around the hold.
    pub fn create_vault(ctx: Context<CreateVault>, guardian: Pubkey, daily_limit: u64) -> Result<()> {
        check_guardian(&guardian, &ctx.accounts.owner.key())?;
        let v = &mut ctx.accounts.vault;
        v.owner = ctx.accounts.owner.key();
        v.guardian = guardian;
        v.mint = ctx.accounts.mint.key();
        v.daily_limit = daily_limit;
        v.hour = Clock::get()?.unix_timestamp / 3600;
        v.bump = ctx.bumps.vault;
        Ok(())
    }

    /// Guardian marks a wallet as trusted.
    pub fn trust(ctx: Context<TrustRecipient>, recipient: Pubkey) -> Result<()> {
        ctx.accounts.trusted.bump = ctx.bumps.trusted;
        emit!(TrustChanged { vault: ctx.accounts.vault.key(), recipient, trusted: true });
        Ok(())
    }

    /// Guardian stops trusting a wallet.
    pub fn untrust(ctx: Context<UntrustRecipient>, recipient: Pubkey) -> Result<()> {
        emit!(TrustChanged { vault: ctx.accounts.vault.key(), recipient, trusted: false });
        Ok(())
    }

    /// Pays at once. Allowed only for a trusted recipient within the daily
    /// limit, or when the vault has no guardian.
    pub fn pay_now(ctx: Context<PayNow>, amount: u64) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;
        let v = &mut ctx.accounts.vault;
        v.check_available(amount, ctx.accounts.vault_tokens.amount)?;
        let total = v.spent_with(amount, now)?;
        if v.has_guardian() {
            require!(ctx.accounts.trusted.is_some(), Error::NotTrusted);
            require!(total <= v.daily_limit, Error::OverDailyLimit);
        }
        v.record(amount)?;
        let a = &ctx.accounts;
        send(&a.vault, &a.vault_tokens, &a.destination, &a.mint, &a.token_program, amount)?;
        emit!(PaidNow { vault: a.vault.key(), recipient: a.destination.owner, amount });
        Ok(())
    }

    /// Puts a payment on hold for 24 hours and sets the money aside.
    pub fn request_payment(ctx: Context<RequestPayment>, recipient: Pubkey, amount: u64) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;
        let vault_key = ctx.accounts.vault.key();
        require!(recipient != vault_key, Error::BadRecipient);
        let v = &mut ctx.accounts.vault;
        v.check_available(amount, ctx.accounts.vault_tokens.amount)?;
        let release_at = now.checked_add(HOLD_SECONDS).ok_or(Error::Overflow)?;
        ctx.accounts.held.set_inner(Held {
            vault: vault_key,
            id: v.next_id,
            recipient,
            amount,
            release_at,
            bump: ctx.bumps.held,
        });
        v.reserved = v.reserved.checked_add(amount).ok_or(Error::Overflow)?;
        v.held_count = v.held_count.checked_add(1).ok_or(Error::Overflow)?;
        emit!(PaymentHeld { vault: vault_key, id: v.next_id, recipient, amount, release_at });
        v.next_id = v.next_id.checked_add(1).ok_or(Error::Overflow)?;
        Ok(())
    }

    /// Owner or guardian stops a held payment. The money never left the vault.
    pub fn stop_payment(ctx: Context<StopPayment>) -> Result<()> {
        let (id, amount) = (ctx.accounts.held.id, ctx.accounts.held.amount);
        let v = &mut ctx.accounts.vault;
        v.settle(amount)?;
        emit!(PaymentStopped { vault: v.key(), id, amount, by: ctx.accounts.signer.key() });
        Ok(())
    }

    /// Sends a held payment once its 24 hours are over. Anyone may call this,
    /// but the money can only go to the recipient set at the start.
    pub fn release_payment(ctx: Context<ReleasePayment>) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;
        let h = &ctx.accounts.held;
        require!(now >= h.release_at, Error::StillOnHold);
        let (id, amount, recipient) = (h.id, h.amount, h.recipient);
        ctx.accounts.vault.settle(amount)?;
        let a = &ctx.accounts;
        send(&a.vault, &a.vault_tokens, &a.destination, &a.mint, &a.token_program, amount)?;
        emit!(PaymentReleased { vault: a.vault.key(), id, recipient, amount });
        Ok(())
    }

    /// Guardian lets one held payment go out before its 24 hours are over. The
    /// recipient and amount stay as the owner set them, and nobody becomes trusted.
    pub fn approve_payment(ctx: Context<ApprovePayment>) -> Result<()> {
        let h = &ctx.accounts.held;
        let (id, amount, recipient) = (h.id, h.amount, h.recipient);
        ctx.accounts.vault.settle(amount)?;
        let a = &ctx.accounts;
        send(&a.vault, &a.vault_tokens, &a.destination, &a.mint, &a.token_program, amount)?;
        emit!(PaymentApproved { vault: a.vault.key(), id, recipient, amount, by: a.guardian.key() });
        Ok(())
    }

    /// Owner asks to remove the guardian. Nothing changes for 72 hours.
    pub fn request_removal(ctx: Context<OwnerOnly>) -> Result<()> {
        let v = &mut ctx.accounts.vault;
        require!(v.has_guardian(), Error::NoGuardian);
        require!(v.removal_at == 0, Error::RemovalPending);
        v.removal_at = Clock::get()?.unix_timestamp.checked_add(REMOVAL_SECONDS).ok_or(Error::Overflow)?;
        emit!(RemovalRequested { vault: v.key(), guardian: v.guardian, removal_at: v.removal_at });
        Ok(())
    }

    /// Owner changes their mind and keeps the guardian.
    pub fn cancel_removal(ctx: Context<OwnerOnly>) -> Result<()> {
        let v = &mut ctx.accounts.vault;
        require!(v.removal_at != 0, Error::NoRemovalPending);
        v.removal_at = 0;
        Ok(())
    }

    /// Completes the removal after 72 hours, once no payment is on hold.
    pub fn finish_removal(ctx: Context<OwnerOnly>) -> Result<()> {
        let v = &mut ctx.accounts.vault;
        require!(v.removal_at != 0, Error::NoRemovalPending);
        require!(Clock::get()?.unix_timestamp >= v.removal_at, Error::RemovalTooEarly);
        require!(v.held_count == 0, Error::PaymentsOnHold);
        v.guardian = Pubkey::default();
        v.removal_at = 0;
        // A later guardian starts with an empty trusted list.
        v.epoch = v.epoch.checked_add(1).ok_or(Error::Overflow)?;
        Ok(())
    }

    /// Owner adds a guardian to a vault that has none.
    pub fn add_guardian(ctx: Context<OwnerOnly>, guardian: Pubkey) -> Result<()> {
        let v = &mut ctx.accounts.vault;
        require!(!v.has_guardian(), Error::HasGuardian);
        check_guardian(&guardian, &v.owner)?;
        v.guardian = guardian;
        Ok(())
    }
}

fn check_guardian(guardian: &Pubkey, owner: &Pubkey) -> Result<()> {
    require!(guardian != owner && *guardian != Pubkey::default(), Error::BadGuardian);
    Ok(())
}

fn send<'info>(
    vault: &Account<'info, Vault>,
    from: &Account<'info, TokenAccount>,
    to: &Account<'info, TokenAccount>,
    mint: &Account<'info, Mint>,
    program: &Program<'info, Token>,
    amount: u64,
) -> Result<()> {
    let seeds: &[&[u8]] = &[b"vault", vault.owner.as_ref(), vault.mint.as_ref(), &[vault.bump]];
    token::transfer_checked(
        CpiContext::new_with_signer(
            program.key(),
            TransferChecked {
                from: from.to_account_info(),
                mint: mint.to_account_info(),
                to: to.to_account_info(),
                authority: vault.to_account_info(),
            },
            &[seeds],
        ),
        amount,
        mint.decimals,
    )
}

#[account]
#[derive(InitSpace)]
pub struct Vault {
    pub owner: Pubkey,
    /// All zeros means there is no guardian.
    pub guardian: Pubkey,
    pub mint: Pubkey,
    pub daily_limit: u64,
    /// Total set aside for held payments.
    pub reserved: u64,
    pub held_count: u32,
    pub next_id: u64,
    /// When removal may finish, or 0 if none was requested.
    pub removal_at: i64,
    /// Goes up on each guardian removal, which retires the old trusted list.
    pub epoch: u32,
    /// The hour that `spent` is current to.
    pub hour: i64,
    /// Instant payments per hour.
    pub spent: [u64; SLOTS],
    pub bump: u8,
}

impl Vault {
    pub fn has_guardian(&self) -> bool {
        self.guardian != Pubkey::default()
    }

    fn check_available(&self, amount: u64, balance: u64) -> Result<()> {
        require!(amount > 0, Error::ZeroAmount);
        let free = balance.checked_sub(self.reserved).ok_or(Error::NotEnoughMoney)?;
        require!(amount <= free, Error::NotEnoughMoney);
        Ok(())
    }

    /// Clears slots that are now too old, then returns the day's total plus `amount`.
    fn spent_with(&mut self, amount: u64, now: i64) -> Result<u64> {
        let hour = now / 3600;
        if hour > self.hour {
            let steps = (hour - self.hour).min(SLOTS as i64);
            for h in (hour - steps + 1)..=hour {
                self.spent[(h % SLOTS as i64) as usize] = 0;
            }
            self.hour = hour;
        }
        let sum = self.spent.iter().try_fold(amount, |a, s| a.checked_add(*s));
        Ok(sum.ok_or(Error::Overflow)?)
    }

    fn record(&mut self, amount: u64) -> Result<()> {
        let slot = &mut self.spent[(self.hour % SLOTS as i64) as usize];
        *slot = slot.checked_add(amount).ok_or(Error::Overflow)?;
        Ok(())
    }

    fn settle(&mut self, amount: u64) -> Result<()> {
        self.reserved = self.reserved.checked_sub(amount).ok_or(Error::Overflow)?;
        self.held_count = self.held_count.checked_sub(1).ok_or(Error::Overflow)?;
        Ok(())
    }
}

/// Exists only while a recipient is trusted.
#[account]
#[derive(InitSpace)]
pub struct Trusted {
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Held {
    pub vault: Pubkey,
    pub id: u64,
    pub recipient: Pubkey,
    pub amount: u64,
    pub release_at: i64,
    pub bump: u8,
}

#[derive(Accounts)]
pub struct CreateVault<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    pub mint: Account<'info, Mint>,
    #[account(init, payer = owner, space = 8 + Vault::INIT_SPACE,
        seeds = [b"vault", owner.key().as_ref(), mint.key().as_ref()], bump)]
    pub vault: Box<Account<'info, Vault>>,
    // Someone else can create this account first, so it may already exist.
    #[account(init_if_needed, payer = owner,
        associated_token::mint = mint, associated_token::authority = vault)]
    pub vault_tokens: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(recipient: Pubkey)]
pub struct TrustRecipient<'info> {
    #[account(mut)]
    pub guardian: Signer<'info>,
    #[account(has_one = guardian @ Error::NotAllowed)]
    pub vault: Box<Account<'info, Vault>>,
    #[account(init, payer = guardian, space = 8 + Trusted::INIT_SPACE,
        seeds = [b"trusted", vault.key().as_ref(), &vault.epoch.to_le_bytes(), recipient.as_ref()], bump)]
    pub trusted: Account<'info, Trusted>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(recipient: Pubkey)]
pub struct UntrustRecipient<'info> {
    #[account(mut)]
    pub guardian: Signer<'info>,
    #[account(has_one = guardian @ Error::NotAllowed)]
    pub vault: Box<Account<'info, Vault>>,
    #[account(mut, close = guardian,
        seeds = [b"trusted", vault.key().as_ref(), &vault.epoch.to_le_bytes(), recipient.as_ref()], bump = trusted.bump)]
    pub trusted: Account<'info, Trusted>,
}

#[derive(Accounts)]
pub struct PayNow<'info> {
    pub owner: Signer<'info>,
    #[account(mut, has_one = owner @ Error::NotAllowed, has_one = mint)]
    pub vault: Box<Account<'info, Vault>>,
    pub mint: Account<'info, Mint>,
    #[account(mut, associated_token::mint = mint, associated_token::authority = vault)]
    pub vault_tokens: Account<'info, TokenAccount>,
    #[account(mut, token::mint = mint, constraint = destination.key() != vault_tokens.key() @ Error::BadRecipient)]
    pub destination: Account<'info, TokenAccount>,
    #[account(seeds = [b"trusted", vault.key().as_ref(), &vault.epoch.to_le_bytes(), destination.owner.as_ref()], bump = trusted.bump)]
    pub trusted: Option<Account<'info, Trusted>>,
    pub token_program: Program<'info, Token>,
}

#[derive(Accounts)]
pub struct RequestPayment<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(mut, has_one = owner @ Error::NotAllowed)]
    pub vault: Box<Account<'info, Vault>>,
    #[account(associated_token::mint = vault.mint, associated_token::authority = vault)]
    pub vault_tokens: Account<'info, TokenAccount>,
    #[account(init, payer = owner, space = 8 + Held::INIT_SPACE,
        seeds = [b"held", vault.key().as_ref(), &vault.next_id.to_le_bytes()], bump)]
    pub held: Account<'info, Held>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct StopPayment<'info> {
    #[account(constraint = signer.key() == vault.owner || (vault.has_guardian() && signer.key() == vault.guardian) @ Error::NotAllowed)]
    pub signer: Signer<'info>,
    #[account(mut, has_one = owner)]
    pub vault: Box<Account<'info, Vault>>,
    /// CHECK: must match the vault's owner; only receives the rent refund.
    #[account(mut)]
    pub owner: UncheckedAccount<'info>,
    #[account(mut, close = owner, has_one = vault,
        seeds = [b"held", vault.key().as_ref(), &held.id.to_le_bytes()], bump = held.bump)]
    pub held: Account<'info, Held>,
}

#[derive(Accounts)]
pub struct ReleasePayment<'info> {
    #[account(mut, has_one = owner, has_one = mint)]
    pub vault: Box<Account<'info, Vault>>,
    /// CHECK: must match the vault's owner; only receives the rent refund.
    #[account(mut)]
    pub owner: UncheckedAccount<'info>,
    pub mint: Account<'info, Mint>,
    #[account(mut, associated_token::mint = mint, associated_token::authority = vault)]
    pub vault_tokens: Account<'info, TokenAccount>,
    #[account(mut, token::mint = mint, token::authority = held.recipient)]
    pub destination: Account<'info, TokenAccount>,
    #[account(mut, close = owner, has_one = vault,
        seeds = [b"held", vault.key().as_ref(), &held.id.to_le_bytes()], bump = held.bump)]
    pub held: Account<'info, Held>,
    pub token_program: Program<'info, Token>,
}

#[derive(Accounts)]
pub struct ApprovePayment<'info> {
    pub guardian: Signer<'info>,
    #[account(mut, has_one = guardian @ Error::NotAllowed, has_one = owner, has_one = mint)]
    pub vault: Box<Account<'info, Vault>>,
    /// CHECK: must match the vault's owner; only receives the rent refund.
    #[account(mut)]
    pub owner: UncheckedAccount<'info>,
    pub mint: Account<'info, Mint>,
    #[account(mut, associated_token::mint = mint, associated_token::authority = vault)]
    pub vault_tokens: Account<'info, TokenAccount>,
    #[account(mut, token::mint = mint, token::authority = held.recipient)]
    pub destination: Account<'info, TokenAccount>,
    #[account(mut, close = owner, has_one = vault,
        seeds = [b"held", vault.key().as_ref(), &held.id.to_le_bytes()], bump = held.bump)]
    pub held: Account<'info, Held>,
    pub token_program: Program<'info, Token>,
}

#[derive(Accounts)]
pub struct OwnerOnly<'info> {
    pub owner: Signer<'info>,
    #[account(mut, has_one = owner @ Error::NotAllowed)]
    pub vault: Box<Account<'info, Vault>>,
}

#[event]
pub struct PaidNow { pub vault: Pubkey, pub recipient: Pubkey, pub amount: u64 }
#[event]
pub struct PaymentHeld { pub vault: Pubkey, pub id: u64, pub recipient: Pubkey, pub amount: u64, pub release_at: i64 }
#[event]
pub struct PaymentStopped { pub vault: Pubkey, pub id: u64, pub amount: u64, pub by: Pubkey }
#[event]
pub struct PaymentReleased { pub vault: Pubkey, pub id: u64, pub recipient: Pubkey, pub amount: u64 }
#[event]
pub struct PaymentApproved { pub vault: Pubkey, pub id: u64, pub recipient: Pubkey, pub amount: u64, pub by: Pubkey }
#[event]
pub struct TrustChanged { pub vault: Pubkey, pub recipient: Pubkey, pub trusted: bool }
#[event]
pub struct RemovalRequested { pub vault: Pubkey, pub guardian: Pubkey, pub removal_at: i64 }

#[error_code]
pub enum Error {
    #[msg("You can't do this on this vault")]
    NotAllowed,
    #[msg("This recipient isn't trusted, so the payment must be held")]
    NotTrusted,
    #[msg("This goes over the daily limit, so the payment must be held")]
    OverDailyLimit,
    #[msg("This payment is still on hold")]
    StillOnHold,
    #[msg("Not enough money available")]
    NotEnoughMoney,
    #[msg("The amount must be above zero")]
    ZeroAmount,
    #[msg("The guardian must be a different, valid wallet")]
    BadGuardian,
    #[msg("The vault can't pay itself")]
    BadRecipient,
    #[msg("This vault already has a guardian")]
    HasGuardian,
    #[msg("This vault has no guardian")]
    NoGuardian,
    #[msg("Removal was already requested")]
    RemovalPending,
    #[msg("No removal was requested")]
    NoRemovalPending,
    #[msg("The 72-hour removal wait isn't over")]
    RemovalTooEarly,
    #[msg("Settle the held payments first")]
    PaymentsOnHold,
    #[msg("Number out of range")]
    Overflow,
}
