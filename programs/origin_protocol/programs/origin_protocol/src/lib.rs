use anchor_lang::prelude::*;

declare_id!("5K48SvpPmUMikA8n2cNkr7CKK8NVVh4uCyrzSp1UAHmd");

#[program]
pub mod origin_protocol {
    use super::*;

    pub fn register_content(
        ctx: Context<RegisterContent>,
        content_hash: String,
        snippet: String,
    ) -> Result<()> {
        let record = &mut ctx.accounts.record;
        record.author = *ctx.accounts.author.key;
        record.content_hash = content_hash;
        record.snippet = snippet;
        record.timestamp = Clock::get()?.unix_timestamp;
        Ok(())
    }
}

#[derive(Accounts)]
#[instruction(content_hash: String)]
pub struct RegisterContent<'info> {
    // PDA seeded by "post" + truncated hash (max 32 bytes).
    // This physically prevents duplicate content registration on-chain.
    #[account(
        init,
        payer = author,
        space = 8 + 32 + 4 + 64 + 4 + 50 + 8,
        seeds = [
            b"post", 
            &content_hash.as_bytes()[..content_hash.as_bytes().len().min(32)]
        ],
        bump
    )]
    pub record: Account<'info, ContentRecord>,

    #[account(mut)]
    pub author: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[account]
pub struct ContentRecord {
    pub author: Pubkey,
    pub content_hash: String,
    pub snippet: String,
    pub timestamp: i64,
}
