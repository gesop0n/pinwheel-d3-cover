# pinwheel-d3-cover（日本語解説）

> English README: **[README.md](README.md)**

実周期 Pinwheel Scheduling における 5/6 境界の計算機援用証明論文：

- *A Simple Computer-Assisted Proof of the 5/6-Bound for Real-Period Pinwheel Scheduling* (arXiv:2611.10624)
- 元論文のリポジトリ: <https://github.com/grzegorz-gutowski/pinwheel_scheduling>

のうち、**仕事数 $n = 3$・密度和 $5/6$ 以下の領域 $\mathcal{D}_3$** に絞って、領域を覆う周期スケジュール（語）の個数をどこまで減らせるかを探索し、独立に検証するリポジトリです。

---

## このリポジトリで示していること

3 つの仕事それぞれの密度を $d_1 \ge d_2 \ge d_3 > 0$ としたとき、対象領域は

$$\mathcal{D}_3 = \{(d_1, d_2, d_3) \mid d_1 \ge d_2 \ge d_3 > 0,\ d_1 + d_2 + d_3 \le 5/6\}$$

です。本リポジトリでは、この領域 $\mathcal{D}_3$ を覆う **証明データ**（元論文のリポジトリでの *certificate*、書式 `語,上界1,上界2,上界3`）を与えています。

| 証明データ | 語数 | 最長の語 | 位置づけ |
| --- | ---: | ---: | --- |
| 元論文 `packing_plans/proof_5_6/D3.txt` | 18 | 12 | 論文に収録されているデータ（Table 1） |
| [`proofs/D3_12words.txt`](proofs/D3_12words.txt) | **12** | 12 | 長さ 23 以下の全語における最小語数（HiGHS による計算結果。同梱データは `--max-len 12` から取得） |
| [`proofs/D3_11words.txt`](proofs/D3_11words.txt) | **11** | 24 | 長さ 24 以下の全語における最小語数（HiGHS による計算結果） |

保証の範囲は次のとおりです。

- **厳密に検証済み（被覆と極小性）**：同梱の 12 語・11 語はいずれも $\mathcal{D}_3$ 全体を覆い、1 語でも外すと覆い残しが生じます。これは元論文の Z3 検証器と、本リポジトリのソルバを使わない Fourier–Motzkin 消去の両方で確認できます。
- **ソルバによる計算結果（語数の最小性）**：「長さ 23 以下では 11 語以下にできない」「長さ 24 以下では 10 語以下にできない」という最小性の主張は、全列挙と浮動小数点 MIP ソルバ HiGHS の最適性判定に依存しており、最適性の証明は出力されません。また、長さ 25 以上の語を含めた最小語数については本リポジトリでは主張していません。

### 11 語による被覆（上面スライス $\Delta = \mathcal{D}_3 \cap \{d_1 + d_2 + d_3 = 5/6\}$）

![11語による D_3 の被覆（元論文 Figure 2 スタイル）](docs/figures/D3_11words.png)

### 探索過程（CEGAR 穴埋めループ）

![CEGAR 穴埋めループのアニメーション](docs/figures/D3_11words_steps.gif)

6 コマ静止画版: [`docs/figures/D3_11words_steps.png`](docs/figures/D3_11words_steps.png)

---

## 結果だけを確かめる（元論文の検証器でチェック）

`proofs/D3_12words.txt` と `proofs/D3_11words.txt` は元論文のリポジトリと同じ書式のテキストファイルであり、被覆の正しさは見つけ方に依存しません。元論文のリポジトリ付属の Z3 ベース検証器にそのまま渡して確認できます。

```sh
# 元論文の検証器用 Nix シェルに入る
nix develop .#paper-prover

# 元論文のリポジトリを取得してビルド
git clone https://github.com/grzegorz-gutowski/pinwheel_scheduling.git /tmp/pinwheel_scheduling
cd /tmp/pinwheel_scheduling
uv sync && uv run cpp-build

# 本リポジトリの 12 語・11 語の証明データを検証
# （--recompute-boxes により、ファイル内の箱の注釈は使わず語から再計算する）
uv run python pinwheel_scheduling_packing_prover.py \
  --dimension 3 --density-bound 5/6 \
  --certificate /path/to/pinwheel-d3-cover/proofs/D3_12words.txt \
  --recompute-boxes --max-steps 0

uv run python pinwheel_scheduling_packing_prover.py \
  --dimension 3 --density-bound 5/6 \
  --certificate /path/to/pinwheel-d3-cover/proofs/D3_11words.txt \
  --recompute-boxes --max-steps 0
```

どちらも次のメッセージが出て終了コード 0 になれば、$\mathcal{D}_3$ 全体が覆われていることが確認できます。

```text
The supplied words dominate the specified domain: dimension 3; density at most 5/6; each density in (0, 1]
```
