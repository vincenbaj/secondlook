// Runs the demo's hold and stop on Solana devnet with shared test wallets.
// Visitors choose only the step: amounts, recipient and network are fixed here.
import { createHash } from 'node:crypto';
import { ComputeBudgetProgram, Connection, Keypair, PublicKey, SystemProgram, Transaction, TransactionInstruction } from '@solana/web3.js';

const key = s => new PublicKey(s);
const PROGRAM = key('F9NAihyEcqEuV3xd8Q4GR2Cdt4qzK4NeLyinmSK49Xt3');
const VAULT = key('9iNPa1osLDXXi421DkxjyLSqvDVqvjvBGYmVayjyZbEK');
const MINT = key('3iVVvb838uUNeWF7iiTVU2PuhmymUwpTHPRu11t9PacD');
const SCAMMER = key('WyYhAbEZtXEPoSG9gGMrYutMVV9oanWhtyFUtbDd7By');
const TOKENS = PublicKey.findProgramAddressSync(
  [VAULT.toBuffer(), key('TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA').toBuffer(), MINT.toBuffer()],
  key('ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL'))[0];
const AMOUNTS = [2400, 400];
const MAX_OPEN = 40;          // stop taking new holds past this, so nobody can fill the vault
const STALE = 23 * 3600;      // holds with less time left than this were abandoned over an hour ago
const TIDY_AT = 6;            // only look for abandoned holds once a few have built up
const HELD_COUNT = 120, NEXT_ID = 124, HELD_SIZE = 97, HELD_RELEASE = 88;

const net = new Connection('https://api.devnet.solana.com', { commitment: 'confirmed' });
const wallet = name => Keypair.fromSecretKey(Uint8Array.from(JSON.parse(process.env[name])));
const u64 = n => { const b = Buffer.alloc(8); b.writeBigUInt64LE(BigInt(n)); return b; };
const code = name => createHash('sha256').update('global:' + name).digest().subarray(0, 8);
const heldAt = id => PublicKey.findProgramAddressSync([Buffer.from('held'), VAULT.toBuffer(), u64(id)], PROGRAM)[0];
const meta = (pubkey, isWritable = false, isSigner = false) => ({ pubkey, isWritable, isSigner });
const wait = ms => new Promise(r => setTimeout(r, ms));

const stopIx = (signer, owner, held) => new TransactionInstruction({
  programId: PROGRAM, data: code('stop_payment'),
  keys: [meta(signer, false, true), meta(VAULT, true), meta(owner, true), meta(held, true)],
});

async function send(who, ...steps) {
  const { blockhash } = await net.getLatestBlockhash();
  const tx = new Transaction({ feePayer: who.publicKey, recentBlockhash: blockhash });
  // A random compute limit keeps two visitors' transactions from being identical and counting as one.
  tx.add(ComputeBudgetProgram.setComputeUnitLimit({ units: 150_000 + Math.floor(Math.random() * 50_000) }), ...steps);
  tx.sign(who);
  const sig = await net.sendRawTransaction(tx.serialize());
  for (let i = 0; i < 14; i++) {
    await wait(700);
    const s = (await net.getSignatureStatuses([sig])).value[0];
    if (s?.err) throw new Error('refused on chain');
    if (s && s.confirmationStatus !== 'processed') return sig;
  }
  throw new Error('not confirmed in time');
}

async function abandoned() {
  const now = Date.now() / 1000;
  const open = await net.getProgramAccounts(PROGRAM, { filters: [{ dataSize: HELD_SIZE }, { memcmp: { offset: 8, bytes: VAULT.toBase58() } }] });
  return open.filter(h => Number(h.account.data.readBigInt64LE(HELD_RELEASE)) - now < STALE).slice(0, 4);
}

async function hold(amount) {
  const rosa = wallet('DEMO_ROSA_KEY');
  for (let i = 0; ; i++) {
    try {
      const vault = await net.getAccountInfo(VAULT);
      const count = vault.data.readUInt32LE(HELD_COUNT);
      const old = i || count < TIDY_AT ? [] : await abandoned();
      if (count - old.length >= MAX_OPEN) throw new Error('too many open holds');
      const id = Number(vault.data.readBigUInt64LE(NEXT_ID));
      const ask = new TransactionInstruction({
        programId: PROGRAM,
        data: Buffer.concat([code('request_payment'), SCAMMER.toBuffer(), u64(amount * 1e6)]),
        keys: [meta(rosa.publicKey, true, true), meta(VAULT, true), meta(TOKENS), meta(heldAt(id), true), meta(SystemProgram.programId)],
      });
      // The first try also tidies up holds that earlier visitors left behind.
      const tidy = old.map(h => stopIx(rosa.publicKey, rosa.publicKey, h.pubkey));
      return { id, sig: await send(rosa, ...tidy, ask) };
    } catch (e) {
      // Two visitors can ask for the same number at once; try again with the next one.
      if (i === 5 || ['not confirmed in time', 'too many open holds'].includes(e.message)) throw e;
      await wait(200 + Math.random() * 1200);
    }
  }
}

async function stop(id) {
  const maya = wallet('DEMO_MAYA_KEY'), rosa = wallet('DEMO_ROSA_KEY');
  return { sig: await send(maya, stopIx(maya.publicKey, rosa.publicKey, heldAt(id))) };
}

const reply = (status, body) => Response.json(body, { status, headers: { 'Cache-Control': 'no-store' } });

export async function POST(request) {
  let b;
  try { b = JSON.parse((await request.text()).slice(0, 200)); } catch { return reply(400, { error: 'bad request' }); }
  const okHold = b?.action === 'hold' && AMOUNTS.includes(b.amount);
  const okStop = b?.action === 'stop' && Number.isSafeInteger(b.id) && b.id >= 0;
  if (!okHold && !okStop) return reply(400, { error: 'bad request' });
  try { return reply(200, okHold ? await hold(b.amount) : await stop(b.id)); }
  catch (e) { console.error(b.action, String(e.message).split('\n')[0]); return reply(503, { error: 'devnet unavailable' }); }
}
