# COMECE AQUI — Doxihewu-OmniMind-Kernel (passo a passo)

> Guia rápido construído a partir das dificuldades **reais** da instalação em
> VM Google Colab (2026-12-08). Repo complementar: `omnimind-native` (ver seu `COMECE_AQUI.md`).

## 1. Caminho rápido (Colab — recomendado)

```bash
# Repo é público — nenhum token necessário
git clone https://github.com/fahbrain-omnimind/Doxihewu-OmniMind-Kernel
cd Doxihewu-OmniMind-Kernel
python3 colab_public_base_triad.py
```

O script faz tudo: instala rustup (`source ~/.cargo/env` interno), baixa o tarball
do HuggingFace, compila 5 crates e roda 7 testes. Esperado: **ALL TESTS PASSED**
(leva ~10–15 min no Colab).

## 2. Build manual (Linux local)

```bash
# Pré-requisitos
sudo apt-get install -y python3-dev curl build-essential
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source ~/.cargo/env                      # ← sem isso: cargo: command not found

mkdir omnimind && tar xzf omnimind_public_base.tar.gz -C omnimind
export PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1   # Python ≥3.13

# Build por crate (ordem recomendada no README §Build order)
cd omnimind/src/kernel/kernel_compute && cargo build --release
cd ../freud10d && cargo build --release
cd ../sovereign_kuramoto && cargo build --release
cd ../somatic_daemon && cargo build --release
cd ../sovereign_daemon && cargo build --release
```

Instalar `.so` PyO3 no site-packages:

```bash
SP=$(python -c "import site; print(site.getsitepackages()[0])")
cp kernel_compute/target/release/libomnimind_kernel_compute.so $SP/omnimind_kernel_compute.so
cp freud10d/target/release/libomnimind_freud10d.so $SP/omnimind_freud10d.so
cp sovereign_kuramoto/target/release/libomnimind_sovereign_kuramoto.so $SP/omnimind_sovereign_kuramoto.so
```

## 3. Testes

```python
import omnimind_kernel_compute as ok
ok.compute_maat_balance(0.5, 0.6, 0.7)          # → 0.85

from omnimind_freud10d import Freud10DApparatus
f = Freud10DApparatus(128); f.forward([0.1]*128); f.inrc_recommend()

import omnimind_sovereign_kuramoto as osk       # Kuramoto + LIF + Hopf
```

Daemons (esperam `PROJECT_ROOT`):

```bash
PROJECT_ROOT=/tmp/omnimind ./omnimind-somatic-daemon     # grava JSON + SQLite
PROJECT_ROOT=/tmp/omnimind ./omnimind-sovereign-daemon
```

## 4. Módulo de kernel `sovereign_module` (procfs `/proc/omnimind`)

```bash
sudo apt-get install -y linux-headers-$(uname -r)   # falha no Colab (kernel custom)
cd src/kernel/sovereign_module
make            # usa /lib/modules/$(uname -r)/build
sudo insmod sovereign_module.ko
cat /proc/omnimind/state
echo "DOXIHEWU::TAXIWUDO-katu" | sudo tee /proc/omnimind/intent
sudo rmmod sovereign_module
```

**Armadilhas:**
- **Colab não tem headers do kernel 6.6.159+** → módulo não compila na VM.
  Testar em bare metal ou QEMU.
- `insmod` exige root; bug de módulo = panic do kernel inteiro.
- DKMS: `AUTOINSTALL="yes"` reconstrói em updates de kernel.

## 5. eBPF monitor (`ebpf_monitor`)

```bash
# Requer: root, Rust nightly 2026-03-18 (rust-toolchain.toml), kernel ≥5.5 com BTF
cd src/kernel/ebpf_monitor
rustup toolchain install nightly-2026-03-18 --component rust-src
rustup target add bpfel-unknown-none --toolchain nightly-2026-03-18
./build.sh          # compila eBPF + loader userspace
sudo ./target/release/ebpf-monitor-user   # escreve /run/omnimind/ebpf_metrics.json
```

- NÃO é compilado pelo teste Colab (só os 5 crates principais).
- Tracepoints `execve`/`openat` obrigatórios; demais falham silenciosamente.

## 6. Armadilhas confirmadas nesta VM (2026-12-08)

| Problema | Solução |
|----------|---------|
| `cargo: command not found` após rustup | `source ~/.cargo/env` |
| Cargo.lock v4 não lido por cargo antigo | script já remove lockfiles |
| Python 3.13 + PyO3 | `PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1` |
| Headers do kernel Colab indisponíveis | bare metal/QEMU para módulo |
| QEMU no Ubuntu | pacote é `qemu-system-x86` (não `qemu-system-x86_64`) |
| Timeout de build em célula Colab | build manual dos crates é mais controlável |

## 7. Relacionamento com omnimind-native

- Este repo = triada + neural layer + procfs + eBPF (público, Apache-2.0/GPL-2.0).
- `omnimind-native` (privado) = ternário/septenary/bayesian + OMNIHOT1 + QEMU module.
- Ambos compartilham conceitos: Φ, dodecatíade, síndrome/erro, estados soberanos.

## 8. Ambiente já preparado nesta VM (2026-12-08)

- Rust 1.100.1, python3-dev, clang/lld, sqlite3, valgrind, gdb, QEMU 8.x
- `gh` logado (fahbrain-omnimind), `hf` logado (fabricioslv)
- 5 crates compilados e 7 testes passando via `colab_public_base_triad.py`
