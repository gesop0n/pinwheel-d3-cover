#!/usr/bin/env python3
"""Render paper-style cover figures and CEGAR hole-filling step figures / GIFs.

Uses only Python stdlib + matplotlib (+ Pillow for GIFs); no shapely dependency.

Usage:
  # Paper-style certificate figure (.png and .svg)
  python3 scripts/render_figures.py cover proofs/D3_11words.txt docs/figures/D3_11words.png

  # CEGAR hole-filling multi-panel static figure and/or animated GIF from `--trace-json`
  python3 scripts/render_figures.py steps /tmp/trace.json \
      --panel docs/figures/D3_11words_steps.png \
      --gif   docs/figures/D3_11words_steps.gif
"""

import argparse
from fractions import Fraction
import io
import json
import math
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import matplotlib.patheffects as pe
from matplotlib.lines import Line2D
from matplotlib.patches import FancyArrowPatch, Patch, Polygon as MplPolygon
from PIL import Image

INK = "#0b0b0b"
INK2 = "#52514e"
RED = "#d03b3b"
HOLE_FILL = "#f87171"
HOLE_HATCH = "#dc2626"
PALETTE = [
    "#2a78d6",
    "#eb6834",
    "#1baf7a",
    "#eda100",
    "#e87ba4",
    "#008300",
    "#6250d6",
    "#e34948",
]

S = Fraction(5, 6)
DOMAIN_TRI = [(5.0 / 18.0, 5.0 / 18.0), (5.0 / 12.0, 5.0 / 12.0), (5.0 / 6.0, 0.0)]
CHAR_W = 0.0079  # approx width of one 9.5pt monospace char in data units


def parse_bound(token: str) -> tuple[Fraction, bool]:
    token = token.strip()
    if token.startswith("<="):
        return Fraction(token[2:]), False
    if token.startswith("<"):
        return Fraction(token[1:]), True
    raise ValueError(f"Expected bound starting with < or <=, got: {token!r}")


def read_certificate(path: Path) -> list[tuple[str, list[tuple[Fraction, bool]]]]:
    entries = []
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = [p.strip() for p in line.split(",")]
        if len(parts) != 4:
            raise ValueError(f"Expected WORD,b1,b2,b3, got: {line!r}")
        entries.append((parts[0], [parse_bound(p) for p in parts[1:]]))
    return entries


def clip_polygon(poly: list[tuple[float, float]], fn) -> list[tuple[float, float]]:
    """Sutherland-Hodgman clipping against half-plane fn(x, y) >= 0."""
    if not poly:
        return []
    out: list[tuple[float, float]] = []
    n = len(poly)
    for i in range(n):
        a = poly[i]
        b = poly[(i + 1) % n]
        fa = fn(a[0], a[1])
        fb = fn(b[0], b[1])
        if fa >= -1e-12:
            out.append(a)
            if fb < -1e-12:
                t = fa / (fa - fb)
                out.append((a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])))
        elif fb >= -1e-12:
            t = fa / (fa - fb)
            out.append((a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])))
    return out


def clipped_tile(u1: float, u2: float, u3: float) -> list[tuple[float, float]]:
    """Intersection of B(w) with Delta in (d1, d2) coordinates."""
    poly = list(DOMAIN_TRI)
    poly = clip_polygon(poly, lambda x, y: u1 - x)
    poly = clip_polygon(poly, lambda x, y: u2 - y)
    poly = clip_polygon(poly, lambda x, y: (x + y) - (5.0 / 6.0 - u3))
    return poly


def poly_centroid(poly: list[tuple[float, float]]) -> tuple[float, float]:
    if len(poly) < 3:
        return (0.0, 0.0)
    area2 = 0.0
    cx = 0.0
    cy = 0.0
    n = len(poly)
    for i in range(n):
        x0, y0 = poly[i]
        x1, y1 = poly[(i + 1) % n]
        cross = x0 * y1 - x1 * y0
        area2 += cross
        cx += (x0 + x1) * cross
        cy += (y0 + y1) * cross
    if abs(area2) < 1e-15:
        return (sum(p[0] for p in poly) / n, sum(p[1] for p in poly) / n)
    return (cx / (3.0 * area2), cy / (3.0 * area2))


def word_triangle(u1: float, u2: float, u3: float) -> list[tuple[float, float]]:
    """Unclipped right-isosceles triangle d1 <= u1, d2 <= u2, d1 + d2 >= 5/6 - u3."""
    cc = 5.0 / 6.0 - u3
    return [(u1, u2), (u1, cc - u1), (cc - u2, u2)]


def assign_colors(boxes_float: list[tuple[float, float, float]]) -> list[str]:
    """Assign palette hues so reused hues sit as far apart as possible."""
    cents = [poly_centroid(clipped_tile(u1, u2, u3)) for (u1, u2, u3) in boxes_float]
    colors: list[str] = []
    for i, c in enumerate(cents):
        if i < len(PALETTE):
            colors.append(PALETTE[i])
            continue

        def nearest(h: str) -> float:
            return min(math.dist(c, cents[j]) for j in range(i) if colors[j] == h)

        colors.append(max(PALETTE, key=nearest))
    return colors


def draw_paper_axes(ax, compact: bool = False) -> None:
    ax.set_xlim(-0.035, 0.96 if not compact else 0.91)
    ax.set_ylim(-0.045, 0.56 if not compact else 0.53)
    ax.set_aspect("equal")
    ax.axis("off")

    x_end = 0.955 if not compact else 0.90
    y_end = 0.55 if not compact else 0.51
    arrow_scale = 14 if not compact else 10
    for x0, y0, x1, y1 in [(0, 0, x_end, 0), (0, 0, 0, y_end)]:
        ax.add_patch(
            FancyArrowPatch(
                (x0, y0),
                (x1, y1),
                arrowstyle="-|>",
                mutation_scale=arrow_scale,
                color=INK2,
                linewidth=1.0 if not compact else 0.8,
                zorder=5,
            )
        )

    axis_fs = 14 if not compact else 10
    tick_fs = 10.5 if not compact else 7.5
    ax.text(x_end - 0.01, -0.032 if compact else -0.028, "$d_1$", fontsize=axis_fs, color=INK2, ha="center")
    ax.text(-0.032 if compact else -0.028, y_end - 0.015, "$d_2$", fontsize=axis_fs, color=INK2, ha="center")

    xt = (
        [
            ("0", 0.0),
            ("5/18", 5 / 18),
            ("1/3", 1 / 3),
            ("5/12", 5 / 12),
            ("1/2", 1 / 2),
            ("2/3", 2 / 3),
            ("5/6", 5 / 6),
        ]
        if not compact
        else [("0", 0.0), ("1/3", 1 / 3), ("1/2", 1 / 2), ("2/3", 2 / 3), ("5/6", 5 / 6)]
    )
    yt = (
        [("5/18", 5 / 18), ("1/3", 1 / 3), ("5/12", 5 / 12), ("1/2", 1 / 2)]
        if not compact
        else [("1/3", 1 / 3), ("5/12", 5 / 12)]
    )
    tick_len = 0.007 if not compact else 0.006
    for label, v in xt:
        ax.plot([v, v], [-tick_len, tick_len], color=INK2, linewidth=0.8, zorder=5)
        ax.text(v, -0.026 if not compact else -0.030, label, fontsize=tick_fs, color=INK2, ha="center", va="center")
    for label, v in yt:
        ax.plot([-tick_len, tick_len], [v, v], color=INK2, linewidth=0.8, zorder=5)
        ax.text(-0.014 if not compact else -0.012, v, label, fontsize=tick_fs, color=INK2, ha="right", va="center")


def draw_domain_lines(ax, compact: bool = False) -> None:
    dash = dict(color=INK, linewidth=0.9 if not compact else 0.75, linestyle=(0, (3, 3)), zorder=4)
    ax.plot([0, 0.50 if compact else 0.52], [0, 0.50 if compact else 0.52], **dash)
    ax.plot([0.33 if compact else 0.305, 5 / 6], [5 / 6 - (0.33 if compact else 0.305), 0], **dash)
    ax.plot([0, 5 / 6], [5 / 12, 0], **dash)

    if not compact:
        ax.text(0.525, 0.515, r"$d_2 \leq d_1$", fontsize=13, color=INK2, va="center")
        ax.text(0.295, 0.528, r"$d_1 + d_2 < 5/6$", fontsize=13, color=INK2, ha="right", va="center")
        ax.text(0.018, 0.425, r"$d_1 + 2d_2 \geq 5/6$", fontsize=13, color=INK2, va="bottom")


def render_cover(cert_path: Path, out_path: Path) -> None:
    entries = read_certificate(cert_path)
    words = [w for w, _ in entries]
    boxes_frac = [b for _, b in entries]
    boxes_float = [(float(b[0][0]), float(b[1][0]), float(b[2][0])) for b in boxes_frac]
    colors = assign_colors(boxes_float)

    fig, ax = plt.subplots(figsize=(12, 7.2), facecolor="white")
    draw_paper_axes(ax, compact=False)

    # Word triangles (unclipped, paper Figure 2 style)
    for (u1, u2, u3), c in zip(boxes_float, colors):
        tri = word_triangle(u1, u2, u3)
        ax.add_patch(MplPolygon(tri, closed=True, facecolor=c, alpha=0.26, edgecolor="none", zorder=1))
    for (u1, u2, u3), c in zip(boxes_float, colors):
        tri = word_triangle(u1, u2, u3)
        ax.add_patch(MplPolygon(tri, closed=True, facecolor="none", edgecolor=c, linewidth=0.95, alpha=0.92, zorder=2))

    # Domain Delta hatched
    ax.add_patch(
        MplPolygon(
            DOMAIN_TRI,
            closed=True,
            facecolor="none",
            edgecolor="#6f6e69",
            hatch="//",
            linewidth=0,
            alpha=0.55,
            zorder=3,
        )
    )
    draw_domain_lines(ax, compact=False)

    # Red cross corners and word labels
    halo = [pe.withStroke(linewidth=2.6, foreground="white", alpha=0.9)]
    pts = [(u1, u2) for (u1, u2, _) in boxes_float]
    outer = [i for i, b in enumerate(boxes_frac) if b[0][0] + b[1][0] >= S]
    inner = [i for i in range(len(boxes_frac)) if i not in outer]

    for x, y in pts:
        ax.plot([x], [y], marker="x", color=RED, markersize=7, markeredgewidth=1.4, zorder=7)

    font = dict(fontsize=9.5, family="monospace", color=INK, zorder=8, path_effects=halo)

    def crowded(x0: float, x1: float, y0: float, y1: float, skip: int) -> bool:
        return any(j != skip and x0 < pts[j][0] < x1 and y0 < pts[j][1] < y1 for j in range(len(pts)))

    leaders = list(inner)
    for i in outer:
        x, y = pts[i]
        width = CHAR_W * len(words[i])
        if not crowded(x, x + 0.02 + width, y - 0.016, y + 0.016, i):
            ax.text(x + 0.010, y + 0.004, words[i], ha="left", va="bottom", **font)
        elif not crowded(x - 0.02 - width, x, y - 0.012, y + 0.035, i):
            ax.text(x - 0.008, y + 0.012, words[i], ha="right", va="bottom", **font)
        else:
            leaders.append(i)

    leaders.sort(key=lambda i: pts[i][0])
    m = max(len(leaders) - 1, 1)
    for k, i in enumerate(leaders):
        x, y = pts[i]
        tx = 0.27 + (0.60 - 0.27) * k / m
        ty = 0.130 - (0.130 - 0.030) * k / m
        ax.text(tx, ty, words[i], ha="right", va="center", **font)
        ax.add_patch(
            FancyArrowPatch(
                (tx + 0.004, ty),
                (x - 0.003, y - 0.006),
                arrowstyle="-|>",
                mutation_scale=9,
                connectionstyle="arc3,rad=0.22",
                color="#6f6e69",
                linewidth=0.8,
                zorder=6,
            )
        )

    out_path.parent.mkdir(parents=True, exist_ok=True)
    stem = out_path.with_suffix("")
    fig.savefig(str(stem) + ".png", dpi=300, facecolor="white", bbox_inches="tight", pad_inches=0.08)
    fig.savefig(str(stem) + ".svg", facecolor="white", bbox_inches="tight", pad_inches=0.08)
    plt.close(fig)
    print(f"cover ({len(words)} words) -> {stem}.png, {stem}.svg")


def build_word_color_map(steps: list[dict]) -> dict[str, str]:
    """Stable color per word across all CEGAR frames (final chosen words colored first)."""
    unique_words: list[str] = []
    unique_boxes: list[tuple[float, float, float]] = []
    seen: set[str] = set()
    # Final step first so the finished 11-word cover has optimal color separation.
    for step in reversed(steps):
        for item in step["chosen"]:
            w = item["word"]
            if w not in seen:
                seen.add(w)
                b = item["bounds"]
                unique_words.append(w)
                unique_boxes.append((b[0][0] / b[0][1], b[1][0] / b[1][1], b[2][0] / b[2][1]))
    colors = assign_colors(unique_boxes)
    return dict(zip(unique_words, colors))


def draw_step_on_axis(
    ax,
    step: dict,
    prev_points: list[tuple[float, float]],
    word_colors: dict[str, str],
    compact: bool,
    step_label: str,
) -> None:
    draw_paper_axes(ax, compact=compact)

    chosen = step["chosen"]
    added_holes = [(h[0][0] / h[0][1], h[1][0] / h[1][1]) for h in step["added_holes"]]
    is_covered = len(added_holes) == 0

    # Layer 1: Highlight entire domain Delta in soft red wash + hatch as "uncovered"
    if not is_covered:
        ax.add_patch(
            MplPolygon(
                DOMAIN_TRI,
                closed=True,
                facecolor=HOLE_FILL,
                alpha=0.22,
                edgecolor="none",
                zorder=0.5,
            )
        )
        ax.add_patch(
            MplPolygon(
                DOMAIN_TRI,
                closed=True,
                facecolor="none",
                edgecolor=HOLE_HATCH,
                hatch="///",
                linewidth=0,
                alpha=0.38,
                zorder=0.6,
            )
        )

    # Layer 2: Erase red uncovered wash wherever a chosen box covers Delta
    for item in chosen:
        b = item["bounds"]
        u1, u2, u3 = b[0][0] / b[0][1], b[1][0] / b[1][1], b[2][0] / b[2][1]
        clipped = clipped_tile(u1, u2, u3)
        if len(clipped) >= 3:
            ax.add_patch(
                MplPolygon(
                    clipped,
                    closed=True,
                    facecolor="white",
                    edgecolor="white",
                    linewidth=0.6,
                    zorder=1.0,
                )
            )

    # Layer 3: Draw full unclipped paper-style triangles for chosen words
    for item in chosen:
        b = item["bounds"]
        u1, u2, u3 = b[0][0] / b[0][1], b[1][0] / b[1][1], b[2][0] / b[2][1]
        c = word_colors[item["word"]]
        tri = word_triangle(u1, u2, u3)
        ax.add_patch(MplPolygon(tri, closed=True, facecolor=c, alpha=0.24, edgecolor="none", zorder=2.0))
        ax.add_patch(
            MplPolygon(
                tri,
                closed=True,
                facecolor="none",
                edgecolor=c,
                linewidth=0.85 if compact else 1.0,
                alpha=0.90,
                zorder=2.5,
            )
        )

    # Layer 4: Subtle neutral hatch on Delta + 3 dashed domain constraints
    ax.add_patch(
        MplPolygon(
            DOMAIN_TRI,
            closed=True,
            facecolor="none",
            edgecolor="#6f6e69",
            hatch="//",
            linewidth=0,
            alpha=0.35 if not is_covered else 0.50,
            zorder=3.0,
        )
    )
    draw_domain_lines(ax, compact=compact)

    # Layer 5: Red cross at each chosen word's corner (u1, u2)
    if chosen:
        xs = [it["bounds"][0][0] / it["bounds"][0][1] for it in chosen]
        ys = [it["bounds"][1][0] / it["bounds"][1][1] for it in chosen]
        ax.plot(
            xs,
            ys,
            linestyle="none",
            marker="x",
            color=RED,
            markersize=4.8 if compact else 6.5,
            markeredgewidth=1.1 if compact else 1.4,
            zorder=6,
        )

    # Layer 6: Previously accumulated witness points P
    if prev_points:
        px, py = zip(*prev_points)
        ax.scatter(
            px,
            py,
            s=5 if compact else 9,
            color="#262523",
            alpha=0.55,
            linewidths=0,
            zorder=7,
        )

    # Layer 7: Newly discovered holes in this step
    if added_holes:
        hx, hy = zip(*added_holes)
        ax.scatter(
            hx,
            hy,
            s=22 if compact else 42,
            color=RED,
            edgecolors="white",
            linewidths=0.6 if compact else 0.9,
            zorder=8,
        )

    status_color = "#15803d" if is_covered else INK
    ax.set_title(
        step_label,
        fontsize=9.5 if compact else 12,
        color=status_color,
        fontweight="bold" if is_covered else "normal",
        pad=4 if compact else 8,
    )


def select_milestone_indices(stage1_steps: list[dict], target_panels: int = 6) -> list[int]:
    """Select representative steps across Stage 1 from initial cover to COVERED."""
    n = len(stage1_steps)
    if n <= target_panels:
        return list(range(n))

    final_k = len(stage1_steps[-1]["chosen"])
    chosen_indices: list[int] = []

    # First step with >= 1 chosen word
    first_nonempty = next((i for i, s in enumerate(stage1_steps) if len(s["chosen"]) >= 1), 0)
    chosen_indices.append(first_nonempty)

    # Target word counts for middle panels: ~40%, ~70%, k-1, and first k (with holes)
    targets = [
        max(2, round(final_k * 0.42)),
        max(3, round(final_k * 0.72)),
        max(4, final_k - 1),
        final_k,
    ]
    for tgt in targets:
        idx = next(
            (
                i
                for i, s in enumerate(stage1_steps[:-1])
                if len(s["chosen"]) >= tgt and i not in chosen_indices
            ),
            None,
        )
        if idx is not None:
            chosen_indices.append(idx)

    # Always end on the final COVERED step
    if (n - 1) not in chosen_indices:
        chosen_indices.append(n - 1)

    # Backfill evenly if fewer than target_panels were collected
    while len(chosen_indices) < target_panels:
        chosen_indices.sort()
        best_gap = -1
        best_mid = None
        for a, b in zip(chosen_indices, chosen_indices[1:]):
            if b - a > best_gap and b - a > 1:
                best_gap = b - a
                best_mid = (a + b) // 2
        if best_mid is None:
            break
        chosen_indices.append(best_mid)

    chosen_indices.sort()
    return chosen_indices[:target_panels]


def plural(n: int, singular: str, plural_form: str | None = None) -> str:
    return f"{n} {singular if n == 1 else (plural_form or singular + 's')}"


def render_steps(trace_path: Path, panel_out: Path | None, gif_out: Path | None) -> None:
    data = json.loads(trace_path.read_text(encoding="utf-8"))
    all_steps: list[dict] = data["steps"]
    stage1_steps = [s for s in all_steps if s["phase"] == "stage1"]
    if not stage1_steps:
        raise ValueError("Trace JSON contains no stage1 steps")

    # Precompute accumulated witness points before each Stage 1 step
    accum_before: list[list[tuple[float, float]]] = []
    acc: list[tuple[float, float]] = []
    for s in stage1_steps:
        accum_before.append(list(acc))
        for h in s["added_holes"]:
            acc.append((h[0][0] / h[0][1], h[1][0] / h[1][1]))

    word_colors = build_word_color_map(stage1_steps)

    legend_handles = [
        Patch(facecolor=HOLE_FILL, alpha=0.35, edgecolor=HOLE_HATCH, hatch="///", label="Uncovered region"),
        Line2D([0], [0], marker="x", color=RED, linestyle="none", markersize=6, markeredgewidth=1.4, label=r"Selected box corner $(u_1, u_2)$"),
        Line2D([0], [0], marker="o", color="#262523", linestyle="none", markersize=4, alpha=0.7, label="Accumulated witness points $P$"),
        Line2D([0], [0], marker="o", color=RED, markeredgecolor="white", linestyle="none", markersize=6.5, label="New holes found this step"),
    ]

    if panel_out is not None:
        idxs = select_milestone_indices(stage1_steps, target_panels=6)
        fig, axes = plt.subplots(2, 3, figsize=(13.5, 7.6), facecolor="white")
        fig.subplots_adjust(left=0.03, right=0.98, top=0.87, bottom=0.04, wspace=0.12, hspace=0.22)
        fig.suptitle(
            f"CEGAR Hole-Filling Search on $\\Delta$ ({data['pool_maximal_boxes']} maximal candidates \u2192 {len(stage1_steps[-1]['chosen'])} words)",
            fontsize=13,
            fontweight="bold",
            color=INK,
            y=0.965,
        )
        fig.legend(
            handles=legend_handles,
            loc="upper center",
            bbox_to_anchor=(0.5, 0.925),
            ncol=4,
            frameon=False,
            fontsize=9.5,
        )

        for ax, idx in zip(axes.flat, idxs):
            s = stage1_steps[idx]
            k = len(s["chosen"])
            nh = len(s["added_holes"])
            np_ = s["num_points"]
            if nh == 0:
                lbl = f"Iter {s['iteration']}: {plural(k, 'word')} ({plural(np_, 'pt')}) — COVERED"
            else:
                lbl = f"Iter {s['iteration']}: {plural(k, 'word')} ({plural(np_, 'pt')}, +{plural(nh, 'hole')})"
            draw_step_on_axis(ax, s, accum_before[idx], word_colors, compact=True, step_label=lbl)

        panel_out.parent.mkdir(parents=True, exist_ok=True)
        fig.savefig(panel_out, dpi=240, facecolor="white")
        plt.close(fig)
        print(f"steps panel ({len(idxs)} milestones) -> {panel_out}")

    if gif_out is not None:
        frames: list[Image.Image] = []
        durations: list[int] = []
        for idx, s in enumerate(stage1_steps):
            fig, ax = plt.subplots(figsize=(8.6, 5.6), facecolor="white")
            fig.subplots_adjust(left=0.05, right=0.97, top=0.84, bottom=0.05)
            k = len(s["chosen"])
            nh = len(s["added_holes"])
            np_ = s["num_points"]
            if nh == 0:
                lbl = f"CEGAR Iter {s['iteration']}/{len(stage1_steps)}: {plural(k, 'word')} ({np_} witness points) — COVERED"
            else:
                lbl = f"CEGAR Iter {s['iteration']}/{len(stage1_steps)}: {plural(k, 'word')} ({plural(np_, 'pt')} \u2192 +{plural(nh, 'new hole')})"
            draw_step_on_axis(ax, s, accum_before[idx], word_colors, compact=False, step_label=lbl)
            fig.legend(
                handles=legend_handles,
                loc="upper center",
                bbox_to_anchor=(0.5, 0.955),
                ncol=2,
                frameon=False,
                fontsize=8.5,
            )

            buf = io.BytesIO()
            fig.savefig(buf, format="png", dpi=115, facecolor="white")
            plt.close(fig)
            buf.seek(0)
            img = Image.open(buf).convert("P", palette=Image.ADAPTIVE, colors=256)
            frames.append(img)
            durations.append(2600 if nh == 0 else (700 if idx < 5 else 450))

        gif_out.parent.mkdir(parents=True, exist_ok=True)
        frames[0].save(
            gif_out,
            save_all=True,
            append_images=frames[1:],
            duration=durations,
            loop=0,
            optimize=True,
        )
        print(f"steps gif ({len(frames)} frames) -> {gif_out}")


def main() -> None:
    parser = argparse.ArgumentParser(description="Render pinwheel-d3-cover paper-style figures and CEGAR steps.")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_cov = sub.add_parser("cover", help="Render paper-style certificate figure (.png and .svg)")
    p_cov.add_argument("cert", type=Path, help="Certificate file (e.g. proofs/D3_11words.txt)")
    p_cov.add_argument("output", type=Path, help="Output PNG path (also writes .svg)")

    p_st = sub.add_parser("steps", help="Render CEGAR hole-filling multi-panel figure and/or GIF")
    p_st.add_argument("trace_json", type=Path, help="Trace JSON from `upper solve --trace-json`")
    p_st.add_argument("--panel", type=Path, default=None, help="Output path for 2x3 static step panel PNG")
    p_st.add_argument("--gif", type=Path, default=None, help="Output path for animated GIF")

    args = parser.parse_args()
    if args.cmd == "cover":
        render_cover(args.cert, args.output)
    elif args.cmd == "steps":
        if args.panel is None and args.gif is None:
            raise SystemExit("Specify at least one of --panel or --gif")
        render_steps(args.trace_json, args.panel, args.gif)


if __name__ == "__main__":
    main()
