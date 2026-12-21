use pyo3::prelude::*;
use ndarray::{Array1};

#[pyfunction]
pub fn normalize_l2(vec: Vec<f32>) -> Vec<f32> {
    let arr = Array1::from(vec);
    let norm = arr.dot(&arr).sqrt();
    if norm.is_finite() && norm > 0.0 {
        (arr / norm).to_vec()
    } else {
        arr.to_vec()
    }
}

#[pyfunction]
pub fn cosine_similarity(a: Vec<f32>, b: Vec<f32>) -> PyResult<f32> {
    if a.len() != b.len() {
        return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>("Vectors must have same length"));
    }
    let arr_a = Array1::from(a);
    let arr_b = Array1::from(b);
    let norm_a = arr_a.dot(&arr_a).sqrt();
    let norm_b = arr_b.dot(&arr_b).sqrt();
    
    if !norm_a.is_finite() || !norm_b.is_finite() || norm_a == 0.0 || norm_b == 0.0 {
        return Ok(0.0);
    }
    
    Ok(arr_a.dot(&arr_b) / (norm_a * norm_b))
}

#[pyfunction]
pub fn quadruple_topsis(
    alternatives: Vec<Vec<f32>>,
    ideal_pos: Option<Vec<f32>>,
    ideal_neg: Option<Vec<f32>>,
) -> PyResult<Vec<f32>> {
    let ideal_pos = ideal_pos.unwrap_or_else(|| vec![1.0, 1.0, 0.0, 0.0]);
    let ideal_neg = ideal_neg.unwrap_or_else(|| vec![0.0, 0.0, 1.0, 1.0]);
    if ideal_pos.len() != 4 || ideal_neg.len() != 4 {
        return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
            "ideal_pos and ideal_neg must have 4 dimensions",
        ));
    }

    let pos_arr = Array1::from(ideal_pos);
    let neg_arr = Array1::from(ideal_neg);

    let mut results = Vec::with_capacity(alternatives.len());

    for alt_vec in alternatives {
        if alt_vec.len() != 4 {
             return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>("Alternatives must have 4 dimensions"));
        }
        let alt = Array1::from(alt_vec);
        
        let d_pos_v = &alt - &pos_arr;
        let d_pos = d_pos_v.dot(&d_pos_v).sqrt();
        
        let d_neg_v = &alt - &neg_arr;
        let d_neg = d_neg_v.dot(&d_neg_v).sqrt();
        
        let denom = d_pos + d_neg;
        let closeness = if denom > 0.0 { d_neg / denom } else { 0.5 };
        results.push(closeness);
    }

    Ok(results)
}

#[pyfunction]
pub fn calculate_sarannya_entropy(t: f32, i: f32, f: f32) -> f32 {
    1.0 - ((t - f).powi(2)) * (1.0 - i)
}

fn validate_matrix_shape(a: &[Vec<f64>], b: &[Vec<f64>], label: &str) -> PyResult<()> {
    if a.len() != b.len() {
        return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(format!(
            "{label}: row count mismatch ({} vs {})",
            a.len(),
            b.len()
        )));
    }
    for (r, (ra, rb)) in a.iter().zip(b.iter()).enumerate() {
        if ra.len() != rb.len() {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(format!(
                "{label}: column count mismatch at row {r} ({} vs {})",
                ra.len(),
                rb.len()
            )));
        }
    }
    Ok(())
}

/// Robustez paramétrica de WenJun Zhang (Network Biology 2016, Vol. 6 Iss. 4, Eq. 2.2):
///   S_param = sum_i sum_j |w0[i][j] - wt[i][j]|
/// Menor S significa maior robustez (0.0 sob perturbação nula).
#[pyfunction]
pub fn robustness_param_s(w0: Vec<Vec<f64>>, wt: Vec<Vec<f64>>) -> PyResult<f64> {
    validate_matrix_shape(&w0, &wt, "robustness_param_s")?;
    let mut s = 0.0_f64;
    for (r0, rt) in w0.iter().zip(wt.iter()) {
        for (&v0, &vt) in r0.iter().zip(rt.iter()) {
            if !v0.is_finite() || !vt.is_finite() {
                return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                    "robustness_param_s: non-finite value in matrix",
                ));
            }
            s += (v0 - vt).abs();
        }
    }
    Ok(s)
}

/// Robustez comprehensiva de WenJun Zhang (Network Biology 2016, Vol. 6 Iss. 4, Eq. 2.3):
///   S_comp = sum_i sum_j |w0[i][j] * d0[i][j] - wt[i][j] * dt[i][j]|
/// Combina variação de pesos/fluxos (`w`) e variação estrutural/adjacência (`d`).
#[pyfunction]
pub fn robustness_comprehensive_s(
    w0: Vec<Vec<f64>>,
    d0: Vec<Vec<f64>>,
    wt: Vec<Vec<f64>>,
    dt: Vec<Vec<f64>>,
) -> PyResult<f64> {
    validate_matrix_shape(&w0, &d0, "robustness_comprehensive_s(w0,d0)")?;
    validate_matrix_shape(&w0, &wt, "robustness_comprehensive_s(w0,wt)")?;
    validate_matrix_shape(&w0, &dt, "robustness_comprehensive_s(w0,dt)")?;
    let mut s = 0.0_f64;
    for i in 0..w0.len() {
        for j in 0..w0[i].len() {
            let a = w0[i][j] * d0[i][j];
            let b = wt[i][j] * dt[i][j];
            if !a.is_finite() || !b.is_finite() {
                return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                    "robustness_comprehensive_s: non-finite value in matrix product",
                ));
            }
            s += (a - b).abs();
        }
    }
    Ok(s)
}

/// Meia-largura frequentista corrigida (escala sqrt(n), nao n — ver alerta NetBio 2022_No_3):
///   hw = c4 * std / sqrt(n)
/// Nota: NAO e intervalo credível bayesiano (nao assume posterior).
#[pyfunction]
pub fn frequentist_ci_halfwidth(std: f64, n: usize, c4: f64) -> PyResult<f64> {
    if n == 0 || !std.is_finite() || !c4.is_finite() || std < 0.0 || c4 < 0.0 {
        return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
            "frequentist_ci_halfwidth: require n > 0 and finite non-negative std, c4",
        ));
    }
    Ok(c4 * std / (n as f64).sqrt())
}

fn matass_normalize_matrix(
    x: &[Vec<f64>],
    attr_types: &[u8],
    lower_bounds: &[f64],
    upper_bounds: &[f64],
) -> PyResult<Vec<Vec<f64>>> {
    let n = x.len();
    if n == 0 {
        return Ok(vec![]);
    }
    let m = x[0].len();
    if attr_types.len() != m || lower_bounds.len() != m || upper_bounds.len() != m {
        return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
            "matass: attr_types/bounds length must match column count",
        ));
    }
    let mut y = vec![vec![0.0_f64; m]; n];
    for j in 0..m {
        let mut x_min = f64::INFINITY;
        let mut x_max = f64::NEG_INFINITY;
        for row in x {
            if row.len() != m || !row[j].is_finite() {
                return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                    "matass: ragged or non-finite input matrix",
                ));
            }
            if row[j] < x_min {
                x_min = row[j];
            }
            if row[j] > x_max {
                x_max = row[j];
            }
        }
        let span = x_max - x_min;
        let a = lower_bounds[j];
        let b = upper_bounds[j];
        let t = attr_types[j];
        for i in 0..n {
            let v = x[i][j];
            y[i][j] = match t {
                1 => {
                    // Intervalo [a, b]
                    if v < a || v > b {
                        f64::NEG_INFINITY
                    } else {
                        let c = 0.5 * (a + b);
                        let half = (b - c).abs();
                        if half > 1e-12 {
                            1.0 - (v - c).abs() / half
                        } else {
                            1.0
                        }
                    }
                }
                2 => {
                    // Limite superior b
                    if v > b {
                        f64::NEG_INFINITY
                    } else if span > 1e-12 {
                        (x_max - v) / span
                    } else {
                        1.0
                    }
                }
                3 => {
                    // Limite inferior a
                    if v < a {
                        f64::NEG_INFINITY
                    } else if span > 1e-12 {
                        (v - x_min) / span
                    } else {
                        1.0
                    }
                }
                4 => {
                    // Valor fracamente determinado c = a (quanto mais proximo melhor)
                    let d_max = (x_max - a).abs().max((x_min - a).abs());
                    if d_max > 1e-12 {
                        1.0 - (v - a).abs() / d_max
                    } else {
                        1.0
                    }
                }
                5 => {
                    // Valor fortemente determinado c = a (exato)
                    if (v - a).abs() <= 1e-12 {
                        1.0
                    } else {
                        f64::NEG_INFINITY
                    }
                }
                6 => {
                    // Maior eh melhor
                    if span > 1e-12 {
                        (v - x_min) / span
                    } else {
                        1.0
                    }
                }
                7 => {
                    // Menor eh melhor
                    if span > 1e-12 {
                        (x_max - v) / span
                    } else {
                        1.0
                    }
                }
                _ => {
                    return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(format!(
                        "matass: unknown attr_type {t} (expected 1..=7)"
                    )));
                }
            };
        }
    }
    Ok(y)
}

/// MATASS (Zhang 2017): 7 normalizacoes, filtro de qualificados, re-normalizacao e TOPSIS ponderado.
/// Retorna (qualified_indices, topsis_scores) mantendo o tamanho alinhado aos objetos qualificados.
#[pyfunction]
pub fn matass_weighted_topsis(
    x: Vec<Vec<f64>>,
    weights: Vec<f64>,
    attr_types: Vec<u8>,
    lower_bounds: Vec<f64>,
    upper_bounds: Vec<f64>,
) -> PyResult<(Vec<usize>, Vec<f64>)> {
    if x.is_empty() {
        return Ok((vec![], vec![]));
    }
    let m = x[0].len();
    if weights.len() != m {
        return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
            "matass_weighted_topsis: weights length mismatch",
        ));
    }
    if weights.iter().any(|w| !w.is_finite() || *w < 0.0) {
        return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
            "matass_weighted_topsis: weights must be finite and non-negative",
        ));
    }
    let w_sum: f64 = weights.iter().sum();
    if !w_sum.is_finite() || w_sum <= 0.0 {
        return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
            "matass_weighted_topsis: weights must sum to > 0",
        ));
    }
    let w_norm: Vec<f64> = weights.iter().map(|w| w / w_sum).collect();

    // Etapa II-III: normaliza e desqualifica objetos com -inf
    let y1 = matass_normalize_matrix(&x, &attr_types, &lower_bounds, &upper_bounds)?;
    let qualified_idx: Vec<usize> = y1
        .iter()
        .enumerate()
        .filter(|(_, row)| row.iter().all(|v| v.is_finite()))
        .map(|(i, _)| i)
        .collect();
    if qualified_idx.is_empty() {
        return Ok((vec![], vec![]));
    }

    // Etapa IV: re-normaliza apenas os objetos qualificados
    let x_qual: Vec<Vec<f64>> = qualified_idx.iter().map(|&i| x[i].clone()).collect();
    let y2 = matass_normalize_matrix(&x_qual, &attr_types, &lower_bounds, &upper_bounds)?;
    let p = y2.len();

    // Etapa V(3): z_ij = w_j * y_ij, ideais dinamicos max/min por coluna
    let mut z = vec![vec![0.0_f64; m]; p];
    let mut z_max = vec![f64::NEG_INFINITY; m];
    let mut z_min = vec![f64::INFINITY; m];
    for i in 0..p {
        for j in 0..m {
            let val = w_norm[j] * y2[i][j];
            z[i][j] = val;
            if val > z_max[j] {
                z_max[j] = val;
            }
            if val < z_min[j] {
                z_min[j] = val;
            }
        }
    }

    let mut scores = Vec::with_capacity(p);
    for i in 0..p {
        let mut s_pos_sq = 0.0_f64;
        let mut s_neg_sq = 0.0_f64;
        for j in 0..m {
            s_pos_sq += (z[i][j] - z_max[j]).powi(2);
            s_neg_sq += (z[i][j] - z_min[j]).powi(2);
        }
        let s_pos = s_pos_sq.sqrt();
        let s_neg = s_neg_sq.sqrt();
        let denom = s_pos + s_neg;
        scores.push(if denom > 1e-12 { s_neg / denom } else { 0.5 });
    }
    Ok((qualified_idx, scores))
}

/// Agregacao de Copeland (MATASS Etapa VI) sobre scores de K metodos para P objetos.
/// Retorna (win_values, ranking_indices_desc).
#[pyfunction]
pub fn copeland_aggregate(method_scores: Vec<Vec<f64>>) -> PyResult<(Vec<i64>, Vec<usize>)> {
    if method_scores.is_empty() || method_scores[0].is_empty() {
        return Ok((vec![], vec![]));
    }
    let p = method_scores[0].len();
    for s in &method_scores {
        if s.len() != p {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "copeland_aggregate: all method score vectors must have equal length",
            ));
        }
        if s.iter().any(|v| !v.is_finite()) {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "copeland_aggregate: method scores must be finite",
            ));
        }
    }
    let mut row_wins = vec![0_i64; p];
    let mut col_wins = vec![0_i64; p];
    for i in 0..p {
        for j in 0..p {
            if i == j {
                continue;
            }
            let mut sup = 0_i64;
            let mut inf = 0_i64;
            for m_scores in &method_scores {
                if m_scores[i] > m_scores[j] + 1e-12 {
                    sup += 1;
                } else if m_scores[j] > m_scores[i] + 1e-12 {
                    inf += 1;
                }
            }
            if sup > inf {
                row_wins[i] += 1;
                col_wins[j] += 1;
            }
        }
    }
    let win_values: Vec<i64> = (0..p).map(|i| row_wins[i] - col_wins[i]).collect();
    let mut ranking: Vec<usize> = (0..p).collect();
    ranking.sort_by(|&a, &b| win_values[b].cmp(&win_values[a]).then_with(|| a.cmp(&b)));
    Ok((win_values, ranking))
}

#[pymodule]
fn omnimind_metrics(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(normalize_l2, m)?)?;
    m.add_function(wrap_pyfunction!(cosine_similarity, m)?)?;
    m.add_function(wrap_pyfunction!(quadruple_topsis, m)?)?;
    m.add_function(wrap_pyfunction!(calculate_sarannya_entropy, m)?)?;
    m.add_function(wrap_pyfunction!(robustness_param_s, m)?)?;
    m.add_function(wrap_pyfunction!(robustness_comprehensive_s, m)?)?;
    m.add_function(wrap_pyfunction!(frequentist_ci_halfwidth, m)?)?;
    m.add_function(wrap_pyfunction!(matass_weighted_topsis, m)?)?;
    m.add_function(wrap_pyfunction!(copeland_aggregate, m)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn robustness_param_null_and_uniform_scaling() {
        let w0 = vec![vec![1.0, 2.0], vec![3.0, 4.0]];
        assert_eq!(robustness_param_s(w0.clone(), w0.clone()).unwrap(), 0.0);

        let eps = 0.1_f64;
        let wt = w0
            .iter()
            .map(|row| row.iter().map(|v| v * (1.0 + eps)).collect())
            .collect();
        let s = robustness_param_s(w0, wt).unwrap();
        let expected = eps * (1.0 + 2.0 + 3.0 + 4.0);
        assert!((s - expected).abs() < 1e-12, "got {s}, expected {expected}");
    }

    #[test]
    fn robustness_comprehensive_topology_drop() {
        let w0 = vec![vec![2.0, 5.0], vec![1.0, 3.0]];
        let d0 = vec![vec![1.0, 1.0], vec![1.0, 0.0]];
        let dt = vec![vec![1.0, 0.0], vec![1.0, 0.0]];
        let s = robustness_comprehensive_s(w0.clone(), d0, w0, dt).unwrap();
        assert!((s - 5.0).abs() < 1e-12, "expected 5.0, got {s}");
    }

    #[test]
    fn frequentist_ci_uses_sqrt_n() {
        let hw = frequentist_ci_halfwidth(2.0, 16, 1.96).unwrap();
        assert!((hw - (1.96 * 2.0 / 4.0)).abs() < 1e-12);
    }
}
