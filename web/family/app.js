// Second Look for two people, each on their own phone.
// Each phone makes and keeps its own test key. The invite link carries only the
// helper's public address and first name, after the #, so it never reaches the server.
{
const W = solanaWeb3, K = s => new W.PublicKey(s), $ = i => document.getElementById(i);
const PROGRAM = K('F9NAihyEcqEuV3xd8Q4GR2Cdt4qzK4NeLyinmSK49Xt3'), MINT = K('EvKHzLoSsde2AdpSD6to2PggfaLE3TtG3MYqgCswkUpP');
const TOKEN = K('TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA'), ATA = K('ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL'), SYSTEM = W.SystemProgram.programId;
const CODE = { trust: '52d180b608ff958e', untrust: 'b481be65495ef920', pay: '5282f9b9f22cdd61', hold: 'c8d6b55eb25447f7', stop: '3ab539bfcd010fe4', release: '1822bf5691a0b7e9', approve: '157bc38b6b8d22bb', remove: 'a16f8e75360064ef', keep: '56fda0095105244a', finish: '19ce27724bfe2a17', add: 'a7bdaa1b4af0c9f1' };
const PEOPLE = [['shop', 'Hill Street Pharmacy', '6Et9xi75SMWsjM5en4F21TH8mjdD69pw5QiRUaeGXUL5'], ['leo', 'Leo, grandson', 'CFmqqBYRgetcTbwaH6pgyUeK6kazLobbgqYh3JapW6zm'],
  ['garden', 'Garden Supplies Co', 'Cgaxp98LqAAM2Csy3DD2umUAzjenxnbQMvyBfuAG8ZDm'], ['desk', 'Account Recovery Desk', 'WyYhAbEZtXEPoSG9gGMrYutMVV9oanWhtyFUtbDd7By']].map(([id, name, a]) => ({ id, name, key: K(a) }));
const VAULT_SIZE = 353, LOOK_BACK = 60, STORE = 'secondlook-family-1', UNIT = 1e6;
const net = new W.Connection('https://api.devnet.solana.com', 'confirmed');

// ---------- small helpers ----------
const esc = s => String(s).replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
const text = s => new TextEncoder().encode(s), hex = h => Uint8Array.from(h.match(/../g), x => parseInt(x, 16));
const num = (n, size) => { const b = new Uint8Array(size), v = new DataView(b.buffer); size === 8 ? v.setBigUint64(0, BigInt(n), true) : v.setUint32(0, n, true); return b; };
const join = (...p) => { const o = new Uint8Array(p.reduce((n, x) => n + x.length, 0)); let i = 0; for (const x of p) { o.set(x, i); i += x.length; } return o; };
const pda = (seeds, program = PROGRAM) => W.PublicKey.findProgramAddressSync(seeds, program)[0];
const ata = o => pda([o.toBytes(), TOKEN.toBytes(), MINT.toBytes()], ATA);
const vaultOf = o => pda([text('vault'), o.toBytes(), MINT.toBytes()]);
const usd = n => (n / UNIT).toLocaleString('en-US', { minimumFractionDigits: n % UNIT ? 2 : 0, maximumFractionDigits: 2 });
const wait = ms => new Promise(r => setTimeout(r, ms));
const now = () => Date.now() / 1000;
const left = t => { const s = t - now(); if (s <= 0) return 'now'; const h = Math.ceil(s / 3600); return h > 1 ? `in ${h} hours` : `in ${Math.max(1, Math.ceil(s / 60))} minutes`; };
const when = t => new Date(t * 1000).toLocaleString([], { weekday: 'short', hour: '2-digit', minute: '2-digit' });
const cleanName = s => String(s || '').replace(/[^\p{L}\p{M}\p{N} .'’-]/gu, '').trim().slice(0, 24);

// ---------- what this phone remembers ----------
let me = null, canSave = true;
try { me = JSON.parse(localStorage.getItem(STORE)); } catch { canSave = false; }
if (me && !(['owner', 'guardian'].includes(me.role) && Array.isArray(me.secret))) me = null;
const save = () => { try { localStorage.setItem(STORE, JSON.stringify(me)); } catch { canSave = false; } };
let pair = me && W.Keypair.fromSecretKey(Uint8Array.from(me.secret));
function become(role, extra) { pair = W.Keypair.generate(); me = { role, secret: [...pair.secretKey], ...extra }; save(); }

let invite = null;
function readLink() {
  invite = null;
  const p = new URLSearchParams(location.hash.slice(1));
  if (!p.get('from')) return;
  try { const k = K(p.get('from')); if (W.PublicKey.isOnCurve(k.toBytes())) invite = { key: k, name: cleanName(p.get('name')) || 'Your relative' }; } catch {}
}
const myLink = () => `${location.origin}/family#from=${pair.publicKey}&name=${encodeURIComponent(me.name)}`;

// ---------- reading devnet ----------
let seenAlerts = new Set(), vaults = [], screen = 'home', busy = '', loaded = false, offline = false, sendTo = '';
function readVault(key, d) {
  const v = new DataView(d.buffer, d.byteOffset, d.byteLength), at = o => new W.PublicKey(d.slice(o, o + 32)), n = o => Number(v.getBigUint64(o, true));
  let spent = 0; const hour = n(144), h = Math.floor(now() / 3600);
  for (let i = 0; i < 25; i++) { const slotHour = hour - ((hour - i) % 25 + 25) % 25; if (h - slotHour < 25) spent += n(152 + i * 8); }
  return { key, owner: at(8), guardian: at(40), limit: n(104), reserved: n(112), heldCount: v.getUint32(120, true), next: n(124), removal: n(132), epoch: v.getUint32(140, true), spent };
}
const hasGuardian = v => !v.guardian.equals(W.PublicKey.default);
const trustKey = (v, p) => pda([text('trusted'), v.key.toBytes(), num(v.epoch, 4), p.key.toBytes()]);
const heldKey = (v, id) => pda([text('held'), v.key.toBytes(), num(id, 8)]);

async function loadVault(key) {
  const first = await net.getAccountInfo(key);
  if (!first) return null;
  const v = readVault(key, first.data);
  const ids = []; for (let i = v.next - 1; i >= Math.max(0, v.next - LOOK_BACK) && v.heldCount; i--) ids.push(i);
  const got = await net.getMultipleAccountsInfo([ata(key), ...PEOPLE.map(p => trustKey(v, p)), ...ids.map(i => heldKey(v, i))]);
  v.balance = got[0] ? Number(new DataView(got[0].data.buffer, got[0].data.byteOffset).getBigUint64(64, true)) : 0;
  v.trusted = PEOPLE.filter((p, i) => got[1 + i]?.owner.equals(PROGRAM)).map(p => p.id);
  v.held = ids.flatMap((id, i) => {
    const a = got[1 + PEOPLE.length + i]; if (!a?.owner.equals(PROGRAM)) return [];
    const d = new DataView(a.data.buffer, a.data.byteOffset), to = new W.PublicKey(a.data.slice(48, 80));
    return [{ id, to, name: PEOPLE.find(p => p.key.equals(to))?.name || 'Unknown address', amount: Number(d.getBigUint64(80, true)), release: Number(d.getBigInt64(88, true)) }];
  });
  return v;
}
async function refresh() {
  if (!me) return;
  const who = pair;
  try {
    if (me.role === 'owner') vaults = [await loadVault(vaultOf(who.publicKey))].filter(Boolean);
    else {
      if (!me.vaults?.length) {
        const found = await net.getProgramAccounts(PROGRAM, { dataSlice: { offset: 0, length: 0 }, filters: [{ dataSize: VAULT_SIZE }, { memcmp: { offset: 40, bytes: who.publicKey.toBase58() } }] });
        if (found.length && who === pair) { me.vaults = found.slice(0, 5).map(f => f.pubkey.toBase58()); save(); }
      }
      vaults = (await Promise.all((me.vaults || []).map(k => loadVault(K(k))))).filter(Boolean);
    }
    if (who !== pair) return;
    offline = false; loaded = true; await noticeChanges();
    if (who !== pair) return;
    const alerts = me.role === 'guardian' ? vaults.flatMap(v => [...v.held.map(h => v.key + h.id), v.removal && v.key + 'r']).filter(Boolean) : [];
    if (!busy && alerts.some(a => !seenAlerts.has(a))) say(''); // an old message shouldn't sit above a new alert
    seenAlerts = new Set(alerts);
  } catch (e) { offline = true; }
  draw();
}
// Finds out from devnet whether a settled payment was approved or stopped.
async function wasApproved(v, id) {
  const [last] = await net.getSignaturesForAddress(heldKey(v, id), { limit: 1 }, 'confirmed');
  const tx = last && await net.getTransaction(last.signature, { commitment: 'confirmed', maxSupportedTransactionVersion: 0 });
  if (!tx?.meta) throw new Error('not visible yet');
  return tx.meta.logMessages.some(l => l.includes('Instruction: ApprovePayment'));
}
// Tells the owner when the other phone stopped or approved a held payment.
async function noticeChanges() {
  if (me.role !== 'owner' || !vaults[0]) return;
  const open = vaults[0].held, before = me.open || [];
  const gone = before.filter(b => !open.some(h => h.id === b.id));
  const settled = gone.find(b => b.release > now() && b.id !== me.mine), who = me;
  if (settled) {
    let approved;
    try { approved = await wasApproved(vaults[0], settled.id); } catch { return; } // look again on the next refresh
    if (who !== me) return;
    say(approved ? `${me.helper} approved your ${usd(settled.amount)} USDC payment${settled.name ? ` to ${settled.name}` : ''}. It has been sent.` : `${me.helper} stopped your ${usd(settled.amount)} USDC payment. The money is still yours.`);
  }
  me.open = open.map(({ id, amount, release, name }) => ({ id, amount, release, name })); save();
}

// ---------- sending to devnet ----------
const meta = (pubkey, isWritable = false, isSigner = false) => ({ pubkey, isWritable, isSigner });
const step = (code, keys, ...data) => new W.TransactionInstruction({ programId: PROGRAM, keys, data: join(hex(CODE[code]), ...data) });
async function confirm(sig) {
  for (let i = 0; i < 30; i++) {
    await wait(900);
    const s = (await net.getSignatureStatuses([sig])).value[0];
    if (s?.err) throw new Error('refused');
    if (s && s.confirmationStatus !== 'processed') return;
  }
  throw new Error('slow');
}
async function run(...steps) {
  const { blockhash } = await net.getLatestBlockhash();
  const tx = new W.Transaction({ feePayer: pair.publicKey, recentBlockhash: blockhash }).add(...steps);
  tx.sign(pair);
  await confirm(await net.sendRawTransaction(tx.serialize()));
}
const asOwner = v => [meta(pair.publicKey, false, true), meta(v.key, true)];
const stopStep = (v, id) => step('stop', [meta(pair.publicKey, false, true), meta(v.key, true), meta(v.owner, true), meta(heldKey(v, id), true)]);
const approveStep = (v, h) => step('approve', [meta(pair.publicKey, false, true), meta(v.key, true), meta(v.owner, true), meta(MINT), meta(ata(v.key), true), meta(ata(h.to), true), meta(heldKey(v, h.id), true), meta(TOKEN)]);
const holdStep = (v, p, amount) => step('hold', [meta(pair.publicKey, true, true), meta(v.key, true), meta(ata(v.key)), meta(heldKey(v, v.next), true), meta(SYSTEM)], p.key.toBytes(), num(amount, 8));
const payStep = (v, p, amount) => step('pay', [...asOwner(v), meta(MINT), meta(ata(v.key), true), meta(ata(p.key), true), meta(v.trusted.includes(p.id) ? trustKey(v, p) : PROGRAM), meta(TOKEN)], num(amount, 8));

async function create() {
  const r = await fetch('/api/family', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ owner: pair.publicKey.toBase58(), guardian: me.helperKey }) });
  if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error || 'setup');
  const tx = W.Transaction.from(Uint8Array.from(atob((await r.json()).tx), c => c.charCodeAt(0)));
  tx.partialSign(pair);
  await confirm(await net.sendRawTransaction(tx.serialize()));
}
const why = e => {
  const m = String(e?.message || e);
  if (m.includes('out of test money')) return 'The test money has run out. Please tell the person who shared this page.';
  if (m.includes('too many wallets')) return 'Too many wallets were made from here. Try again in an hour.';
  if (m.includes('NotEnoughMoney')) return 'There isn’t enough money available for that.';
  if (m.includes('AccountNotInitialized')) return 'This payment was already stopped or sent.';
  if (m.includes('StillOnHold')) return 'This payment is still on hold.';
  if (m.includes('PaymentsOnHold')) return 'Settle the held payments first.';
  if (m.includes('insufficient') || m.includes('no record of a prior credit')) return 'This phone has run out of test SOL for fees. Start over to get a new test wallet.';
  if (m === 'slow') return 'Devnet is slow. Wait a moment and check whether it went through before trying again.';
  return 'That didn’t go through. Check your connection and try again.';
};
function say(t, bad) { $('msg').textContent = t; $('msg').className = 'msg' + (bad ? ' err' : ''); if (t) $('msg').scrollIntoView({ block: 'nearest' }); }
async function act(label, work, done) {
  if (busy) return;
  busy = label; say(''); draw();
  try { await work(); if (done) say(done); } catch (e) { console.warn(e); say(why(e), true); }
  await refresh(); busy = ''; draw();
}

// ---------- screens ----------
const btn = (a, label, c = '', extra = '') => `<button data-a="${a}" class="${c}" ${extra} ${busy ? 'disabled' : ''}>${busy === a + (extra.match(/data-id="(\w+)"/)?.[1] || '') ? 'One moment…' : label}</button>`;
const h1 = t => `<h1 tabindex="-1">${t}</h1>`;
const restart = () => screen === 'restart' ? `<div class="card"><h2>Start over on this phone?</h2><p>This deletes this phone’s test key. You can’t get this test wallet back.</p>${btn('wipe', 'Yes, start over', 'stop')}${btn('home', 'Keep it')}</div>` : btn('restart', 'Start over on this phone', 'link');

function welcome() {
  if (invite) return `${h1(`${esc(invite.name)} wants to look out for you`)}<div class="card"><ul><li>Payments to people ${esc(invite.name)} trusts go out at once, up to a daily limit.</li><li>Other payments wait 24 hours, unless ${esc(invite.name)} approves them sooner.</li><li>${esc(invite.name)} can stop a payment, but can never take your money.</li></ul>
    <p><b>Only continue if ${esc(invite.name)} told you about this link.</b> If you’re not sure, call them first.</p>${btn('accept', 'Set up my test wallet', 'go')}</div><p class="dim">Use this same browser each time. If you opened this inside WhatsApp or Telegram, open it in Safari or Chrome first.</p>`;
  if (screen === 'helper') return `${h1('Who will you look out for?')}<form class="card" data-f="helper"><label>Your first name<input id="name" type="text" maxlength="24" autocomplete="given-name" required></label><label>Their first name<input id="them" type="text" maxlength="24" autocomplete="off" required></label><button class="go">Make my invite link</button></form>${btn('home', 'Back', 'link')}`;
  return `${h1('Try Second Look with someone you trust')}<div class="card"><p>You need two people and two phones. One person has the wallet. The other looks out for them.</p>${btn('helper', 'I’ll look out for someone', 'go')}<p class="dim">Will someone look out for you? Ask them to start and send you their link.</p></div>`;
}
function guardianHome() {
  if (!loaded) return `${h1('Opening…')}`;
  const them = esc(me.them);
  if (!vaults.length) return `${h1(`Send this link to ${them}`)}<div class="card"><p class="url">${esc(myLink())}</p>${btn('copy', 'Copy link', 'go')}<a class="btn" href="https://wa.me/?text=${encodeURIComponent(`Hi ${me.them}, it’s ${me.name}. This is the test wallet I told you about: ${myLink()}`)}" target="_blank" rel="noopener">Share on WhatsApp</a><p class="dim">Tell ${them} it’s coming, so they know it’s really you. This page changes when they’re ready.</p></div>`;
  // Approving can't be undone, so it gets a screen of its own.
  for (const v of vaults) for (const h of v.held) if (screen === `approve ${v.key} ${h.id}` && v.guardian.equals(pair.publicKey))
    return `${h1(`Have you spoken to ${them}?`)}<div class="card alert"><div><p class="big">${usd(h.amount)} USDC</p><p>from ${them} to <b>${esc(h.name)}</b></p></div><ul><li>Call ${them} on the number you already know.</li><li>Ask who the money is for.</li><li>Ask if someone told them to hurry, or to keep it secret. If so, it’s probably a scam.</li></ul><p><b>Once it’s sent, you can’t get it back.</b></p>${btn('approve', 'We spoke. Send it now', 'go', `data-id="${h.id}" data-v="${v.key}"`)}${btn('home', 'Go back')}</div>`;
  return vaults.map(v => {
    const tag = vaults.length > 1 ? ` <span class="dim">wallet ${v.key.toBase58().slice(0, 4)}</span>` : '';
    if (!v.guardian.equals(pair.publicKey)) return `${h1(`You no longer look out for ${them}`)}<p>They removed you from the wallet.${tag}</p>`;
    const free = v.balance - v.reserved;
    return `${h1(v.held.length ? `Does this look right?` : `Nothing needs a look`)}${tag}
    ${v.removal ? `<div class="card alert"><h2>${them} asked to remove you</h2><p>It can happen from ${when(v.removal)}. If you didn’t expect this, call ${them}. Someone may be telling them to do it.</p></div>` : ''}
    ${v.held.map(h => { const p = PEOPLE.find(x => x.key.equals(h.to)), t = p && v.trusted.includes(p.id), share = Math.round(100 * h.amount / Math.max(h.amount, free + h.amount));
      return `<div class="card alert"><div><p class="big">${usd(h.amount)} USDC</p><p>from ${them} to <b>${esc(h.name)}</b></p></div><ul>${t ? `<li>You trust them, but it’s over the ${usd(v.limit)} USDC daily limit.</li>` : `<li>You haven’t marked ${esc(h.name)} as trusted.</li>`}${share >= 30 ? `<li>It’s ${share}% of ${them}’s available money.</li>` : ''}</ul><p><b>Call ${them} before you decide.</b> It can go out ${left(h.release)}.</p>${btn('stop', 'Stop payment', 'stop', `data-id="${h.id}" data-v="${v.key}"`)}${btn('ask-approve', 'It’s real and urgent', '', `data-id="${h.id}" data-v="${v.key}"`)}</div>`; }).join('')}
    ${v.held.length ? '' : `<div class="card"><p>When ${them} makes a risky payment, it shows up here. Keep this page open, because this test version can’t send phone alerts yet.</p></div>`}
    <div class="card"><h2>Who can ${them} pay at once?</h2>${PEOPLE.map(p => { const t = v.trusted.includes(p.id); return `<div class="row"><span><b>${p.name}</b><br><span class="dim">${t ? 'Trusted' : 'Always held'}</span></span>${btn(t ? 'untrust' : 'trust', t ? 'Stop trusting' : 'Trust', 'small', `data-id="${p.id}" data-v="${v.key}" aria-label="${t ? 'Stop trusting' : 'Trust'} ${p.name}"`)}</div>`; }).join('')}</div>`;
  }).join('');
}
function ownerHome() {
  const name = esc(me.helper), v = vaults[0];
  if (!loaded) return h1('Opening your wallet…');
  if (!v) return `${h1('Your wallet isn’t ready yet')}<div class="card"><p>Setup didn’t finish. Nothing was lost.</p>${btn('create', 'Try again', 'go')}</div>`;
  const free = v.balance - v.reserved, guarded = hasGuardian(v);
  if (screen === 'send') return `${h1('Send test money')}<form class="card" data-f="send"><fieldset><legend>Who to?</legend>${PEOPLE.map(p => `<label class="opt"><input type="radio" name="to" value="${p.id}" required><span>${p.name}${guarded ? `<small>${v.trusted.includes(p.id) ? `Trusted, up to ${usd(v.limit)} a day` : `Held for 24 hours, unless ${name} approves it`}</small>` : ''}</span></label>`).join('')}</fieldset><label>How much? (USDC)<input id="amt" type="number" inputmode="decimal" min="0.01" step="0.01" required></label><button class="go" ${busy ? 'disabled' : ''}>${busy ? 'Sending…' : 'Send'}</button></form>${btn('home', 'Back', 'link')}`;
  return `${h1(guarded ? `${name} is looking out for you` : 'No one is looking out for you')}
    <div class="card"><div><p class="dim">You can spend</p><p class="big">${usd(free)}</p><p class="dim">test USDC${v.reserved ? `, plus ${usd(v.reserved)} on hold` : ''}</p></div>${btn('send', 'Send money', 'go')}</div>
    ${v.held.map(h => `<div class="card"><h2>On hold: ${usd(h.amount)} USDC</h2><p>To ${esc(h.name)}. ${h.release <= now() ? 'The 24 hours are over, so you can send it now.' : `Nothing has left your wallet. You can send it from ${when(h.release)}.${guarded ? ` If it’s urgent, call ${name}, who can approve it sooner.` : ''}`}</p>${h.release <= now() ? btn('release', 'Send it now', 'go', `data-id="${h.id}"`) : ''}${btn('cancel', 'Cancel this payment', '', `data-id="${h.id}"`)}</div>`).join('')}
    ${!guarded ? (invite ? `<div class="card"><h2>${esc(invite.name)} offered to look out for you</h2>${btn('add', `Accept ${esc(invite.name)}`, 'go')}</div>` : '<div class="card"><p>Risky payments now go out at once. To add someone, ask them to send you their link.</p></div>')
      : v.removal ? `<div class="card"><h2>Removing ${name}</h2><p>${v.removal <= now() ? 'The 72 hours are over.' : `${name} stays until ${when(v.removal)}. Is someone telling you to do this? Hang up and call ${name}.`}</p>${btn('keep', `Keep ${name}`, 'go')}${v.removal <= now() ? btn('finish', `Remove ${name}`) : ''}</div>`
      : screen === 'remove' ? `<div class="card"><h2>Remove ${name}?</h2><p>This takes 72 hours, and ${name} will see it. If someone on the phone told you to do this, it’s a scam.</p>${btn('home', `Keep ${name}`, 'go')}${btn('remove', `Start removing ${name}`)}</div>` : btn('ask-remove', `Remove ${name}`, 'link')}`;
}
let last = '', lastScreen = '';
function draw() {
  document.body.className = me?.role === 'guardian' || (!me && !invite) ? 'guardian' : '';
  const html = (canSave ? '' : '<div class="card alert"><p>This browser can’t save your test wallet. Turn off private browsing, or use another browser.</p></div>')
    + (offline ? '<div class="card"><p>Can’t reach devnet right now. Trying again…</p></div>' : '')
    + (!me ? welcome() : (me.role === 'owner' ? ownerHome() : guardianHome()) + restart());
  const n = me?.role === 'guardian' ? vaults.reduce((a, v) => a + (v.guardian.equals(pair.publicKey) ? v.held.length + (v.removal ? 1 : 0) : 0), 0) : 0;
  document.title = (n ? `(${n}) ` : '') + 'Second Look for two';
  if (html === last) return;
  // Keep what someone is typing when only the surroundings changed.
  const keep = [...$('app').querySelectorAll('input')].map(i => [i.id || i.value, i.type === 'radio' ? i.checked : i.value]), focus = document.activeElement?.id;
  $('app').innerHTML = last = html;
  const place = `${me?.role} ${screen}`;
  if (place === lastScreen) { for (const [k, val] of keep) { const i = $('app').querySelector(`#${CSS.escape(k)}, input[value="${CSS.escape(k)}"]`); if (i) i.type === 'radio' ? i.checked = val : i.value = val; } if (focus) $(focus)?.focus(); }
  else { $('app').querySelector('h1')?.focus({ preventScroll: true }); scrollTo(0, 0); }
  lastScreen = place;
}

// ---------- what buttons do ----------
const go = s => { screen = s; draw(); };
const DO = {
  home: () => { say(''); go('home'); }, helper: () => go('helper'), send: () => { say(''); go('send'); }, restart: () => go('restart'), 'ask-remove': () => go('remove'),
  accept: () => { become('owner', { helper: invite.name, helperKey: invite.key.toBase58() }); screen = 'home'; loaded = false; act('create', create, 'Your wallet is ready, with 3,000 USDC of test money.'); },
  create: () => act('create', create, 'Your wallet is ready.'),
  copy: async () => { try { await navigator.clipboard.writeText(myLink()); say('Link copied.'); } catch { say('Press and hold the link to copy it.'); } },
  wipe: () => { try { localStorage.removeItem(STORE); } catch {} me = pair = null; vaults = []; loaded = false; say(''); go('home'); },
  stop: (id, v) => act('stop' + id, () => run(stopStep(v, id)), `Stopped. The money is still ${me.them}’s.`),
  'ask-approve': (id, v) => { say(''); go(`approve ${v.key} ${id}`); },
  approve: (id, v) => { const h = v.held.find(x => x.id === +id); act('approve' + id, async () => { await run(approveStep(v, h)); screen = 'home'; }, `Approved. ${usd(h.amount)} USDC went to ${h.name}. The next risky payment will still be held.`); },
  cancel: (id, v) => { me.mine = +id; save(); act('cancel' + id, () => run(stopStep(v, id)), 'Cancelled. The money is still yours.'); },
  release: (id, v) => { const h = v.held.find(x => x.id === +id); me.mine = +id; save(); act('release' + id, () => run(step('release', [meta(v.key, true), meta(v.owner, true), meta(MINT), meta(ata(v.key), true), meta(ata(h.to), true), meta(heldKey(v, id), true), meta(TOKEN)])), 'Sent.'); },
  trust: (id, v) => { const p = PEOPLE.find(x => x.id === id); act('trust' + id, () => run(step('trust', [meta(pair.publicKey, true, true), meta(v.key), meta(trustKey(v, p), true), meta(SYSTEM)], p.key.toBytes())), `${p.name} is trusted. Payments already on hold still wait.`); },
  untrust: (id, v) => { const p = PEOPLE.find(x => x.id === id); act('untrust' + id, () => run(step('untrust', [meta(pair.publicKey, true, true), meta(v.key), meta(trustKey(v, p), true)], p.key.toBytes())), `New payments to ${p.name} will be held.`); },
  remove: (_, v) => { screen = 'home'; act('remove', () => run(step('remove', asOwner(v))), `${me.helper} stays for 72 more hours.`); },
  keep: (_, v) => act('keep', () => run(step('keep', asOwner(v))), `${me.helper} is still looking out for you.`),
  finish: (_, v) => act('finish', () => run(step('finish', asOwner(v))), `${me.helper} has been removed.`),
  add: (_, v) => { const i = invite; act('add', async () => { await run(step('add', asOwner(v), i.key.toBytes())); me.helper = i.name; me.helperKey = i.key.toBase58(); save(); }, `${i.name} is looking out for you.`); },
};
$('app').addEventListener('click', e => {
  const b = e.target.closest('button[data-a]'); if (!b || b.disabled) return;
  DO[b.dataset.a](b.dataset.id, b.dataset.v ? vaults.find(v => v.key.toBase58() === b.dataset.v) : vaults[0]);
});
$('app').addEventListener('submit', e => {
  e.preventDefault(); if (busy) return;
  if (e.target.dataset.f === 'helper') {
    const name = cleanName($('name').value), them = cleanName($('them').value);
    if (!name || !them) return say('Please use letters in both names.', true);
    become('guardian', { name, them }); screen = 'home'; loaded = true; say(''); draw(); refresh(); return;
  }
  const p = PEOPLE.find(x => x.id === new FormData(e.target).get('to')), amount = Math.round(Number($('amt').value) * UNIT);
  if (!p || !(amount > 0)) return say('Choose a person and an amount.', true);
  if (amount > vaults[0].balance - vaults[0].reserved) return say(`You can spend up to ${usd(vaults[0].balance - vaults[0].reserved)} USDC.`, true);
  let held = false;
  act('sending', async () => {
    const v = await loadVault(vaults[0].key); // fresh numbers, in case the other phone changed something
    held = hasGuardian(v) && (!v.trusted.includes(p.id) || v.spent + amount > v.limit);
    await run(held ? holdStep(v, p, amount) : payStep(v, p, amount));
    screen = 'home';
  }).then(() => { if (screen === 'home') say(held ? `On hold. Nothing has left your wallet, and ${me.helper} can check it.` : `Sent ${usd(amount)} USDC to ${p.name}.`); });
});
addEventListener('hashchange', () => { readLink(); draw(); });
readLink(); draw(); refresh();
(async () => { for (;;) { await wait(me?.role === 'guardian' && !vaults.length ? 6000 : 5000); if (me && !busy && !document.hidden) await refresh(); } })();
document.addEventListener('visibilitychange', () => { if (!document.hidden && !busy) refresh(); });
}
