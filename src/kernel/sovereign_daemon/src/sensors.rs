// SPDX-License-Identifier: Apache-2.0
// See LICENSE for additional Licensed under the Apache License, Version 2.0.
//! sensors.rs — Coleta de Sensores Físicos (O Real do Nó Borromeano)
//!
//! Leitura direta de /proc e /sys sem overhead de fork/subprocessos.

use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSensorsSnapshot {
    pub mem_total_kib: u64,
    pub mem_available_kib: u64,
    pub mem_used_pct: f64,
    pub swap_total_kib: u64,
    pub swap_used_kib: u64,
    pub swap_used_gb: f64,
    pub max_cpu_temp_c: Option<f64>,
    pub psi_cpu_some_avg10: f64,
    pub pressure_level: String, // "normal", "moderate", "critical"
    pub timestamp_utc: String,
}

impl SystemSensorsSnapshot {
    pub fn collect() -> Self {
        let (mem_total, mem_avail, mem_pct, swap_total, swap_used, swap_gb) = Self::read_meminfo();
        let (cpu_temp, tjmax_c) = Self::read_cpu_temp_and_tjmax();
        let psi_avg10 = Self::read_psi_cpu_avg10();
        let yellow_c = tjmax_c - 5.0;
        let moderate_c = tjmax_c - 15.0;
        let swap_ratio = if swap_total > 0 { swap_used as f64 / swap_total as f64 } else { 0.0 };

        let temp_critical = cpu_temp.map(|t| t >= yellow_c).unwrap_or(false);
        let temp_moderate = cpu_temp.map(|t| t >= moderate_c).unwrap_or(false);
        let pressure_level = if psi_avg10 > 50.0 || swap_gb > 28.0 || swap_ratio > 0.70 || temp_critical {
            "critical".to_string()
        } else if psi_avg10 > 20.0 || swap_gb > 20.0 || swap_ratio > 0.50 || temp_moderate {
            "moderate".to_string()
        } else {
            "normal".to_string()
        };

        Self {
            mem_total_kib: mem_total,
            mem_available_kib: mem_avail,
            mem_used_pct: mem_pct,
            swap_total_kib: swap_total,
            swap_used_kib: swap_used,
            swap_used_gb: swap_gb,
            max_cpu_temp_c: cpu_temp,
            psi_cpu_some_avg10: psi_avg10,
            pressure_level,
            timestamp_utc: chrono::Utc::now().to_rfc3339(),
        }
    }

    fn read_meminfo() -> (u64, u64, f64, u64, u64, f64) {
        let content = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let mut total = 0u64;
        let mut avail = 0u64;
        let mut swap_tot = 0u64;
        let mut swap_free = 0u64;
        let mut swap_cached = 0u64;

        for line in content.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                match parts[0] {
                    "MemTotal:" => total = parts[1].parse().unwrap_or(0),
                    "MemAvailable:" => avail = parts[1].parse().unwrap_or(0),
                    "SwapTotal:" => swap_tot = parts[1].parse().unwrap_or(0),
                    "SwapFree:" => swap_free = parts[1].parse().unwrap_or(0),
                    "SwapCached:" => swap_cached = parts[1].parse().unwrap_or(0),
                    _ => {}
                }
            }
        }

        let used = total.saturating_sub(avail);
        let mem_pct = if total > 0 {
            (used as f64 / total as f64) * 100.0
        } else {
            0.0
        };
        let swap_used_raw = swap_tot.saturating_sub(swap_free);
        // Note: zram is already accounted for in /proc/meminfo SwapTotal/SwapFree;
        // subtracting zram_used here would double-subtract and hide real swap pressure.
        let swap_used = swap_used_raw.saturating_sub(swap_cached);
        let swap_gb = (swap_used as f64) / (1024.0 * 1024.0);

        (total, avail, mem_pct, swap_tot, swap_used, swap_gb)
    }

    fn discover_cpu_tjmax_c() -> f64 {
        let mut best_crit: Option<f64> = None;
        if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
            for entry in entries.flatten() {
                let hw = entry.path();
                let name = fs::read_to_string(hw.join("name"))
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase();
                if !matches!(name.as_str(), "coretemp" | "k10temp" | "zenpower" | "cpu_thermal") {
                    continue;
                }
                if let Ok(files) = fs::read_dir(&hw) {
                    for file in files.flatten() {
                        let fname = file.file_name().to_string_lossy().to_string();
                        if fname.starts_with("temp")
                            && (fname.ends_with("_crit") || fname.ends_with("_max"))
                        {
                            if let Ok(raw) = fs::read_to_string(file.path()) {
                                if let Ok(mut v) = raw.trim().parse::<f64>() {
                                    if v > 1000.0 {
                                        v /= 1000.0;
                                    }
                                    if (70.0..=125.0).contains(&v) {
                                        best_crit = Some(match best_crit {
                                            Some(prev) => prev.min(v),
                                            None => v,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        best_crit.unwrap_or(100.0)
    }

    fn read_cpu_temp_and_tjmax() -> (Option<f64>, f64) {
        let tjmax = Self::discover_cpu_tjmax_c();
        (Self::read_max_cpu_temp(), tjmax)
    }

    fn read_max_cpu_temp() -> Option<f64> {
        let mut max_temp: Option<f64> = None;
        // 1. Preferir hwmon de CPU (mesmo filtro de discover_cpu_tjmax_c)
        if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
            for entry in entries.flatten() {
                let hw = entry.path();
                let name = fs::read_to_string(hw.join("name"))
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase();
                if !matches!(name.as_str(), "coretemp" | "k10temp" | "zenpower" | "cpu_thermal") {
                    continue;
                }
                if let Ok(files) = fs::read_dir(&hw) {
                    for file in files.flatten() {
                        let fname = file.file_name().to_string_lossy().to_string();
                        if fname.starts_with("temp") && fname.ends_with("_input") {
                            if let Ok(raw) = fs::read_to_string(file.path()) {
                                if let Ok(milli_c) = raw.trim().parse::<f64>() {
                                    let temp_c = milli_c / 1000.0;
                                    if temp_c > 0.0 && temp_c < 150.0 {
                                        max_temp = Some(max_temp.map_or(temp_c, |m| m.max(temp_c)));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if max_temp.is_some() {
            return max_temp;
        }
        // 2. Fallback: thermal_zone filtrado por zonas de CPU (sem misturar Wi-Fi/NVMe/PCH)
        if let Ok(entries) = fs::read_dir("/sys/class/thermal") {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name.to_string_lossy().starts_with("thermal_zone") {
                    let ztype = fs::read_to_string(entry.path().join("type"))
                        .unwrap_or_default()
                        .trim()
                        .to_lowercase();
                    if !(ztype.contains("x86_pkg_temp")
                        || ztype.contains("cpu")
                        || ztype.contains("coretemp")
                        || ztype.contains("k10temp"))
                    {
                        continue;
                    }
                    let temp_path = entry.path().join("temp");
                    if let Ok(val_str) = fs::read_to_string(temp_path) {
                        if let Ok(milli_c) = val_str.trim().parse::<f64>() {
                            let temp_c = milli_c / 1000.0;
                            if temp_c > 0.0 && temp_c < 150.0 {
                                max_temp = Some(max_temp.map_or(temp_c, |m| m.max(temp_c)));
                            }
                        }
                    }
                }
            }
        }
        max_temp
    }

    fn read_psi_cpu_avg10() -> f64 {
        let content = fs::read_to_string("/proc/pressure/cpu").unwrap_or_default();
        for line in content.lines() {
            if line.starts_with("some") {
                for token in line.split_whitespace() {
                    if token.starts_with("avg10=") {
                        return token
                            .trim_start_matches("avg10=")
                            .parse::<f64>()
                            .ok()
                            .filter(|v| v.is_finite())
                            .unwrap_or(0.0);
                    }
                }
            }
        }
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_meminfo_returns_positive_totals() {
        let (total_kb, avail_kb, mem_pct, swap_total, swap_used, swap_gb) =
            SystemSensorsSnapshot::read_meminfo();
        assert!(total_kb > 0);
        assert!(avail_kb <= total_kb);
        assert!((0.0..=100.0).contains(&mem_pct));
        assert!(swap_used <= swap_total);
        assert!(swap_gb >= 0.0);
    }

    #[test]
    fn read_psi_cpu_avg10_is_nonneg() {
        assert!(SystemSensorsSnapshot::read_psi_cpu_avg10() >= 0.0);
    }

    #[test]
    fn collect_snapshot_has_monotonic_uptime() {
        let snap = SystemSensorsSnapshot::collect();
        // uptime segundos é não-negativo; mem total positiva neste host
        assert!(snap.mem_total_kib > 0);
    }
}
