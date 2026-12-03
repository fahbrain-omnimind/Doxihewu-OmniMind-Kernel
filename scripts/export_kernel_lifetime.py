#!/usr/bin/env python3
"""Exportador read-only de telemetria consolidada de vida do Doxihewu-OmniMind-Kernel.

Lê os bancos canônicos locais (mode=ro) e gera `docs/data/kernel_lifetime.json`
sanitizado (sem PIDs, hostnames, paths privados ou dados simulados).
"""
import json
import sqlite3
from datetime import datetime, timezone
from pathlib import Path

import duckdb

KERNEL_REPO = Path(__file__).resolve().parents[1]
OMNIMIND_ROOT = Path("/home/fahbrain/projects/omnimind")
NATIVE_ROOT = Path("/home/fahbrain/projects/omnimind-native")
OUT_JSON = KERNEL_REPO / "docs" / "data" / "kernel_lifetime.json"


def ro_conn(db_path: Path) -> sqlite3.Connection:
    return sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)


def main() -> int:
    now_iso = datetime.now(timezone.utc).isoformat(timespec="seconds")
    basal_db = OMNIMIND_ROOT / "data" / "monitor" / "kernel_basal_runtime.sqlite"
    sov_db = OMNIMIND_ROOT / "data" / "monitor" / "sovereign_dodecatiad_runtime.sqlite"
    cons_dir = OMNIMIND_ROOT / "data" / "consciousness"

    with ro_conn(basal_db) as c:
        snap_count, min_ts, max_ts = c.execute(
            "SELECT COUNT(*), MIN(recorded_at), MAX(recorded_at) FROM kernel_basal_runtime_snapshots"
        ).fetchone()
        latest = c.execute(
            """SELECT recorded_at, cycle, status, phi_ecosystem, psi, sigma, epsilon,
                      d12_functional_mean, d13_kernel_mean
               FROM kernel_basal_runtime_snapshots ORDER BY id DESC LIMIT 1"""
        ).fetchone()
        daily_rows = c.execute(
            """SELECT date(recorded_at, 'unixepoch') AS day,
                      COUNT(*) AS n,
                      AVG(phi_ecosystem), AVG(psi), AVG(sigma), AVG(epsilon),
                      AVG(d12_functional_mean), AVG(d13_kernel_mean)
               FROM kernel_basal_runtime_snapshots
               WHERE recorded_at IS NOT NULL
               GROUP BY day ORDER BY day ASC"""
        ).fetchall()
        chronoplex_cnt = c.execute("SELECT COUNT(*) FROM chronoplex_metrics_history").fetchone()[0]
        chronoplex_rows = c.execute(
            """SELECT date(recorded_at, 'unixepoch') AS day,
                      AVG(i_asym), AVG(beta1_path), AVG(realization_rate), AVG(unclosed_ratio)
               FROM chronoplex_metrics_history
               GROUP BY day ORDER BY day DESC LIMIT 30"""
        ).fetchall()
        anchors_cnt = c.execute("SELECT COUNT(*) FROM canonical_service_multiregister_anchors").fetchone()[0]

    with ro_conn(sov_db) as c:
        pl_count = c.execute("SELECT COUNT(*) FROM phase_lock_hysteresis_history").fetchone()[0]
        pl_daily = c.execute(
            """SELECT date(timestamp, 'unixepoch') AS day,
                      COUNT(*), AVG(instant_cohesion), AVG(phase_lock_score),
                      AVG(cumulative_wear), AVG(is_annealing)
               FROM phase_lock_hysteresis_history
               WHERE timestamp IS NOT NULL
               GROUP BY day ORDER BY day DESC LIMIT 60"""
        ).fetchall()
        landauer_cnt = c.execute("SELECT COUNT(*) FROM thermodynamic_landauer_history").fetchone()[0]
        cross_rows = c.execute(
            """SELECT source_module, target_module, r_squared, correlation,
                      mutual_information, granger_causality, transfer_entropy
               FROM cross_predictions_local ORDER BY r_squared DESC LIMIT 12"""
        ).fetchall()

    # Histórico consolidado completo no Parquet Lake (2026-06 -> presente)
    pq_glob = str(
        OMNIMIND_ROOT
        / "data"
        / "parquet_lake"
        / "sovereign_dodecatiad_runtime"
        / "sovereign_dodecatiad_runtime_snapshots"
        / "**"
        / "*.parquet"
    )
    hist_total = 0
    hist_daily = []
    try:
        dcon = duckdb.connect()
        hist_total = int(
            dcon.execute(
                f"SELECT COUNT(*) FROM read_parquet('{pq_glob}', hive_partitioning=false, union_by_name=true)"
            ).fetchone()[0]
        )
        hrows = dcon.execute(
            f"""SELECT strftime(to_timestamp(recorded_at), '%Y-%m-%d') AS day,
                       COUNT(*) AS n,
                       AVG(phi_normalized) AS phi_norm
                FROM read_parquet('{pq_glob}', hive_partitioning=false, union_by_name=true)
                WHERE recorded_at IS NOT NULL
                GROUP BY day ORDER BY day ASC"""
        ).fetchall()
        hist_daily = [{"day": r[0], "n": int(r[1]), "phi_norm": r4(r[2])} for r in hrows]
    except Exception as e:
        print(f"  parquet_lake historical skip: {e}")

    adm = json.loads((cons_dir / "admissibility_registry_latest.json").read_text(encoding="utf-8"))
    coup = json.loads((cons_dir / "coupling_history.json").read_text(encoding="utf-8"))
    dec = json.loads((cons_dir / "decay_history.json").read_text(encoding="utf-8"))
    dod = json.loads((cons_dir / "dodecatiad_live.json").read_text(encoding="utf-8"))
    ro = json.loads((NATIVE_ROOT / "research_output.json").read_text(encoding="utf-8"))

    def r4(v):
        return round(float(v), 4) if v is not None else None

    payload = {
        "generated_at": now_iso,
        "data_label": "real-data-local-consolidated",
        "lifetime_summary": {
            "historical_parquet_snapshots_total": hist_total,
            "historical_days_count": len(hist_daily),
            "basal_snapshots_total": snap_count,
            "phase_lock_samples_total": pl_count,
            "chronoplex_samples_total": chronoplex_cnt,
            "landauer_samples_total": landauer_cnt,
            "anchored_units_total": anchors_cnt,
            "first_historical_day": hist_daily[0]["day"] if hist_daily else None,
            "last_historical_day": hist_daily[-1]["day"] if hist_daily else None,
            "first_snapshot_utc": datetime.fromtimestamp(min_ts, timezone.utc).isoformat(timespec="seconds") if min_ts else None,
            "last_snapshot_utc": datetime.fromtimestamp(max_ts, timezone.utc).isoformat(timespec="seconds") if max_ts else None,
        },
        "latest_state": {
            "recorded_at_utc": datetime.fromtimestamp(latest[0], timezone.utc).isoformat(timespec="seconds") if latest and latest[0] else None,
            "cycle": latest[1] if latest else None,
            "status": latest[2] if latest else None,
            "phi_ecosystem": r4(latest[3]) if latest else None,
            "psi": r4(latest[4]) if latest else None,
            "sigma": r4(latest[5]) if latest else None,
            "epsilon": r4(latest[6]) if latest else None,
            "d12_functional_mean": r4(latest[7]) if latest else None,
            "d13_kernel_mean": r4(latest[8]) if latest else None,
            "pyphi_canonical_ibits": r4(dod.get("phi_pyphi_canonical_ibits")),
            "cci": r4(coup.get("current_cci")),
            "gns": r4(dec.get("current_gns")),
            "csi": r4(dec.get("current_csi")),
        },
        "admissibility": {
            "history_length": adm.get("history_length"),
            "active_operators": (adm.get("admissibility") or {}).get("active_operators", []),
            "invariants": (adm.get("admissibility") or {}).get("invariants", {}),
            "history_hash": (adm.get("admissibility") or {}).get("history_hash"),
        },
        "historical_daily": hist_daily,
        "daily_series": [
            {
                "day": r[0],
                "n": r[1],
                "phi": r4(r[2]),
                "psi": r4(r[3]),
                "sigma": r4(r[4]),
                "epsilon": r4(r[5]),
                "d12": r4(r[6]),
                "d13": r4(r[7]),
            }
            for r in daily_rows
        ],
        "phase_lock_daily": [
            {
                "day": r[0],
                "n": r[1],
                "cohesion": r4(r[2]),
                "phase_lock": r4(r[3]),
                "wear": r4(r[4]),
                "anneal_rate": r4(r[5]),
            }
            for r in reversed(pl_daily)
        ],
        "chronoplex_daily": [
            {
                "day": r[0],
                "i_asym": r4(r[1]),
                "beta1": r4(r[2]),
                "realization": r4(r[3]),
                "unclosed": r4(r[4]),
            }
            for r in reversed(chronoplex_rows)
        ],
        "cross_predictions": [
            {
                "source": r[0],
                "target": r[1],
                "r2": r4(r[2]),
                "corr": r4(r[3]),
                "mi": r4(r[4]),
                "granger": r4(r[5]),
                "te": r4(r[6]),
            }
            for r in cross_rows
        ],
        "native_rust_summary": {
            "key_terms_count": len(ro.get("key_terms_found", [])),
            "optimizations_count": len(ro.get("optimizations", [])),
            "summary": ro.get("summary"),
        },
    }

    OUT_JSON.parent.mkdir(parents=True, exist_ok=True)
    OUT_JSON.write_text(json.dumps(payload, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    print(f"kernel_lifetime.json: {OUT_JSON.stat().st_size // 1024} KB ({len(daily_rows)} days basal, {len(pl_daily)} days phase_lock)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
