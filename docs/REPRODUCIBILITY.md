# REPRODUCIBILITY

> Português. English: [`docs/REPRODUCIBILITY_EN.md`](REPRODUCIBILITY_EN.md).

Este documento descreve como **reproduzir** o que este repositório publica — separando o que é verificável de perto do que é apenas afirmado.

## Princípio

- Tudo que pulsa aqui carrega **proveniência verificável** (`source`, `path`, `source_present`). Se a fonte real não está disponível, o campo é `null` com `source_present=false` — nunca um valor fictício (ver `SECURITY.md`, "Regra Zero").
- **Simulação nunca é apresentada como evidência observada** (ver o vocabulário em `docs/AGENT_CONTRIBUTION_POLICY.md`).
- O extrato público é reprodutível a partir dos bancos canônicos `/ release / Zenodo`, não a partir dos dados brutos do runtime interno.

## O que este repositório contém

- **Pulso público**: `data/pulse/current.json` (a batida mais recente do sistema, com `provenance.sources` apontando para bancos canônicos).
- **Papers e bancos de evidência publicados**:
  - **Livro (*Da Geometria à Substância* v2.4.2-rev2):** [`docs/zenodo_packs/livro_v242_rev2_20261126/`](zenodo_packs/livro_v242_rev2_20261126/) (`PDF` + `MD` em PT e EN; DOI Zenodo `10.5281/zenodo.24548874` / Concept DOI `10.5281/zenodo.22647856`).
  - **Artigo (*Computação Psicanalítica* v3.2):** [`docs/zenodo_packs/computacao_psicanalitica_v32_20261204/`](zenodo_packs/computacao_psicanalitica_v32_20261204/) (`PDF` + `DOCX` + `MD` em PT e EN; DOI Zenodo `10.5281/zenodo.24836647` / Concept DOI `10.5281/zenodo.24569373`).
  - **Bancos unificados e espelhos de experimentos:** `unified_evidence_v3.tar.gz` (74.587.004 bytes, SHA256 `c9ec7728b5ebc3eed399c984e59c1ffe56c54b8248464f45588c6fcbddf57c72`, 62 tabelas / 883.164 linhas) na **Release `v2.4.2-rev2`**, no **Zenodo** e no HuggingFace (`fabricioslv/omnimind-dodecatiad-v3-evidence`), complementado na `v3.2` pela síntese [`GRANGER_L4_AND_10K_SYNTHESIS_20261204.md`](https://github.com/fahbrain-omnimind/omni_worker/blob/master/docs/results/GRANGER_L4_AND_10K_SYNTHESIS_20261204.md) e pelos catálogos/parquets públicos no Hub (`fabricioslv/omnimind-gaia-dr4-milkyway`, `fabricioslv/omnimind-neuro-tacs-fiene-2026`, `fabricioslv/omnimind-fmri-percimag-parquets`).
- **Núcleo reproduzível**: `kernel_base/omnimind_public_base.tar.gz` + `kernel_base/colab_public_base_triad.py` (compila e testa 5 crates no Colab, sem root, sem token obrigatório).

## Passos de reprodução (trilha segura)

1. **Núcleo** — rode o Colab público:
   ```
   kernel_base/colab_public_base_triad.py
   ```
   Ele baixa o tarball do HF, compila os crates user-space e roda os testes. Não exige sudo nem altera o sistema.

2. **Simulação** — use o simulador (local), nunca o hardware, para reprodução rotineira. Requer `HF_TOKEN` opcional (repo público) — nunca cole um token privado.

3. **Evidência** — para os bancos de evidência e hashes, consulte o release do GitHub / Zenodo correspondente, não este repo (o git guarda o ponteiro, não os bytes).

## Verificação de hashes

Para qualquer release, confira o checksum reportado contra a soma do artefato baixado:

```bash
sha256sum <artefato.baixado>
```

Compare com o valor publicado na release / Zenodo. Se divergir, **não** use o artefato e reporte (ver `SECURITY.md`).

## Limitações

- A reprodução confirma que o **pipeline funciona e é determinístico sob as condições descritas** — não valida alegações biomédicas nem presença de consciência.
- Ambientes podem divergir (versão de `rustc`, libs). Registre a versão do ambiente ao reproduzir para comparabilidade.
- Itens marcados `[SIMULATED]` em papers são **modelo**, não dado empírico.

## Reportando uma reprodução

Ao reproduzir e obter resultado **diferente** do publicado, abra uma Issue com label `reproducibility`, informando: ambiente (OS, rustc, libs), comandos executados, resultado obtido vs esperado, e hashes.
