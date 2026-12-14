//! The network side of friend leagues: iroh connects the apps directly (through a relay
//! when a direct path is blocked), and iroh-gossip spreads messages to everyone in a league.
//!
//! Nothing starts until the player is in a league. Everything received is checked in
//! `league.rs` before it is stored: messages are only data, never trusted as they are.

use crate::game;
use crate::{league, lock, time::now, AppState};
use iroh::{endpoint::presets, protocol::Router, Endpoint, EndpointId, SecretKey};
use iroh_gossip::{Event, Gossip, GossipReceiver, GossipSender, TopicId, ALPN};
use n0_future::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// Whatever gives access to the app's state: the running app, or a test harness.
pub trait Host: Clone + Send + Sync + 'static {
    fn app_state(&self) -> &AppState;
}

impl Host for AppHandle {
    fn app_state(&self) -> &AppState {
        self.state::<AppState>().inner()
    }
}

const MAX_MESSAGE: usize = 64 * 1024;
const CHUNK: usize = 40;
/// Rough size budget for one chunk, well below MAX_MESSAGE.
const CHUNK_BYTES: usize = 40 * 1024;
const HELLO_EVERY: Duration = Duration::from_secs(60);

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Wire {
    /// "I'm here": signed presence, the members we know and how far each one's log goes.
    Hello { league: String, from: String, at: i64, sig: String, members: Vec<league::Member>, heads: Vec<(String, i64)> },
    /// A piece of one player's log of orders and trades.
    Events { league: String, player: String, events: Vec<league::Event> },
    /// "Please witness this order": the player's signed request, before it goes in the log.
    Intent { league: String, player: String, ev: Box<league::Event>, sig: String },
    /// "I saw it arrive at this time": a witness's signed answer to an intent.
    Receipt { league: String, intent: String, witness: String, at: i64, sig: String },
}

/// A witness's answer: who, when, and their signature.
pub type Receipt = (String, i64, String);

struct Topic {
    sender: GossipSender,
    neighbors: Arc<AtomicUsize>,
    task: tauri::async_runtime::JoinHandle<()>,
}

struct Node {
    endpoint: Endpoint,
    gossip: Gossip,
    _router: Router,
    topics: HashMap<String, Topic>,
}

#[derive(Default)]
pub struct P2p {
    node: tokio::sync::Mutex<Option<Node>>,
    /// Orders of ours waiting for a witness, by intent fingerprint.
    waiters: std::sync::Mutex<HashMap<String, tokio::sync::oneshot::Sender<Receipt>>>,
}

/// How long to wait for another member to witness an order.
const WITNESS_WAIT: Duration = Duration::from_secs(10);
/// A witness only signs orders whose stated time is this close to its own clock.
const WITNESS_FRESH: i64 = 60;

/// Our network address (public key) as hex. Works before the network is started.
pub fn node_id(secret: &[u8; 32]) -> String {
    game::hex(SecretKey::from_bytes(secret).public().as_bytes())
}

fn endpoint_id(hex: &str) -> Option<EndpointId> {
    let b: [u8; 32] = game::unhex(hex)?.try_into().ok()?;
    EndpointId::from_bytes(&b).ok()
}

fn encode(w: &Wire) -> Option<bytes::Bytes> {
    let v = serde_json::to_vec(w).ok()?;
    (v.len() < MAX_MESSAGE - 1024).then(|| v.into())
}

impl P2p {
    async fn start<H: Host>(&self, app: &H) -> Result<tokio::sync::MutexGuard<'_, Option<Node>>, String> {
        let mut guard = self.node.lock().await;
        if guard.is_none() {
            let secret = league::net_secret(lock(app.app_state())?.conn())?;
            let endpoint = Endpoint::builder(presets::N0)
                .secret_key(SecretKey::from_bytes(&secret))
                .bind()
                .await
                .map_err(|e| format!("Could not start the league network: {e}"))?;
            let gossip = Gossip::builder().max_message_size(MAX_MESSAGE).spawn(endpoint.clone());
            let router = Router::builder(endpoint.clone()).accept(ALPN, gossip.clone()).spawn();
            *guard = Some(Node { endpoint, gossip, _router: router, topics: HashMap::new() });
        }
        Ok(guard)
    }

    /// Joins every league stored on this computer. Called at startup.
    pub async fn start_all<H: Host>(&self, app: &H) -> Result<(), String> {
        let ids: Vec<String> = league::headers(lock(app.app_state())?.conn())?.into_iter().map(|h| h.id).collect();
        for id in ids {
            self.join(app, &id, Vec::new()).await?;
        }
        Ok(())
    }

    /// Connects to a league's topic, using the given addresses plus every member we know.
    pub async fn join<H: Host>(&self, app: &H, id: &str, extra: Vec<String>) -> Result<(), String> {
        let (h, mut nodes, me) = {
            let db = lock(app.app_state())?;
            let h = league::header(db.conn(), id)?.ok_or("League not found")?;
            let me = node_id(&league::net_secret(db.conn())?);
            let nodes: Vec<String> = league::members(db.conn(), id)?.into_iter().map(|m| m.node).collect();
            (h, nodes, me)
        };
        nodes.extend(extra);
        nodes.sort();
        nodes.dedup();
        let bootstrap: Vec<EndpointId> = nodes.iter().filter(|n| **n != me).filter_map(|n| endpoint_id(n)).collect();
        let mut guard = self.start(app).await?;
        let node = guard.as_mut().ok_or("The network is not started")?;
        if node.topics.contains_key(id) {
            if let Some(t) = node.topics.get(id) {
                let _ = t.sender.join_peers(bootstrap).await;
            }
            return Ok(());
        }
        let topic = node
            .gossip
            .subscribe(TopicId::from_bytes(h.topic()), bootstrap)
            .await
            .map_err(|e| format!("Could not connect to the league: {e}"))?;
        let (sender, receiver) = topic.split();
        let neighbors = Arc::new(AtomicUsize::new(0));
        let task = tauri::async_runtime::spawn(run_topic(app.clone(), id.to_string(), sender.clone(), receiver, neighbors.clone()));
        node.topics.insert(id.to_string(), Topic { sender, neighbors, task });
        Ok(())
    }

    pub async fn leave(&self, id: &str) {
        if let Some(node) = self.node.lock().await.as_mut() {
            if let Some(t) = node.topics.remove(id) {
                t.task.abort();
            }
        }
    }

    /// Sends one of our new events to everyone in the league right away.
    pub async fn publish(&self, league_id: &str, player: &str, ev: &league::Event) {
        let msg = Wire::Events { league: league_id.to_string(), player: player.to_string(), events: vec![ev.clone()] };
        self.broadcast(league_id, &msg).await;
    }

    async fn broadcast(&self, league_id: &str, msg: &Wire) -> bool {
        if let (Some(node), Some(bytes)) = (self.node.lock().await.as_ref(), encode(msg)) {
            if let Some(topic) = node.topics.get(league_id) {
                return topic.sender.broadcast(bytes).await.is_ok();
            }
        }
        false
    }

    /// Asks the other apps in the league to witness an order (or cancel) of ours, and returns
    /// the first receipt. Without one, the order cannot go in the log.
    pub async fn witness(&self, league_id: &str, player: &str, ev: &league::Event, sig: &str) -> Result<Receipt, String> {
        const NOBODY: &str = "Nobody else in the league is online right now. A league order must be confirmed by another player, so try again when someone is online.";
        if self.neighbors(league_id).await == 0 {
            return Err(NOBODY.into());
        }
        let intent = league::intent_hex(league_id, player, ev);
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.waiters.lock().map_err(|_| "Intern feil")?.insert(intent.clone(), tx);
        let msg = Wire::Intent { league: league_id.to_string(), player: player.to_string(), ev: Box::new(ev.clone()), sig: sig.to_string() };
        let sent = self.broadcast(league_id, &msg).await;
        let answer = if sent { tokio::time::timeout(WITNESS_WAIT, rx).await.ok().and_then(|r| r.ok()) } else { None };
        if let Ok(mut w) = self.waiters.lock() {
            w.remove(&intent);
        }
        answer.ok_or_else(|| NOBODY.to_string())
    }

    fn deliver(&self, intent: &str, r: Receipt) {
        if let Some(tx) = self.waiters.lock().ok().and_then(|mut w| w.remove(intent)) {
            let _ = tx.send(r);
        }
    }

    /// How many other apps we are directly connected to in this league.
    pub async fn neighbors(&self, league_id: &str) -> usize {
        self.node.lock().await.as_ref().and_then(|n| n.topics.get(league_id)).map(|t| t.neighbors.load(Ordering::Relaxed)).unwrap_or(0)
    }

    pub async fn running(&self) -> bool {
        self.node.lock().await.is_some()
    }

    pub async fn shutdown(&self) {
        if let Some(node) = self.node.lock().await.take() {
            for (_, t) in node.topics {
                t.task.abort();
            }
            let _ = node.gossip.shutdown().await;
            node.endpoint.close().await;
        }
    }
}

async fn run_topic<H: Host>(app: H, id: String, sender: GossipSender, mut rx: GossipReceiver, neighbors: Arc<AtomicUsize>) {
    let mut tick = tokio::time::interval(HELLO_EVERY);
    loop {
        tokio::select! {
            ev = rx.next() => {
                match ev {
                    Some(Ok(Event::Received(msg))) => handle(&app, &id, &sender, &msg.content).await,
                    Some(Ok(Event::NeighborUp(_))) => {
                        neighbors.store(rx.neighbors().count(), Ordering::Relaxed);
                        send_hello(&app, &id, &sender).await;
                    }
                    Some(Ok(_)) => neighbors.store(rx.neighbors().count(), Ordering::Relaxed),
                    Some(Err(_)) | None => break,
                }
            }
            _ = tick.tick() => {
                send_hello(&app, &id, &sender).await;
                if rx.neighbors().count() == 0 {
                    // Nobody connected: try every member we know again.
                    let nodes = member_nodes(&app, &id);
                    if !nodes.is_empty() {
                        let _ = sender.join_peers(nodes).await;
                    }
                }
            }
        }
    }
    neighbors.store(0, Ordering::Relaxed);
}

fn member_nodes<H: Host>(app: &H, id: &str) -> Vec<EndpointId> {
    let Ok(db) = lock(app.app_state()) else { return Vec::new() };
    let me = league::net_secret(db.conn()).map(|s| node_id(&s)).unwrap_or_default();
    league::members(db.conn(), id).unwrap_or_default().into_iter().filter(|m| m.node != me).filter_map(|m| endpoint_id(&m.node)).collect()
}

fn hello<H: Host>(app: &H, id: &str) -> Result<Wire, String> {
    let db = lock(app.app_state())?;
    let t = now();
    let me = game::identity(db.conn(), t)?;
    let h = league::header(db.conn(), id)?.ok_or("League not found")?;
    // Refresh our own record so a new nickname reaches everyone.
    let node = node_id(&league::net_secret(db.conn())?);
    let mine = league::member(db.conn(), id, &me.player_id())?;
    if mine.as_ref().map(|m| m.nickname != me.nickname || m.node != node).unwrap_or(true) {
        league::announce(db.conn(), &me, &h, &node, t)?;
    }
    league::mark_seen(db.conn(), id, &me.player_id(), t, &league::sign_presence(&me, id, t), t)?;
    Ok(Wire::Hello {
        league: id.to_string(),
        from: me.player_id(),
        at: t,
        sig: league::sign_presence(&me, id, t),
        members: league::members(db.conn(), id)?,
        heads: league::heads(db.conn(), id)?,
    })
}

async fn send_hello<H: Host>(app: &H, id: &str, sender: &GossipSender) {
    if let Some(bytes) = hello(app, id).ok().as_ref().and_then(encode) {
        let _ = sender.broadcast(bytes).await;
    }
}

/// What to do with a message: store what checks out, and work out what the sender is missing.
fn process<H: Host>(app: &H, id: &str, content: &[u8]) -> Result<(Vec<Wire>, Vec<EndpointId>), String> {
    let wire: Wire = serde_json::from_slice(content).map_err(|_| "ugyldig melding")?;
    let db = lock(app.app_state())?;
    let h = league::header(db.conn(), id)?.ok_or("ukjent liga")?;
    let t = now();
    let mut replies = Vec::new();
    let mut new_nodes = Vec::new();
    match wire {
        Wire::Hello { league: l, from, at, sig, members, heads } if l == id => {
            for m in members.iter().take(league::MAX_MEMBERS) {
                if league::merge_member(db.conn(), &h, m, t)? {
                    new_nodes.extend(endpoint_id(&m.node));
                }
            }
            league::mark_seen(db.conn(), id, &from, at, &sig, t)?;
            let theirs: HashMap<&str, i64> = heads.iter().take(league::MAX_MEMBERS).map(|(p, s)| (p.as_str(), *s)).collect();
            for (player, mine) in league::heads(db.conn(), id)? {
                let have = theirs.get(player.as_str()).copied().unwrap_or(0).max(0);
                if have >= mine {
                    continue;
                }
                // Chunks start at fixed places, so several apps answering send identical
                // messages, which gossip sends only once.
                let mut from_seq = have + 1;
                for _ in 0..3 {
                    let mut chunk = league::events_from(db.conn(), id, &player, from_seq, CHUNK)?;
                    // Orders with a public timestamp are big (about 9 KB), so a chunk also stops by size.
                    let mut size = 0;
                    if let Some(cut) = chunk.iter().position(|v| {
                        size += 600 + v.tsa.len();
                        size > CHUNK_BYTES
                    }) {
                        chunk.truncate(cut.max(1));
                    }
                    let Some(last) = chunk.last().map(|v| v.seq) else { break };
                    replies.push(Wire::Events { league: id.to_string(), player: player.clone(), events: chunk });
                    from_seq = last + 1;
                    if from_seq > mine {
                        break;
                    }
                }
            }
        }
        Wire::Events { league: l, player, events } if l == id => {
            league::merge_events(db.conn(), &h, &player, &events, t)?;
        }
        Wire::Intent { league: l, player, ev, sig } if l == id => {
            // Witness an order from another member: sign the time we saw it arrive.
            let me = game::identity(db.conn(), t)?;
            let fresh = (t - ev.ts).abs() <= WITNESS_FRESH && matches!(ev.kind.as_str(), "order" | "cancel");
            if player != me.player_id()
                && fresh
                && !h.ended(t)
                && league::member(db.conn(), id, &player)?.is_some()
                && league::intent_signed(id, &player, &ev, &sig)
            {
                let intent = league::intent_hex(id, &player, &ev);
                let sig = league::sign_receipt(&me, id, &intent, t);
                replies.push(Wire::Receipt { league: id.to_string(), intent, witness: me.player_id(), at: t, sig });
            }
        }
        Wire::Receipt { league: l, intent, witness, at, sig } if l == id && league::receipt_ok(id, &intent, &witness, at, &sig) => {
            app.app_state().p2p.deliver(&intent, (witness, at, sig));
        }
        _ => {}
    }
    Ok((replies, new_nodes))
}

async fn handle<H: Host>(app: &H, id: &str, sender: &GossipSender, content: &[u8]) {
    let Ok((replies, new_nodes)) = process(app, id, content) else { return };
    if !new_nodes.is_empty() {
        let _ = sender.join_peers(new_nodes).await;
    }
    for r in &replies {
        if let Some(bytes) = encode(r) {
            let _ = sender.broadcast(bytes).await;
        }
    }
}

/// Three apps over the real network. Run with: cargo test live_league -- --ignored --nocapture
#[cfg(test)]
mod live {
    use super::*;
    use crate::{db::Db, net::Net};
    use std::sync::Mutex;

    #[derive(Clone)]
    struct App(Arc<AppState>);
    impl Host for App {
        fn app_state(&self) -> &AppState {
            &self.0
        }
    }

    fn app() -> App {
        App(Arc::new(AppState { db: Mutex::new(Db::memory()), net: Net::new().unwrap(), p2p: P2p::default() }))
    }

    fn me(a: &App) -> game::Identity {
        game::identity(lock(a.app_state()).unwrap().conn(), now()).unwrap()
    }

    fn node(a: &App) -> String {
        node_id(&league::net_secret(lock(a.app_state()).unwrap().conn()).unwrap())
    }

    /// Places and fills an order the way the app does: ask for a witness, sign and store, share.
    async fn trade(x: &App, h: &league::Header, qty: f64) {
        let me = me(x);
        let t = now();
        let mut ev = league::Event {
            kind: "order".into(),
            ts: t,
            symbol: "EQNR.OL".into(),
            name: "Equinor".into(),
            side: "buy".into(),
            qty,
            otype: "market".into(),
            valid_to: t + crate::orders::MARKET_VALID,
            currency: "NOK".into(),
            ..Default::default()
        };
        let sig = league::sign_intent(&me, &h.id, &ev);
        for _ in 0..60 {
            if x.0.p2p.neighbors(&h.id).await > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let started = std::time::Instant::now();
        let (w, at, wsig) = x.0.p2p.witness(&h.id, &me.player_id(), &ev, &sig).await.expect("vitne");
        println!("   vitnet på {:.1}s", started.elapsed().as_secs_f64());
        (ev.witness, ev.w_at, ev.w_sig) = (w, at, wsig);
        let o = league::append(lock(x.app_state()).unwrap().conn_mut(), &me, h, ev, now()).unwrap();
        x.0.p2p.publish(&h.id, &me.player_id(), &o).await;
        let f = league::Event {
            kind: "fill".into(),
            ts: o.w_at,
            of: o.seq,
            symbol: o.symbol.clone(),
            name: o.name.clone(),
            side: o.side.clone(),
            qty,
            price: 250.0,
            currency: "NOK".into(),
            fx: 1.0,
            fee: game::fee_for(qty * 250.0, "NOK"),
            ..Default::default()
        };
        let f = league::append(lock(x.app_state()).unwrap().conn_mut(), &me, h, f, now()).unwrap();
        x.0.p2p.publish(&h.id, &me.player_id(), &f).await;
    }

    /// An order made alone, timed by a real public clock.
    async fn solo(x: &App, h: &league::Header, qty: f64) {
        let me = me(x);
        let t = now();
        let mut ev = league::Event {
            kind: "order".into(),
            ts: t,
            symbol: "EQNR.OL".into(),
            name: "Equinor".into(),
            side: "buy".into(),
            qty,
            otype: "limit".into(),
            limit: 1.0,
            valid_to: t + 86_400,
            currency: "NOK".into(),
            ..Default::default()
        };
        let (tok, at, who) = crate::tsa::stamp(&league::intent_digest(&h.id, &me.player_id(), &ev)).await.expect("nettklokke");
        println!("   tidsstempel fra {who}");
        (ev.w_at, ev.tsa) = (at, data_encoding::BASE64.encode(&tok));
        let o = league::append(lock(x.app_state()).unwrap().conn_mut(), &me, h, ev, now()).unwrap();
        x.0.p2p.publish(&h.id, &me.player_id(), &o).await;
    }

    fn count(x: &App, h: &league::Header, p: &str) -> usize {
        league::events(lock(x.app_state()).unwrap().conn(), &h.id, p).unwrap().len()
    }

    async fn wait(what: &str, mut ok: impl FnMut() -> bool) {
        let start = std::time::Instant::now();
        while !ok() {
            assert!(start.elapsed() < Duration::from_secs(150), "gav opp: {what}");
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        println!("OK etter {:>5.1}s: {what}", start.elapsed().as_secs_f64());
    }

    #[test]
    #[ignore]
    fn live_league() {
        tauri::async_runtime::block_on(async {
            let (a, b, c) = (app(), app(), app());
            // A makes a league and an invite.
            let (ia, ib, ic) = (me(&a), me(&b), me(&c));
            let (na, nb, nc) = (node(&a), node(&b), node(&c));
            let h = league::create(lock(a.app_state()).unwrap().conn(), &ia, &na, "Testliga", 30, "NOK", 100_000.0, now()).unwrap();
            a.0.p2p.join(&a, &h.id, vec![]).await.unwrap();
            let code_a = league::invite(&h, std::slice::from_ref(&na));
            // Alone in the league, an order cannot be witnessed.
            let lonely = league::Event { kind: "order".into(), ts: now(), ..Default::default() };
            assert!(a.0.p2p.witness(&h.id, &ia.player_id(), &lonely, "").await.is_err());
            // B joins with A's invite and trades, with A as witness.
            let (h2, nodes) = league::parse_invite(&code_a).unwrap();
            league::join(lock(b.app_state()).unwrap().conn(), &ib, &nb, &h2, now()).unwrap();
            b.0.p2p.join(&b, &h.id, nodes).await.unwrap();
            let pa = ia.player_id();
            let pb = ib.player_id();
            let pc = ic.player_id();
            wait("A ser B som medlem", || league::member(lock(a.app_state()).unwrap().conn(), &h.id, &pb).unwrap().is_some()).await;
            trade(&b, &h, 10.0).await;
            wait("A har B sin ordre og handel", || count(&a, &h, &pb) == 2).await;
            // C joins with an invite that only B made: a friend of a friend.
            let code_b = league::invite(&h, std::slice::from_ref(&nb));
            let (h3, nodes) = league::parse_invite(&code_b).unwrap();
            league::join(lock(c.app_state()).unwrap().conn(), &ic, &nc, &h3, now()).unwrap();
            c.0.p2p.join(&c, &h.id, nodes).await.unwrap();
            wait("C kjenner A (fikk medlemslisten via B)", || league::member(lock(c.app_state()).unwrap().conn(), &h.id, &pa).unwrap().is_some()).await;
            wait("C har B sin gamle handel", || count(&c, &h, &pb) == 2).await;
            wait("A ser C som medlem", || league::member(lock(a.app_state()).unwrap().conn(), &h.id, &pc).unwrap().is_some()).await;
            // A trades while everyone is connected; it reaches C.
            trade(&a, &h, 4.0).await;
            wait("C har A sin nye handel", || count(&c, &h, &pa) == 2).await;
            let seen = |x: &App, p: &str| now() - league::member(lock(x.app_state()).unwrap().conn(), &h.id, p).unwrap().map(|m| m.last_seen).unwrap_or(0) < league::ONLINE_SECS;
            wait("A ser at B og C er online", || seen(&a, &pb) && seen(&a, &pc)).await;
            println!("Naboer: A={} B={} C={}", a.0.p2p.neighbors(&h.id).await, b.0.p2p.neighbors(&h.id).await, c.0.p2p.neighbors(&h.id).await);
            // A goes offline, B trades with C as witness, A comes back and catches up.
            a.0.p2p.shutdown().await;
            trade(&b, &h, 1.0).await;
            wait("C får B sin handel mens A er offline", || count(&c, &h, &pb) == 4).await;
            a.0.p2p.start_all(&a).await.unwrap();
            wait("A henter inn det som skjedde mens den var offline", || count(&a, &h, &pb) == 4).await;
            for x in [&a, &b, &c] {
                let log = league::plain(&league::events(lock(x.app_state()).unwrap().conn(), &h.id, &pb).unwrap());
                assert!(league::audit(&h, &log).is_empty());
            }
            // B and C go offline. A, alone, places orders with a public timestamp; they reach
            // B and C when those come back.
            b.0.p2p.shutdown().await;
            c.0.p2p.shutdown().await;
            wait("A er alene", || true).await;
            for q in [2.0, 3.0, 5.0] {
                solo(&a, &h, q).await;
            }
            assert_eq!(count(&b, &h, &pa), 2);
            b.0.p2p.start_all(&b).await.unwrap();
            c.0.p2p.start_all(&c).await.unwrap();
            wait("B får A sine tre ordrer gjort alene", || count(&b, &h, &pa) == 5).await;
            wait("C får dem også", || count(&c, &h, &pa) == 5).await;
            let got = league::plain(&league::events(lock(c.app_state()).unwrap().conn(), &h.id, &pa).unwrap());
            assert_eq!(got.iter().filter(|v| v.solo()).count(), 3);
            println!("Invitasjonskode ({} tegn): {code_b}", code_b.len());
            for x in [&a, &b, &c] {
                x.0.p2p.shutdown().await;
            }
        });
    }
}
