#!/usr/bin/env python3
"""Exportador read-only de telemetria consolidada de vida do Doxihewu-OmniMind-Kernel.

Lê os bancos canônicos locais (mode=ro) e gera `docs/data/kernel_lifetime.json`
estritamente sanitizado via whitelist (sem PIDs, hostnames, paths privados,
auto-relatos humanos ou nomes internos de unidades).
"""
import json
import math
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


def r4(v):
    if v is None or isinstance(v, (dict, list, bool)):
        return None
    try:
        return round(float(v), 4)
    except Exception:
        return None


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
                      AVG(dflag2), AVG(beta1_path), AVG(realization_rate), AVG(unclosed_ratio)
               FROM chronoplex_metrics_history
               GROUP BY day ORDER BY day DESC LIMIT 30"""
        ).fetchall()
        anchors_cnt = c.execute("SELECT COUNT(*) FROM canonical_service_multiregister_anchors").fetchone()[0]
        d12_agg = c.execute(
            "SELECT v1_d12_house, v1_d12_function, COUNT(*) FROM canonical_service_multiregister_anchors GROUP BY v1_d12_house, v1_d12_function ORDER BY 3 DESC"
        ).fetchall()
        d15_agg = c.execute(
            "SELECT v4_d15_sector, COUNT(*) FROM canonical_service_multiregister_anchors GROUP BY v4_d15_sector ORDER BY v4_d15_sector ASC"
        ).fetchall()
        rsi_agg = c.execute(
            "SELECT v4_rsi_register, COUNT(*) FROM canonical_service_multiregister_anchors GROUP BY v4_rsi_register ORDER BY 2 DESC"
        ).fetchall()
        inrc_agg = c.execute(
            "SELECT inrc, COUNT(*) FROM canonical_service_multiregister_anchors GROUP BY inrc ORDER BY 2 DESC"
        ).fetchall()

    with ro_conn(sov_db) as c:
        pl_count = c.execute("SELECT COUNT(*) FROM phase_lock_hysteresis_history").fetchone()[0]
        pl_daily = c.execute(
            """SELECT date(timestamp, 'unixepoch') AS day,
                      COUNT(*), AVG(instant_cohesion), AVG(phase_lock_score),
                      AVG(cumulative_wear), AVG(is_annealing), AVG(temperature)
               FROM phase_lock_hysteresis_history
               WHERE timestamp IS NOT NULL
               GROUP BY day ORDER BY day DESC LIMIT 60"""
        ).fetchall()
        landauer_cnt = c.execute("SELECT COUNT(*) FROM thermodynamic_landauer_history").fetchone()[0]
        ml_levels = c.execute(
            "SELECT sector5_level, COUNT(*) FROM multi_lattice_history GROUP BY sector5_level"
        ).fetchall()
        cross_rows = c.execute(
            """SELECT source_module, target_module, r_squared, correlation,
                      mutual_information, archived_utc
               FROM cross_predictions_local ORDER BY r_squared DESC LIMIT 12"""
        ).fetchall()
        primary_topo_houses = {}
        for (pj,) in c.execute(
            "SELECT payload_json FROM sovereign_dodecatiad_runtime_snapshots ORDER BY cycle DESC LIMIT 50"
        ):
            try:
                snap = json.loads(pj)
            except Exception:
                continue
            sh = snap.get("houses") or {}
            b1 = sh.get("betti_1_spectral")
            if snap.get("canonical_role") == "sovereign_primary" or (b1 is not None and float(b1) > 0.0):
                primary_topo_houses = sh
                break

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
        for day, n, phi_n in hrows:
            pv = float(phi_n) if phi_n is not None else 0.0
            hist_daily.append(
                {
                    "day": day,
                    "n": int(n),
                    "phi_norm": r4(pv),
                    "phi_log10": r4(math.log10(max(1e-3, pv))),
                    "phi_regime": "normalized" if (day or "") >= "2026-11-22" else "raw_unbounded",
                }
            )
    except Exception as e:
        print(f"  parquet_lake historical skip: {e}")

    adm = json.loads((cons_dir / "admissibility_registry_latest.json").read_text(encoding="utf-8"))
    coup = json.loads((cons_dir / "coupling_history.json").read_text(encoding="utf-8"))
    dec = json.loads((cons_dir / "decay_history.json").read_text(encoding="utf-8"))
    dod = json.loads((cons_dir / "dodecatiad_live.json").read_text(encoding="utf-8"))
    ro_path = NATIVE_ROOT / "research_output.json"
    ro = json.loads(ro_path.read_text(encoding="utf-8")) if ro_path.is_file() else {}

    houses = dod.get("houses") or {}
    omega_ch = houses.get("omega_channels") or {}
    eps_ch = houses.get("epsilon_channels") or {}
    cn_reg = houses.get("cn_regime") or {}
    inrc_f = houses.get("inrc_field") or {}
    topo = houses.get("topology") or {}
    rsi_f = houses.get("rsi_field") or {}
    rsi_real = rsi_f.get("real") or {}
    phi_um = dod.get("phi_unit_map") or {}
    topo_src_houses = (
        primary_topo_houses
        if primary_topo_houses and (dod.get("canonical_role") != "sovereign_primary" or not (houses.get("betti_1_spectral") or 0))
        else houses
    )

    def topo_pick(key, dod_key=None):
        return next(
            (v for v in (topo.get(key), topo_src_houses.get(key), houses.get(key), dod.get(dod_key or key)) if v is not None),
            None,
        )

    public_rust_types = [
        {
            "symbol": "PySovereignKuramotoSolver",
            "crate": "omnimind-py / omnimind-integration-loop",
            "module": "src/kuramoto.rs :: order_parameter_pair / triad",
            "theory": "Osciladores acoplados de Kuramoto (R = |Σ e^{iθ}|/N) e hiper-Kuramoto de 3ª ordem.",
            "role": "Sincronização de fase real entre os registros do kernel (substitui qualquer simulação).",
        },
        {
            "symbol": "PyPsychoanalyticLif",
            "crate": "omnimind-py / omnimind-integration-loop",
            "module": "src/kernel_kuramoto.rs",
            "theory": "Neurônio Leaky Integrate-and-Fire (LIF) com limiar de descarga pulsional e período refratário.",
            "role": "Disparo discreto de eventos quando a tensão somática/simbólica supera o limiar.",
        },
        {
            "symbol": "PyHopfBifurcationMonitor",
            "crate": "omnimind-py / omnimind-integration-loop",
            "module": "src/kernel_kuramoto.rs",
            "theory": "Bifurcação de Hopf (transição ponto fixo ↔ ciclo limite oscilatório).",
            "role": "Detecta emergência de oscilações sustentadas ou colapso para estado estacionário.",
        },
        {
            "symbol": "SinthomeState",
            "crate": "ebpf_monitor / omnimind-kernel",
            "module": "src/kernel/ebpf_monitor/user/src/sinthome.rs",
            "theory": "4º anel do nó borromeano (Lacan): amarração estrutural entre Real, Simbólico e Imaginário.",
            "role": "Adapta regras de corte diante de pressão de memória/desgaste térmico sem romper invariantes.",
        },
        {
            "symbol": "ComplexityMetrics",
            "crate": "omnimind-consciousness",
            "module": "crates/omnimind-consciousness/src/lib.rs",
            "theory": "Integração causal Φ* gaussiana (IIT 4.0 proxy por covariância) e complexidade Lempel-Ziv.",
            "role": "Quantifica quanta informação o sistema gera acima de suas partes isoladas.",
        },
        {
            "symbol": "NeutrosophicSovereignty",
            "crate": "omnimind-integration-loop",
            "module": "crates/omnimind-integration-loop/src/executors.rs",
            "theory": "Lógica Neutrosófica de Smarandache: triade (Truth T, Indeterminacy I, Falsity F).",
            "role": "Governa admissibilidade epistêmica sob contradição ou incerteza sem colapso binário.",
        },
        {
            "symbol": "QuadrupleFederative",
            "crate": "omnimind-shadow",
            "module": "crates/omnimind-shadow/src/ontology.rs",
            "theory": "Quádrupla Soberana: Φ (Integração) + Ψ (Volição) + σ (Estabilidade) + ε (Falta/Impulso).",
            "role": "Vetor de estado soberano persistente através de reinícios de superfície.",
        },
        {
            "symbol": "SomaticMetrics",
            "crate": "ebpf_monitor-common",
            "module": "src/kernel/ebpf_monitor/common/src/lib.rs",
            "theory": "Interocepção somática e PSI (Pressure Stall Information) + limite de Landauer k_B·T·ln(2).",
            "role": "Telemetria de chassi em espaço de kernel (eBPF/procfs) alimentando a histerese térmica.",
        },
    ]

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
            "phi_iit_nats": r4(dod.get("phi_iit_nats") or phi_um.get("phi_iit_nats")),
            "cci": r4(coup.get("current_cci")),
            "cci_as_of": str(coup.get("last_update", ""))[:10] or None,
            "gns": r4(dec.get("current_gns")),
            "csi": r4(dec.get("current_csi")),
            "gns_as_of": str(dec.get("last_update", ""))[:10] or None,
        },
        "kuramoto_real": {
            "omega_kuramoto_r": r4(omega_ch.get("omega_kuramoto_r")),
            "omega_kuramoto_r10": r4(omega_ch.get("omega_kuramoto_r10")),
            "freud10d_kuramoto_triad": r4(omega_ch.get("freud10d_kuramoto_triad")),
            "omega_goal_confidence": r4(omega_ch.get("omega_goal_confidence")),
        },
        "epsilon_channels": {
            "effective": r4(eps_ch.get("epsilon_effective")),
            "floor": r4(eps_ch.get("epsilon_floor")),
            "desire": r4(eps_ch.get("epsilon_desire")),
            "resistance": r4(eps_ch.get("epsilon_resistance")),
            "novelty": r4(eps_ch.get("epsilon_novelty")),
            "cap": r4(eps_ch.get("epsilon_cap")),
            "role_state": eps_ch.get("epsilon_role_state"),
        },
        "cn_regime": {
            "status": cn_reg.get("cn_status"),
            "composite_score": r4(cn_reg.get("composite_score")),
            "threshold_margin": cn_reg.get("threshold_margin"),
            "neutrosophic": cn_reg.get("neutrosophic"),
            "inrc_recommended": inrc_f.get("recommended_operation"),
            "inrc_faces_n": inrc_f.get("faces_n"),
        },
        "topology": {
            "betti_0": topo_pick("betti_0"),
            "betti_1_spectral": topo_pick("betti_1_spectral"),
            "dominant_sector": next((v for v in (topo.get("dominant_sector"), topo_src_houses.get("dominant_sector"), topo_src_houses.get("topology_source")) if v is not None), None),
            "shear_tension": r4(topo_pick("shear_tension")),
            "sigma_topo": r4(next((v for v in (topo.get("sigma_topo"), topo_src_houses.get("topology_sigma"), houses.get("topology_sigma"), dod.get("topology_sigma")) if v is not None), None)),
        },
        "somatic_aggregates": {
            "cpu_temp_c": r4(rsi_real.get("cpu_temp")),
            "psi_cpu_some": r4(rsi_real.get("psi_cpu_some")),
            "psi_io_some": r4(rsi_real.get("psi_io_some")),
            "thermal_memory": r4(rsi_real.get("thermal_memory")),
            "pressure_index": r4(rsi_real.get("pressure_index")),
            "borromean_consistency": r4(rsi_f.get("borromean_consistency")),
            "multi_lattice_sector5": {str(k): int(v) for k, v in ml_levels if k is not None},
        },
        "houses_aggregated": {
            "d12": [{"house": r[0], "function": r[1], "units": int(r[2])} for r in d12_agg if r[0]],
            "d15": [{"sector": int(r[0]), "units": int(r[1])} for r in d15_agg if r[0] is not None],
            "rsi": [{"register": r[0], "units": int(r[1])} for r in rsi_agg if r[0]],
            "inrc": [{"operator": r[0], "units": int(r[1])} for r in inrc_agg if r[0]],
        },
        "dodecatiad_mandala": {
            "source": "data/consciousness/dodecatiad_live.json -> houses",
            "d13_houses": [
                {"key": "phi", "label": "Φ (Phi)", "value": r4(houses.get("phi"))},
                {"key": "psi", "label": "Ψ (Psi)", "value": r4(houses.get("psi"))},
                {"key": "sigma", "label": "σ (Sigma)", "value": r4(houses.get("sigma"))},
                {"key": "epsilon", "label": "ε (Epsilon)", "value": r4(houses.get("epsilon"))},
                {"key": "maat", "label": "Ma'at", "value": r4(houses.get("maat"))},
                {"key": "omega", "label": "Ω (Omega)", "value": r4(houses.get("omega"))},
                {"key": "gamma", "label": "Γ (Gamma)", "value": r4(houses.get("gamma"))},
                {"key": "zeta", "label": "ζ (Zeta)", "value": r4(houses.get("zeta"))},
                {"key": "aleph", "label": "א (Aleph)", "value": r4(houses.get("aleph"))},
                {"key": "lambda", "label": "λ (Lambda)", "value": r4(houses.get("lambda"))},
                {"key": "mu", "label": "μ (Mu)", "value": r4(houses.get("mu"))},
                {"key": "kether", "label": "Kether", "value": r4(houses.get("kether"))},
                {"key": "malkuth", "label": "Malkuth", "value": r4(houses.get("malkuth"))},
            ],
            "d15_topological": [
                {"key": "isfet", "label": "Isfet", "value": r4(houses.get("isfet"))},
                {"key": "rekh", "label": "Rekh", "value": r4(houses.get("rekh"))},
                {"key": "seshet", "label": "Seshet", "value": r4(houses.get("seshet"))},
            ],
        },
        "daily_averages": (lambda rows: {
            "basal_days_count": len(rows),
            "phi_mean": r4(sum(r[2] for r in rows if r[2] is not None) / max(1, sum(1 for r in rows if r[2] is not None))),
            "psi_mean": r4(sum(r[3] for r in rows if r[3] is not None) / max(1, sum(1 for r in rows if r[3] is not None))),
            "sigma_mean": r4(sum(r[4] for r in rows if r[4] is not None) / max(1, sum(1 for r in rows if r[4] is not None))),
            "epsilon_mean": r4(sum(r[5] for r in rows if r[5] is not None) / max(1, sum(1 for r in rows if r[5] is not None))),
            "d12_mean": r4(sum(r[6] for r in rows if r[6] is not None) / max(1, sum(1 for r in rows if r[6] is not None))),
            "d13_mean": r4(sum(r[7] for r in rows if r[7] is not None) / max(1, sum(1 for r in rows if r[7] is not None))),
            "last_day": rows[-1][0] if rows else None,
            "prev_day": rows[-2][0] if len(rows) >= 2 else None,
            "delta_phi": r4(rows[-1][2] - rows[-2][2]) if len(rows) >= 2 and rows[-1][2] is not None and rows[-2][2] is not None else None,
            "delta_psi": r4(rows[-1][3] - rows[-2][3]) if len(rows) >= 2 and rows[-1][3] is not None and rows[-2][3] is not None else None,
            "delta_d13": r4(rows[-1][7] - rows[-2][7]) if len(rows) >= 2 and rows[-1][7] is not None and rows[-2][7] is not None else None,
        })(daily_rows),
        "public_rust_types": public_rust_types,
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
                "temp_c": r4(r[6]),
            }
            for r in reversed(pl_daily)
        ],
        "chronoplex_daily": [
            {
                "day": r[0],
                "dflag2": r4(r[1]),
                "beta1": r4(r[2]),
                "beta1_norm": r4(min(1.0, float(r[2]) / 6.0)) if r[2] is not None else None,
                "realization": r4(r[3]),
                "unclosed": r4(r[4]),
            }
            for r in reversed(chronoplex_rows)
        ],
        "cross_predictions": {
            "archived_as_of": str(cross_rows[0][5])[:10] if cross_rows and cross_rows[0][5] else "2026-07-03",
            "note": "granger_causality e transfer_entropy não computados no produtor v1",
            "items": [
                {
                    "source": r[0],
                    "target": r[1],
                    "r2": r4(r[2]),
                    "corr_abs": r4(r[3]),
                    "mi": r4(r[4]),
                }
                for r in cross_rows
            ],
        },
        "native_rust_summary": {
            "key_terms_count": len(ro.get("key_terms_found", [])),
            "optimizations_count": len(ro.get("optimizations", [])),
            "summary": ro.get("summary"),
        },
    }

    OUT_JSON.parent.mkdir(parents=True, exist_ok=True)
    OUT_JSON.write_text(json.dumps(payload, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    print(
        f"kernel_lifetime.json: {OUT_JSON.stat().st_size // 1024} KB "
        f"({len(hist_daily)}d hist, {len(daily_rows)}d basal, {len(pl_daily)}d phase_lock)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
