# pinwheel-d3-cover

> 日本語の解説: **[README.ja.md](README.ja.md)**

Smaller dominating certificates and verification tools for the 3-task, density-bound $5/6$ domain $\mathcal{D}_3$ in real-period pinwheel scheduling, accompanying:

- *A Simple Computer-Assisted Proof of the 5/6-Bound for Real-Period Pinwheel Scheduling* (arXiv:2611.10624)
- Paper's repository: <https://github.com/grzegorz-gutowski/pinwheel_scheduling>

## Upper-Bound Results ($\mathcal{D}_3$)

For $n = 3$ tasks with ordered densities $d_1 \ge d_2 \ge d_3 > 0$ and density bound $5/6$,

$$\mathcal{D}_3 = \{(d_1, d_2, d_3) : d_1 \ge d_2 \ge d_3 > 0,\ d_1 + d_2 + d_3 \le 5/6\}.$$

| Certificate | Words | Max word length | Notes |
| --- | ---: | ---: | --- |
| Paper's `packing_plans/proof_5_6/D3.txt` | 18 | 12 | Paper's certificate (Table 1) |
| [`proofs/D3_12words.txt`](proofs/D3_12words.txt) | **12** | 12 | Minimum word count among lengths $\le 23$ (found by HiGHS; this 12-word certificate comes from `--max-len 12`) |
| [`proofs/D3_11words.txt`](proofs/D3_11words.txt) | **11** | 24 | Minimum word count among lengths $\le 24$ (found by HiGHS) |

Scope of guarantees:

- **Strictly verified (domination and leave-one-out necessity):** Both certificates in `proofs/` dominate all of $\mathcal{D}_3$, and removing any single word leaves an undominated point. This is checked both by the paper's Z3 prover and by this repository's solver-free exact rational Fourier–Motzkin checker.
- **Solver-computed (minimum word count):** The claims that no smaller cover exists for lengths $\le 23$ (12 words) and $\le 24$ (11 words) rely on exhaustive enumeration and HiGHS (floating-point MIP); optimality certificates are not exported. No claim is made here for word lengths $\ge 25$.

### 11-Word Cover on $\Delta = \mathcal{D}_3 \cap \{d_1 + d_2 + d_3 = 5/6\}$

![11-word cover of D_3 in paper Figure 2 style](docs/figures/D3_11words.png)

### How the 11 Words Are Found (CEGAR Hole-Filling)

![CEGAR hole-filling animation](docs/figures/D3_11words_steps.gif)

Static 6-step overview: [`docs/figures/D3_11words_steps.png`](docs/figures/D3_11words_steps.png)

## Verifying with the Paper's Prover

Both certificates use the same `WORD,b1,b2,b3` format as the paper's repository, so their domination of $\mathcal{D}_3$ can be checked independently of how they were found using the paper's Z3-based prover (`--recompute-boxes` ignores stored box annotations and recomputes every dominance box from the word):

```sh
nix develop .#paper-prover
git clone https://github.com/grzegorz-gutowski/pinwheel_scheduling.git /tmp/pinwheel_scheduling
cd /tmp/pinwheel_scheduling
uv sync && uv run cpp-build

uv run python pinwheel_scheduling_packing_prover.py \
  --dimension 3 --density-bound 5/6 \
  --certificate /path/to/pinwheel-d3-cover/proofs/D3_12words.txt \
  --recompute-boxes --max-steps 0

uv run python pinwheel_scheduling_packing_prover.py \
  --dimension 3 --density-bound 5/6 \
  --certificate /path/to/pinwheel-d3-cover/proofs/D3_11words.txt \
  --recompute-boxes --max-steps 0
```

Expected output for both certificates (exit code 0):

```text
The supplied words dominate the specified domain: dimension 3; density at most 5/6; each density in (0, 1]
```
