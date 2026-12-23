// Prepares a new family's test wallet on Solana devnet.
// One transaction pays both phones a little test SOL, creates the vault with its
// guardian and adds test money. The owner's phone must sign it before it counts.
import { Connection, Keypair, PublicKey, SystemProgram, Transaction, TransactionInstruction } from '@solana/web3.js';

const key = s => new PublicKey(s);
const PROGRAM = key('F9NAihyEcqEuV3xd8Q4GR2Cdt4qzK4NeLyinmSK49Xt3');
const MINT = key('EvKHzLoSsde2AdpSD6to2PggfaLE3TtG3MYqgCswkUpP');
const TOKEN = key('TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA');
const ATA = key('ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL');
const OWNER_SOL = 7_000_000, GUARDIAN_SOL = 3_000_000, RESERVE = 5_000_000; // lamports
const MONEY = 3000, LIMIT = 500;
const PER_HOUR = 6; // per address and server instance; a light brake, not a hard limit

const net = new Connection('https://api.devnet.solana.com', 'confirmed');
const u64 = n => { const b = Buffer.alloc(8); b.writeBigUInt64LE(BigInt(n)); return b; };
const pda = (seeds, program) => PublicKey.findProgramAddressSync(seeds, program)[0];
const meta = (pubkey, isWritable = false, isSigner = false) => ({ pubkey, isWritable, isSigner });
const reply = (status, body) => Response.json(body, { status, headers: { 'Cache-Control': 'no-store' } });
const seen = new Map();

function wallet(s) {
  if (typeof s !== 'string' || s.length > 44) throw 0;
  const k = key(s);
  if (!PublicKey.isOnCurve(k.toBytes())) throw 0;
  return k;
}

function tooMany(request) {
  const ip = request.headers.get('x-real-ip') || 'local', now = Date.now();
  if (seen.size > 5000) seen.clear();
  const recent = (seen.get(ip) || []).filter(t => now - t < 3_600_000);
  if (recent.length >= PER_HOUR) return true;
  seen.set(ip, [...recent, now]);
  return false;
}

export async function POST(request) {
  let owner, guardian;
  try {
    const b = JSON.parse((await request.text()).slice(0, 300));
    owner = wallet(b.owner); guardian = wallet(b.guardian);
    if (owner.equals(guardian)) throw 0;
  } catch { return reply(400, { error: 'bad request' }); }
  if (tooMany(request)) return reply(429, { error: 'too many wallets' });
  try {
    const bank = Keypair.fromSecretKey(Uint8Array.from(JSON.parse(process.env.DEMO_FAUCET_KEY)));
    if (await net.getBalance(bank.publicKey) < OWNER_SOL + GUARDIAN_SOL + RESERVE) return reply(503, { error: 'out of test money' });
    const vault = pda([Buffer.from('vault'), owner.toBuffer(), MINT.toBuffer()], PROGRAM);
    const money = pda([vault.toBuffer(), TOKEN.toBuffer(), MINT.toBuffer()], ATA);
    const { blockhash } = await net.getLatestBlockhash();
    const tx = new Transaction({ feePayer: bank.publicKey, recentBlockhash: blockhash }).add(
      SystemProgram.transfer({ fromPubkey: bank.publicKey, toPubkey: owner, lamports: OWNER_SOL }),
      SystemProgram.transfer({ fromPubkey: bank.publicKey, toPubkey: guardian, lamports: GUARDIAN_SOL }),
      new TransactionInstruction({
        programId: PROGRAM,
        data: Buffer.concat([Buffer.from('1dedf7d0c1523687', 'hex'), guardian.toBuffer(), u64(LIMIT * 1e6)]),
        keys: [meta(owner, true, true), meta(MINT), meta(vault, true), meta(money, true), meta(TOKEN), meta(ATA), meta(SystemProgram.programId)],
      }),
      new TransactionInstruction({
        programId: TOKEN, data: Buffer.concat([Buffer.from([7]), u64(MONEY * 1e6)]),
        keys: [meta(MINT, true), meta(money, true), meta(bank.publicKey, false, true)],
      }),
    );
    tx.partialSign(bank);
    return reply(200, { tx: tx.serialize({ requireAllSignatures: false }).toString('base64') });
  } catch (e) { console.error('family', String(e.message).split('\n')[0]); return reply(503, { error: 'devnet unavailable' }); }
}
