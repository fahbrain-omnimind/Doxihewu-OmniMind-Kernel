// SPDX-License-Identifier: Apache-2.0
// See LICENSE for additional Licensed under the Apache License, Version 2.0.
//! cmd.rs — OMNI3 v2: cliente da lane de comando Rust→Python.
//!
//! Complemento de ipc.rs (Py→Rs estado). Envia comandos ao
//! sovereign_command_executor.py via `/tmp/omnimind_sovereign_cmd.sock`.
//!
//! Frame: MAGIC "OMNI3" + version(0x02) + length(u32 BE) + JSON.
//! Auth: HMAC-SHA256("{id}|{op}|{canonical_args}|{ts}") com chave de
//! ~/.config/omnimind/ipc_cmd_key.current (.next como fallback de rotação).
//! Freshness: ts dentro de ±30s. Dedupe/timeout: nunca retry cego — o executor
//! deduplica por `id` numa janela de 10min; ack timeout → status "unknown".
//!
//! Governor lease (fencing token): tabela governor_lease em
//! ~/.config/omnimind/governor_lease.db; epoch monotônico via CAS;
//! expires_at em CLOCK_MONOTONIC (comparável entre processos no mesmo host).
//!
//! 2026-09-22 agent:devin:swe-2-max — v1: módulo + selftest; o wiring no tick
//! do main.rs (governor loop) é o passo seguinte (fase armed).

use rusqlite::Connection;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CMD_SOCKET: &str = "/tmp/omnimind_sovereign_cmd.sock";
const MAGIC: &[u8; 5] = b"OMNI3";
const VERSION: u8 = 2;
const CMD_TIMEOUT_MS: u64 = 5000;
const MAX_PAYLOAD: usize = 4 * 1024 * 1024;
const LEASE_TTL_S: f64 = 45.0;
const HOLDER: &str = "rust-primary";

#[derive(Debug, Clone, serde::Serialize)]
pub struct CmdAck {
    pub id: String,
    pub status: String,
    pub detail: Value,
    pub exec_ms: f64,
}

fn config_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("OMNIMIND_CONFIG_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/home/fahbrain"))
        .join(".config/omnimind")
}

/// CLOCK_MONOTONIC em segundos — mesma base de time.monotonic() do Python.
pub fn mono_now() -> f64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as f64 + ts.tv_nsec as f64 / 1e9
}

fn hmac_keys() -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for name in ["ipc_cmd_key.current", "ipc_cmd_key.next"] {
        if let Ok(k) = std::fs::read(config_dir().join(name)) {
            let k: Vec<u8> = k
                .into_iter()
                .take_while(|b| !b.is_ascii_whitespace())
                .collect();
            if !k.is_empty() {
                out.push(k);
            }
        }
    }
    out
}

fn sign(id: &str, op: &str, canonical_args: &str, ts: f64) -> String {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    let Some(key) = hmac_keys().into_iter().next() else {
        return String::new();
    };
    let ts_json = serde_json::to_string(&ts).unwrap_or_else(|_| ts.to_string());
    let msg = format!("{id}|{op}|{canonical_args}|{ts_json}");
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&key).unwrap_or_else(|_| unreachable!());
    mac.update(msg.as_bytes());
    let tag = mac.finalize().into_bytes();
    tag.iter().map(|b| format!("{b:02x}")).collect()
}

fn canonical_args(args: &Value) -> String {
    // JSON com chaves ordenadas — espelha _canonical_args do executor Python
    // (json.dumps(sort_keys=True, separators=(',',':'), ensure_ascii=False)).
    fn ser(v: &Value, out: &mut String) {
        match v {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) => out.push_str(&n.to_string()),
            Value::String(s) => out.push_str(&serde_json::to_string(s).unwrap_or_default()),
            Value::Array(a) => {
                out.push('[');
                for (i, item) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    ser(item, out);
                }
                out.push(']');
            }
            Value::Object(m) => {
                out.push('{');
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort();
                for (i, k) in keys.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&serde_json::to_string(k).unwrap_or_default());
                    out.push(':');
                    ser(&m[*k], out);
                }
                out.push('}');
            }
        }
    }
    if !args.is_object() {
        return "{}".to_string();
    }
    let mut s = String::new();
    ser(args, &mut s);
    s
}

fn write_frame(stream: &mut UnixStream, payload: &[u8]) -> std::io::Result<()> {
    if payload.len() > MAX_PAYLOAD {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "payload exceeds MAX_PAYLOAD"));
    }
    let mut head = Vec::with_capacity(10);
    head.extend_from_slice(MAGIC);
    head.push(VERSION);
    head.extend_from_slice(&u32::try_from(payload.len()).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "payload too large"))?.to_be_bytes());
    stream.write_all(&head)?;
    stream.write_all(payload)
}

fn verified_socket_path(path: &str) -> Option<PathBuf> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let md = std::fs::symlink_metadata(path).ok()?;
    if md.file_type().is_symlink() || !md.file_type().is_socket() {
        return None;
    }
    if md.uid() != unsafe { libc::geteuid() } {
        return None;
    }
    Some(PathBuf::from(path))
}

fn read_frame(stream: &mut UnixStream) -> Option<Value> {
    let mut header = [0u8; 10];
    stream.read_exact(&mut header).ok()?;
    if &header[..5] != MAGIC || header[5] != VERSION {
        return None;
    }
    let length = u32::from_be_bytes([header[6], header[7], header[8], header[9]]) as usize;
    if length > MAX_PAYLOAD {
        return None;
    }
    let mut payload = vec![0u8; length];
    stream.read_exact(&mut payload).ok()?;
    serde_json::from_slice(&payload).ok()
}

/// Envia um comando ao executor Python. Blocking; usar via spawn_blocking.
/// Timeout total 5s → status "unknown" (sem retry cego; dedupe cobre).
/// Falha de transporte → enfileira no outbox SQLite p/ replay (mesmo `id`;
/// dedupe server-side cobre o caso de o original ter chegado).
pub fn send_command(op: &str, args: Value) -> CmdAck {
    send_command_with_outbox(op, args, true)
}

pub fn send_command_with_outbox(op: &str, args: Value, enqueue_on_unknown: bool) -> CmdAck {
    let id = uuid::Uuid::new_v4().to_string();
    let ack = send_frame(&id, op, &args);
    if enqueue_on_unknown && ack.status == "unknown" {
        outbox_enqueue(&id, op, &args);
    }
    ack
}

/// Núcleo de envio com `id` explícito (replay do outbox reusa o `id` —
/// ts e sig são sempre frescos para passar na janela ±30s).
fn send_frame(id: &str, op: &str, args: &Value) -> CmdAck {
    let unknown = |detail: Value| CmdAck {
        id: id.to_string(),
        status: "unknown".into(),
        detail,
        exec_ms: 0.0,
    };
    let Some(sock_path) = verified_socket_path(CMD_SOCKET) else {
        return unknown(json!({"reason": "socket_untrusted_or_missing"}));
    };
    let mut stream = match UnixStream::connect(sock_path) {
        Ok(s) => s,
        Err(e) => return unknown(json!({"reason": format!("connect:{e}")})),
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(CMD_TIMEOUT_MS)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(CMD_TIMEOUT_MS)));

    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let ca = canonical_args(args);
    let sig = sign(id, op, &ca, ts);
    if sig.is_empty() {
        return unknown(json!({"reason": "no_auth_key"}));
    }
    let Some(lease_epoch) = lease_epoch() else {
        eprintln!("[sovereign-daemon-rust] ERROR: lease_epoch unreadable — refusing to send command {}", op);
        return unknown(json!({"reason": "lease_unreadable"}));
    };
    let req = json!({
        "v": VERSION, "kind": "command", "id": id, "ts": ts,
        "op": op, "args": args,
        "auth": {"lease_epoch": lease_epoch, "sig": sig},
    });
    let payload = serde_json::to_vec(&req).unwrap_or_default();
    if write_frame(&mut stream, &payload).is_err() {
        return unknown(json!({"reason": "write_failed"}));
    }
    match read_frame(&mut stream) {
        Some(v) => CmdAck {
            id: v["id"].as_str().unwrap_or("").to_string(),
            status: v["status"].as_str().unwrap_or("unknown").to_string(),
            detail: v["detail"].clone(),
            exec_ms: v["exec_ms"].as_f64().unwrap_or(0.0),
        },
        None => unknown(json!({"reason": "ack_timeout"})),
    }
}

// ── outbox (replay pós-desconexão) ─────────────────────────────────────────

const OUTBOX_TTL_SECS: f64 = 3600.0;
const OUTBOX_MAX_ATTEMPTS: i64 = 20;

fn outbox_conn() -> Option<Connection> {
    let db_path = config_dir().join("command_outbox.db");
    let c = match Connection::open(&db_path) {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("[sovereign-daemon-rust] ERROR opening outbox {:?}: {}", db_path, e);
            return None;
        }
    };
    let _ = c.busy_timeout(Duration::from_millis(5000));
    if let Err(e) = c.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE IF NOT EXISTS outbox(
           id TEXT PRIMARY KEY, op TEXT NOT NULL, args TEXT NOT NULL,
           queued_mono REAL NOT NULL, attempts INTEGER NOT NULL DEFAULT 0);
         CREATE TABLE IF NOT EXISTS outbox_dead(
           id TEXT PRIMARY KEY, op TEXT NOT NULL, args TEXT NOT NULL,
           queued_mono REAL NOT NULL, attempts INTEGER NOT NULL,
           dead_reason TEXT NOT NULL, moved_mono REAL NOT NULL);",
    ) {
        eprintln!("[sovereign-daemon-rust] ERROR initializing outbox schema {:?}: {}", db_path, e);
        return None;
    }
    Some(c)
}

fn outbox_enqueue(id: &str, op: &str, args: &Value) {
    if let Some(c) = outbox_conn() {
        if let Err(e) = c.execute(
            "INSERT OR IGNORE INTO outbox VALUES(?,?,?,?,0)",
            rusqlite::params![id, op, canonical_args(args), mono_now()],
        ) {
            eprintln!("[sovereign-daemon-rust] ERROR enqueuing command {} ({}): {}", id, op, e);
        }
    } else {
        eprintln!("[sovereign-daemon-rust] ERROR: outbox unavailable, command {} ({}) not persisted", id, op);
    }
}

/// Drena o outbox: reenvia fila com ts/sig frescos (mesmo `id` → dedupe),
/// movendo itens expirados (>1h) ou com >=20 tentativas para `outbox_dead`.
pub fn outbox_drain() -> usize {
    let Some(c) = outbox_conn() else { return 0 };
    let now = mono_now();
    let _ = c.execute(
        "INSERT OR IGNORE INTO outbox_dead
         SELECT id, op, args, queued_mono, attempts,
                CASE
                    WHEN queued_mono > ?1 THEN 'reboot_stale'
                    WHEN (?1 - queued_mono) > ?2 THEN 'ttl_expired'
                    ELSE 'max_attempts'
                END,
                ?1
         FROM outbox
         WHERE queued_mono > ?1 OR (?1 - queued_mono) > ?2 OR attempts >= ?3",
        rusqlite::params![now, OUTBOX_TTL_SECS, OUTBOX_MAX_ATTEMPTS],
    );
    let _ = c.execute(
        "DELETE FROM outbox WHERE queued_mono > ?1 OR (?1 - queued_mono) > ?2 OR attempts >= ?3",
        rusqlite::params![now, OUTBOX_TTL_SECS, OUTBOX_MAX_ATTEMPTS],
    );

    let rows: Vec<(String, String, String)> = c
        .prepare("SELECT id, op, args FROM outbox ORDER BY queued_mono LIMIT 50")
        .and_then(|mut s| {
            s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map(|it| it.flatten().collect())
        })
        .unwrap_or_default();
    let mut sent = 0;
    for (id, op, args_raw) in rows {
        let args: Value = match serde_json::from_str(&args_raw) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[cmd] outbox corrupt args for {id} ({op}): {e}");
                let _ = c.execute(
                    "INSERT OR IGNORE INTO outbox_dead SELECT id, op, args, queued_mono, attempts, 'corrupt_args', ?1 FROM outbox WHERE id=?2",
                    rusqlite::params![now, &id],
                );
                let _ = c.execute("DELETE FROM outbox WHERE id=?", [&id]);
                continue;
            }
        };
        let ack = send_frame(&id, &op, &args);
        if ack.status != "unknown" {
            let _ = c.execute("DELETE FROM outbox WHERE id=?", [&id]);
            sent += 1;
        } else {
            let _ = c.execute("UPDATE outbox SET attempts=attempts+1 WHERE id=?", [&id]);
            break; // socket ainda caido — não gasta ciclo
        }
    }
    sent
}

/// Handshake de capacidades — descobre supported_ops sem hardcodar.
pub fn handshake() -> Option<Value> {
    let sock_path = verified_socket_path(CMD_SOCKET)?;
    let mut stream = UnixStream::connect(sock_path).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(CMD_TIMEOUT_MS)));
    let req = json!({"kind": "handshake", "version": VERSION,
                     "capabilities": ["unit.restart", "memory.reclaim", "governor.status"]});
    write_frame(&mut stream, &serde_json::to_vec(&req).ok()?).ok()?;
    read_frame(&mut stream)
}

// ── governor lease (fencing token) ─────────────────────────────────────────

fn lease_conn_at(p: &std::path::Path) -> Option<Connection> {
    let c = Connection::open(p).ok()?;
    let _ = c.busy_timeout(Duration::from_millis(5000));
    let _ = c.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE IF NOT EXISTS governor_lease(
           id INTEGER PRIMARY KEY CHECK(id=1), holder TEXT NOT NULL,
           epoch INTEGER NOT NULL, claimed_at_mono REAL NOT NULL,
           expires_at_mono REAL NOT NULL, claimed_at_utc TEXT NOT NULL);
         INSERT OR IGNORE INTO governor_lease VALUES(1,'none',0,0,0,'');",
    );
    Some(c)
}

fn lease_conn() -> Option<Connection> {
    let p = config_dir().join("governor_lease.db");
    lease_conn_at(&p)
}

pub fn lease_epoch() -> Option<i64> {
    lease_conn()?
        .query_row("SELECT epoch FROM governor_lease WHERE id=1", [], |r| {
            r.get(0)
        })
        .ok()
}

fn lease_claim_or_renew_at(p: &std::path::Path) -> Option<i64> {
    let c = lease_conn_at(p)?;
    let now = mono_now();
    let utc = chrono::Utc::now().to_rfc3339();
    // CAS monotônico: só avança epoch; expirado ou nosso → tomamos/renovamos.
    // claimed_at_mono > ?2 cobre reboot (CLOCK_MONOTONIC resetado).
    let n = c
        .execute(
            "UPDATE governor_lease SET holder=?1, epoch=epoch+1,
               claimed_at_mono=?2, expires_at_mono=?3, claimed_at_utc=?4
             WHERE id=1 AND (holder=?1 OR expires_at_mono < ?2 OR claimed_at_mono > ?2)",
            rusqlite::params![HOLDER, now, now + LEASE_TTL_S, utc],
        )
        .ok()?;
    if n == 0 {
        return None; // outro holder com lease válido
    }
    c.query_row("SELECT epoch FROM governor_lease WHERE id=1", [], |r| {
        r.get(0)
    })
    .ok()
}

/// Clama/renova o lease: epoch estritamente crescente (CAS) + TTL monotônico.
/// Seguro para reclaim após expiry do holder anterior (epoch sempre sobe).
pub fn lease_claim_or_renew() -> Option<i64> {
    let p = config_dir().join("governor_lease.db");
    lease_claim_or_renew_at(&p)
}

// ── governor loop (fase armed) ─────────────────────────────────────────────
// Rust como primário: claim do lease, renovação antecipada (30s de TTL 45s),
// telemetria periódica, e gatilho pressure.relieve quando o regime é crítico.
// Blocking — roda numa std::thread dedicada (main.rs).

const LEASE_RENEW_S: u64 = 30;
const TELEMETRY_S: u64 = 30;
const RELIEVE_COOLDOWN_S: u64 = 600;

pub fn governor_loop(running: Arc<AtomicBool>, pressure: Arc<Mutex<String>>) {
    let epoch0 = lease_claim_or_renew();
    let mut has_lease = epoch0.is_some();
    println!("[cmd] governor loop start: lease claim -> epoch {epoch0:?}");
    let mut last_renew = Instant::now();
    let mut last_telem = Instant::now() - Duration::from_secs(TELEMETRY_S);
    let mut last_relieve: Option<Instant> = None;

    while running.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_secs(5));

        // replay de comandos enfileirados durante desconexão do socket
        let drained = outbox_drain();
        if drained > 0 {
            println!("[cmd] outbox drained: {drained} comando(s) reenviados");
        }

        // renovação antecipada: tolera 1-2 ciclos perdidos antes do expiry
        if last_renew.elapsed() >= Duration::from_secs(LEASE_RENEW_S) {
            match lease_claim_or_renew() {
                Some(e) => {
                    has_lease = true;
                    println!("[cmd] lease renewed: epoch={e}");
                }
                None => {
                    has_lease = false;
                    eprintln!("[cmd] lease renew denied — outro holder ativo");
                }
            }
            last_renew = Instant::now();
        }

        if has_lease && last_telem.elapsed() >= Duration::from_secs(TELEMETRY_S) {
            let level = pressure
                .lock()
                .map(|p| p.clone())
                .unwrap_or_else(|_| "unknown".to_string());
            let metrics = json!({
                "pressure_level": level,
                "lease_holder": HOLDER,
                "lease_epoch": lease_epoch().unwrap_or(0),
                "mono": mono_now(),
            });
            let ack = send_command_with_outbox("telemetry", json!({"metrics": metrics}), false);
            println!("[cmd] telemetry -> {} (level={level})", ack.status);

            // gatilho de pressão — executor aplica MemoryHigh nos top-N swapped
            if level == "critical" {
                let cooled = last_relieve
                    .map(|t| t.elapsed() >= Duration::from_secs(RELIEVE_COOLDOWN_S))
                    .unwrap_or(true);
                if cooled {
                    let r = send_command("pressure.relieve", json!({"top_n": 3}));
                    println!("[cmd] pressure.relieve -> {} {:?}", r.status, r.detail);
                    last_relieve = Some(Instant::now());
                }
            }
            last_telem = Instant::now();
        }
    }
    println!("[cmd] governor loop: shutdown");
}

#[allow(dead_code)]
pub fn selftest() -> Value {
    json!({
        "handshake": handshake(),
        "governor_status": send_command("governor.status", json!({})),
        "lease": lease_claim_or_renew(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_handshake_and_status() {
        let hs = handshake().expect("executor deve responder handshake");
        assert_eq!(hs["kind"].as_str(), Some("handshake_ack"));
        assert!(hs["supported_ops"]
            .as_array()
            .map(|a| !a.is_empty())
            .unwrap_or(false));
        let ack = send_command("governor.status", json!({}));
        assert_eq!(ack.status, "ok");
    }

    #[test]
    fn dormant_actuation_defers() {
        // GUARD (2026-10-09): este teste envia unit.restart real ao executor.
        // Só é exercitável quando o socket NÃO existe (executor dormente).
        // Com daemon vivo ele disparou um restart real do omnimind-backend
        // em produção durante `cargo test` (ack_timeout ≠ comando ignorado).
        if UnixStream::connect(CMD_SOCKET).is_ok() {
            eprintln!("executor vivo em {CMD_SOCKET} — dormant path não exercitável, skipping");
            return;
        }
        let ack = send_command(
            "unit.restart",
            json!({"unit": "omnimind-backend", "scope": "system"}),
        );
        assert!(
            matches!(ack.status.as_str(), "deferred" | "rejected" | "unknown"),
            "dormant executor deve recusar/deferir: {:?}",
            ack
        );
    }

    #[test]
    fn lease_claim_is_monotonic() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("governor_lease.db");
        let e1 = lease_claim_or_renew_at(&db).expect("claim inicial");
        let e2 = lease_claim_or_renew_at(&db).expect("renew");
        assert!(e2 > e1, "epoch deve ser monotonico: {e1} -> {e2}");
    }
}
