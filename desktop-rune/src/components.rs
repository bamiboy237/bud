use rune::{Color, El, LineCap, Shape, Tx, canvas, col, el, row};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    chat,
    state::{State, string},
    theme::{
        KPI, LABEL, META, MICRO, ROW_TITLE, TABULAR, Theme, badge, card, dither_backdrop, dot,
        hairline, inline, label, paragraph, section_header,
    },
};

const MAX_DEPTH: usize = 4;
const MAX_NODES: usize = 64;
const MAX_CHILDREN: usize = 24;
const MAX_ROWS: usize = 100;
const MAX_SERIES: usize = 12;
const MAX_COLS: usize = 8;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum UiNode {
    Stack {
        direction: Option<String>,
        gap: Option<String>,
        children: Vec<UiNode>,
    },
    Card {
        title: Option<String>,
        subtitle: Option<String>,
        tone: Option<String>,
        #[serde(default)]
        shader_backdrop: bool,
        #[serde(default)]
        children: Vec<UiNode>,
    },
    Badge {
        label: String,
        tone: Option<String>,
    },
    Metric {
        label: String,
        value: String,
        delta: Option<String>,
        tone: Option<String>,
    },
    Breakdown {
        title: Option<String>,
        unit: Option<String>,
        items: Vec<SeriesPoint>,
    },
    Table {
        columns: Vec<String>,
        #[serde(default)]
        rows: Vec<Vec<String>>,
        caption: Option<String>,
    },
    BarChart {
        title: Option<String>,
        unit: Option<String>,
        bars: Vec<SeriesPoint>,
        #[serde(default)]
        sparkline: bool,
    },
    Diff {
        reference: Option<String>,
        rows: Vec<DiffRow>,
        note: Option<String>,
    },
    Markdown {
        body: String,
    },
    Artifact {
        title: String,
        path: String,
        kind_label: Option<String>,
        excerpt: Option<String>,
    },
}

#[derive(Deserialize)]
struct SurfaceSpec {
    surface_id: String,
    surface: Option<String>,
    title: String,
    status: Option<String>,
    root: UiNode,
}
#[derive(Deserialize)]
struct SeriesPoint {
    label: String,
    value: f64,
    tone: Option<String>,
}
#[derive(Deserialize)]
struct DiffRow {
    label: String,
    before: String,
    after: String,
}

fn bounded(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max
}
fn opt_bounded(text: &Option<String>, max: usize) -> bool {
    text.as_deref().is_none_or(|v| bounded(v, max))
}
fn safe_rel_path(path: &str) -> bool {
    let p = path.trim();
    !p.is_empty()
        && p.len() <= 260
        && !p.starts_with('/')
        && !p.contains(['\\', '\0'])
        && !p.contains("://")
        && !p.chars().any(|c| c < ' ')
        && p.split('/').all(|s| s != "..")
}

fn valid_series(
    title: &Option<String>,
    unit: &Option<String>,
    pts: &[SeriesPoint],
    max_lbl: usize,
    non_neg: bool,
) -> bool {
    opt_bounded(title, 120)
        && opt_bounded(unit, 24)
        && (1..=MAX_SERIES).contains(&pts.len())
        && pts.iter().all(|p| {
            bounded(&p.label, max_lbl) && p.value.is_finite() && (!non_neg || p.value >= 0.0)
        })
}

fn validate_surface(raw: &Value) -> Option<SurfaceSpec> {
    let spec: SurfaceSpec = serde_json::from_value(raw.clone()).ok()?;
    let id_ok = (1..=64).contains(&spec.surface_id.len())
        && spec
            .surface_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !id_ok
        || !matches!(
            spec.surface.as_deref(),
            None | Some("chat" | "home" | "both")
        )
        || !matches!(
            spec.status.as_deref(),
            None | Some("active" | "done" | "needs_you")
        )
        || !bounded(&spec.title, 120)
    {
        return None;
    }
    let mut stack = vec![(&spec.root, 1usize)];
    let mut count = 0usize;
    while let Some((node, depth)) = stack.pop() {
        count += 1;
        if depth > MAX_DEPTH || count > MAX_NODES {
            return None;
        }
        let ok = match node {
            UiNode::Stack {
                direction,
                gap,
                children,
            } => {
                stack.extend(children.iter().map(|c| (c, depth + 1)));
                matches!(direction.as_deref(), None | Some("vertical" | "horizontal"))
                    && matches!(gap.as_deref(), None | Some("sm" | "md" | "lg"))
                    && (1..=MAX_CHILDREN).contains(&children.len())
            }
            UiNode::Card {
                title,
                subtitle,
                tone,
                children,
                ..
            } => {
                stack.extend(children.iter().map(|c| (c, depth + 1)));
                matches!(
                    tone.as_deref(),
                    None | Some("default" | "subtle" | "accent")
                ) && opt_bounded(title, 120)
                    && opt_bounded(subtitle, 240)
                    && children.len() <= MAX_CHILDREN
            }
            UiNode::Badge { label, .. } => bounded(label, 48),
            UiNode::Metric {
                label,
                value,
                delta,
                ..
            } => bounded(label, 64) && bounded(value, 64) && opt_bounded(delta, 40),
            UiNode::Breakdown { title, unit, items } => valid_series(title, unit, items, 64, true),
            UiNode::Table {
                columns,
                rows,
                caption,
            } => {
                (1..=MAX_COLS).contains(&columns.len())
                    && columns.iter().all(|c| bounded(c, 80))
                    && rows.len() <= MAX_ROWS
                    && opt_bounded(caption, 200)
                    && rows.iter().all(|r| {
                        r.len() == columns.len() && r.iter().all(|c| c.chars().count() <= 240)
                    })
            }
            UiNode::BarChart {
                title, unit, bars, ..
            } => valid_series(title, unit, bars, 48, false),
            UiNode::Diff {
                reference,
                rows,
                note,
            } => {
                opt_bounded(reference, 120)
                    && (1..=MAX_SERIES).contains(&rows.len())
                    && opt_bounded(note, 600)
                    && rows.iter().all(|r| {
                        bounded(&r.label, 48)
                            && r.before.chars().count() <= 120
                            && r.after.chars().count() <= 120
                    })
            }
            UiNode::Markdown { body } => bounded(body, 8_000),
            UiNode::Artifact {
                title,
                path,
                kind_label,
                excerpt,
            } => {
                bounded(title, 120)
                    && safe_rel_path(path)
                    && opt_bounded(kind_label, 32)
                    && opt_bounded(excerpt, 2_400)
            }
        };
        if !ok {
            return None;
        }
    }
    Some(spec)
}

fn series_color(tone: Option<&str>, idx: usize, t: Theme) -> Color {
    tone.filter(|s| *s != "series")
        .map_or(t.series[idx % t.series.len()], |s| t.tone_color(s))
}

fn fmt_val(v: f64, unit: Option<&str>) -> String {
    unit.map_or_else(|| format!("{v:.1}"), |u| format!("{v:.1} {u}"))
}

fn table_cell(text: &str, idx: usize, style: rune::tok::TextStyle, color: Color) -> El {
    label(text, style, color)
        .truncate_fade()
        .grow(if idx == 0 { 1.4 } else { 1.0 })
        .min_w(0.0)
}

fn boxed(t: Theme) -> El {
    col()
        .w_full()
        .radius(8.0)
        .border(1.0, t.rule)
        .clip_rounded(8.0)
}

fn hairline_box(header: Option<El>, items: Vec<El>, footer: Option<El>, t: Theme) -> El {
    let has_header = header.is_some();
    let mut out = boxed(t);
    if let Some(h) = header {
        out = out.child(h);
    }
    for (idx, item) in items.into_iter().enumerate() {
        if has_header || idx > 0 {
            out = out.child(hairline(t));
        }
        out = out.child(item);
    }
    if let Some(f) = footer {
        out = out.child(hairline(t)).child(f);
    }
    out
}

pub fn render_surface(s: &State, raw: &Value, t: Theme) -> El {
    let Some(spec) = validate_surface(raw) else {
        let title = string(raw, "title");
        return card(t)
            .key("surface-fallback")
            .padding(14.0)
            .gap(6.0)
            .child(label(
                if title.trim().is_empty() {
                    "Unsupported view"
                } else {
                    title
                },
                ROW_TITLE,
                t.ink,
            ))
            .child(paragraph(
                "This structured surface could not be validated cleanly.",
                t.secondary,
            ));
    };
    let (txt, col_c) = match spec.status.as_deref() {
        Some("done") => ("Done", t.good),
        Some("needs_you") => ("Needs review", t.warn),
        _ => ("Live", t.accent),
    };
    let status = badge(txt, col_c, t);
    let mut ctx = RenderCtx {
        state: s,
        surface_id: &spec.surface_id,
        theme: t,
        counter: 0,
    };
    if matches!(&spec.root, UiNode::Card { .. }) {
        return ctx
            .render_card(&spec.root, Some((&spec.title, status)))
            .key(format!("surface-{}", spec.surface_id));
    }
    card(t)
        .key(format!("surface-{}", spec.surface_id))
        .padding(14.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(label(&spec.title, ROW_TITLE, t.ink).grow(1.0).min_w(0.0))
                .child(status),
        )
        .child(hairline(t))
        .child(ctx.render(&spec.root))
}

struct RenderCtx<'a> {
    state: &'a State,
    surface_id: &'a str,
    theme: Theme,
    counter: usize,
}

impl RenderCtx<'_> {
    fn next_key(&mut self, prefix: &str) -> String {
        self.counter += 1;
        format!("{}-{prefix}-{}", self.surface_id, self.counter)
    }

    fn render_card(&mut self, node: &UiNode, surface_hdr: Option<(&str, El)>) -> El {
        let UiNode::Card {
            title,
            subtitle,
            tone,
            shader_backdrop,
            children,
        } = node
        else {
            return el();
        };
        let (t, tone) = (self.theme, tone.as_deref().unwrap_or("default"));
        let items: Vec<El> = children.iter().map(|c| self.render(c)).collect();
        let mut shell = card(t)
            .fill(if tone == "subtle" { t.well } else { t.card })
            .clip_rounded(12.0);
        if *shader_backdrop {
            shell = shell.child(dither_backdrop(t));
        }
        let mut inner = col().w_full().gap(10.0);
        if let Some(heading) = title
            .as_deref()
            .or_else(|| surface_hdr.as_ref().map(|(h, _)| *h))
        {
            let mut hdr = row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(label(heading, ROW_TITLE, t.ink).grow(1.0).min_w(0.0));
            if let Some((_, b)) = surface_hdr {
                hdr = hdr.child(b);
            }
            let mut top = col().w_full().gap(3.0).child(hdr);
            if let Some(sub) = subtitle {
                top = top.child(paragraph(sub, t.secondary));
            }
            if tone == "accent" {
                let hdr_band = col()
                    .w_full()
                    .px(14.0)
                    .py(10.0)
                    .fill(t.tint_header)
                    .border_sides([0.0, 0.0, 1.0, 0.0], t.rule)
                    .child(top);
                return shell.child(
                    inner
                        .child(hdr_band)
                        .child(col().w_full().px(14.0).pb(14.0).gap(10.0).children(items)),
                );
            }
            inner = inner.child(top);
            if !items.is_empty() {
                inner = inner.child(hairline(t));
            }
        }
        shell.child(inner.children(items).padding(14.0))
    }

    fn render(&mut self, node: &UiNode) -> El {
        let t = self.theme;
        match node {
            UiNode::Stack {
                direction,
                gap,
                children,
            } => {
                let px = match gap.as_deref() {
                    Some("sm") => 6.0,
                    Some("lg") => 16.0,
                    _ => 10.0,
                };
                if direction.as_deref() == Some("horizontal") {
                    row().w_full().gap(px).items_stretch().children(
                        children
                            .iter()
                            .map(|c| col().grow(1.0).min_w(0.0).child(self.render(c))),
                    )
                } else {
                    col()
                        .w_full()
                        .gap(px)
                        .children(children.iter().map(|c| self.render(c)))
                }
            }
            UiNode::Card { .. } => self.render_card(node, None),
            UiNode::Badge { label, tone } => {
                badge(label, t.tone_color(tone.as_deref().unwrap_or("neutral")), t)
            }
            UiNode::Metric {
                label: title,
                value,
                delta,
                tone,
            } => {
                let mut out = col()
                    .w_full()
                    .padding(11.0)
                    .gap(4.0)
                    .radius(8.0)
                    .fill(t.well)
                    .border(1.0, t.rule)
                    .child(label(title, MICRO, t.muted).truncate_fade())
                    .child(label(value, KPI, t.ink).truncate_fade());
                if let Some(d) = delta {
                    out = out.child(row().w_full().child(badge(
                        d,
                        t.tone_color(tone.as_deref().unwrap_or("neutral")),
                        t,
                    )));
                }
                out
            }
            UiNode::Breakdown { title, unit, items } => {
                self.breakdown(title.as_deref(), unit.as_deref(), items)
            }
            UiNode::Table {
                columns,
                rows,
                caption,
            } => self.table(columns, rows, caption.as_deref()),
            UiNode::BarChart {
                title,
                unit,
                bars,
                sparkline,
            } => self.bar_chart(title.as_deref(), unit.as_deref(), bars, *sparkline),
            UiNode::Diff {
                reference,
                rows,
                note,
            } => self.diff(reference.as_deref(), rows, note.as_deref()),
            UiNode::Markdown { body } => {
                let k = self.next_key("md");
                chat::markdown(self.state, &k, body, t)
            }
            UiNode::Artifact {
                title,
                path,
                kind_label,
                excerpt,
            } => self.artifact(
                title,
                path,
                kind_label.as_deref().unwrap_or("File"),
                excerpt.as_deref(),
            ),
        }
    }

    fn breakdown(&self, title: Option<&str>, unit: Option<&str>, items: &[SeriesPoint]) -> El {
        let t = self.theme;
        let total: f64 = items.iter().map(|i| i.value).sum::<f64>().max(0.0001);
        let mut out = col().w_full().gap(8.0);
        if let Some(title) = title {
            out = out.child(section_header(
                title,
                unit.map(|u| format!("{total:.1} {u}")).as_deref(),
                t,
            ));
        }
        let bar = row()
            .w_full()
            .h(6.0)
            .gap(2.0)
            .radius(3.0)
            .clip_rounded(3.0)
            .children(items.iter().enumerate().map(|(idx, item)| {
                el().h_full()
                    .grow((item.value / total).max(0.02) as f32)
                    .radius(2.0)
                    .fill(series_color(item.tone.as_deref(), idx, t))
            }));
        let legend = col()
            .w_full()
            .gap(5.0)
            .children(items.iter().enumerate().map(|(idx, item)| {
                let val = format!(
                    "{} · {:.0}%",
                    fmt_val(item.value, unit),
                    (item.value / total) * 100.0
                );
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(dot(series_color(item.tone.as_deref(), idx, t), 7.0))
                    .child(label(&item.label, META, t.prose).grow(1.0).min_w(0.0))
                    .child(label(val, TABULAR, t.secondary).shrink_by(0.0))
            }));
        out.child(bar).child(legend)
    }

    fn table(&self, columns: &[String], rows: &[Vec<String>], caption: Option<&str>) -> El {
        let t = self.theme;
        let hdr = row()
            .w_full()
            .px(10.0)
            .py(7.0)
            .gap(8.0)
            .fill(t.well)
            .children(
                columns
                    .iter()
                    .enumerate()
                    .map(|(i, c)| table_cell(&c.to_uppercase(), i, MICRO, t.muted)),
            );
        let body: Vec<El> = rows
            .iter()
            .map(|cells| {
                row()
                    .w_full()
                    .px(10.0)
                    .py(7.0)
                    .gap(8.0)
                    .children(cells.iter().enumerate().map(|(i, val)| {
                        let is_num = val
                            .trim_start_matches(['$', '-', '+', '~'])
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_digit());
                        table_cell(
                            val,
                            i,
                            if is_num { TABULAR } else { META },
                            if i == 0 { t.ink } else { t.prose },
                        )
                    }))
            })
            .collect();
        let tbl = hairline_box(Some(hdr), body, None, t);
        match caption {
            Some(c) => col()
                .w_full()
                .gap(5.0)
                .child(tbl)
                .child(label(c, META, t.muted)),
            None => tbl,
        }
    }

    fn bar_chart(
        &self,
        title: Option<&str>,
        unit: Option<&str>,
        bars: &[SeriesPoint],
        sparkline: bool,
    ) -> El {
        let t = self.theme;
        let mut out = col().w_full().gap(8.0);
        if let Some(title) = title {
            out = out.child(section_header(title, unit, t));
        }
        if sparkline && bars.len() >= 2 {
            let (min, max) = (
                bars.iter().map(|b| b.value).fold(f64::INFINITY, f64::min),
                bars.iter()
                    .map(|b| b.value)
                    .fold(f64::NEG_INFINITY, f64::max),
            );
            let span = (max - min).max(1e-6);
            let (w, h) = (320.0_f32, 46.0_f32);
            let pts: Vec<[f32; 2]> = bars
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    [
                        4.0 + (i as f32 / (bars.len() - 1) as f32) * (w - 8.0),
                        h - 6.0 - ((b.value - min) / span) as f32 * (h - 12.0),
                    ]
                })
                .collect();
            let mut area = vec![[pts[0][0], h - 2.0]];
            area.extend(pts.iter().copied());
            area.push([pts[pts.len() - 1][0], h - 2.0]);
            let last_pt = *pts.last().unwrap_or(&[w - 4.0, h * 0.5]);
            let shape = Shape::new()
                .line([0.0, h - 2.0], [w, h - 2.0], 1.0, LineCap::Butt, t.rule)
                .fill(area, t.accent.alpha(0.09))
                .stroke(pts, 1.8, t.accent)
                .rounded_rect(
                    [last_pt[0] - 3.5, last_pt[1] - 3.5, 7.0, 7.0],
                    3.5,
                    t.accent,
                )
                .view_box(w, h);
            let last = fmt_val(bars[bars.len() - 1].value, unit);
            let range = format!("{} – {}", bars[0].label, bars[bars.len() - 1].label);
            return out.child(canvas(shape).w_full().h(h)).child(
                row()
                    .w_full()
                    .items_center()
                    .child(label(range, META, t.muted).grow(1.0))
                    .child(label(format!("Latest {last}"), TABULAR, t.ink)),
            );
        }
        let peak = bars
            .iter()
            .map(|b| b.value.abs())
            .fold(0.0_f64, f64::max)
            .max(1e-6);
        out.children(bars.iter().enumerate().map(|(idx, b)| {
            let frac = (b.value.abs() / peak).clamp(0.02, 1.0) as f32;
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    label(&b.label, META, t.prose)
                        .w(88.0)
                        .shrink_by(0.0)
                        .truncate_fade(),
                )
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h(7.0)
                        .radius(3.5)
                        .fill(t.well)
                        .child(el().h_full().grow(frac).radius(3.5).fill(series_color(
                            b.tone.as_deref(),
                            idx,
                            t,
                        )))
                        .child(el().h_full().grow((1.0 - frac).max(0.0))),
                )
                .child(label(fmt_val(b.value, unit), TABULAR, t.secondary).shrink_by(0.0))
        }))
    }

    fn diff(&self, reference: Option<&str>, rows: &[DiffRow], note: Option<&str>) -> El {
        let t = self.theme;
        let hdr = reference.map(|r| {
            row()
                .w_full()
                .px(12.0)
                .py(8.0)
                .fill(t.tint_header)
                .child(label(r, META, t.accent).truncate_fade())
        });
        let items: Vec<El> = rows
            .iter()
            .map(|item| {
                row()
                    .w_full()
                    .px(12.0)
                    .py(7.0)
                    .gap(10.0)
                    .items_center()
                    .child(
                        label(&item.label, META, t.muted)
                            .w(88.0)
                            .shrink_by(0.0)
                            .truncate_fade(),
                    )
                    .child(label(&item.before, META, t.muted).truncate_fade())
                    .child(label("→", META, t.muted).shrink_by(0.0))
                    .child(
                        label(&item.after, LABEL, t.ink)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate_fade(),
                    )
            })
            .collect();
        let footer = note.map(|n| {
            col()
                .w_full()
                .px(12.0)
                .py(9.0)
                .fill(t.well)
                .child(paragraph(n, t.prose))
        });
        hairline_box(hdr, items, footer, t)
    }

    fn artifact(&mut self, title: &str, path: &str, kind_label: &str, excerpt: Option<&str>) -> El {
        let t = self.theme;
        let copy_id = self.next_key("artifact");
        let copied = self.state.copied_block.as_ref() == Some(&copy_id);
        let rel = path.to_owned();
        let mut out = boxed(t).fill(t.well).child(
            row()
                .w_full()
                .px(11.0)
                .py(8.0)
                .gap(8.0)
                .items_center()
                .child(badge(kind_label, t.secondary, t))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(label(title, LABEL, t.ink).truncate_fade())
                        .child(label(path, MICRO.mono(), t.muted).truncate_fade()),
                )
                .child(
                    inline(if copied { "Copied" } else { "Copy path" }, t)
                        .key(copy_id.clone())
                        .h(24.0)
                        .on_press(move |_: &mut State, tx: &mut Tx| {
                            let id = copy_id.clone();
                            tx.copy_then(rel.clone(), move |s: &mut State, res, _| {
                                s.copied_block = res.is_ok().then_some(id)
                            });
                        }),
                ),
        );
        if let Some(excerpt) = excerpt {
            out = out.child(hairline(t)).child(
                label(excerpt.trim_end(), META.mono().lh(18.0), t.prose)
                    .w_full()
                    .wrap_anywhere()
                    .selectable(true)
                    .px(11.0)
                    .py(8.0)
                    .fill(t.code),
            );
        }
        out
    }
}

pub fn gallery_surfaces() -> Vec<Value> {
    serde_json::from_str(
        r#"[
        {"surface_id":"weekly-usage","surface":"both","title":"Workspace telemetry","status":"done",
         "root":{"kind":"card","title":"Q4 Launch Cost & Latency","subtitle":"Model spend and p95 latency across connected tools","shader_backdrop":true,"children":[
            {"kind":"stack","direction":"horizontal","gap":"md","children":[
                {"kind":"metric","label":"TOTAL SPEND","value":"$14.82","delta":"-18% vs last wk","tone":"good"},
                {"kind":"metric","label":"APPROVALS","value":"12","delta":"2 waiting","tone":"warn"},
                {"kind":"metric","label":"CACHE HIT","value":"89.4%","delta":"+4.2%","tone":"good"}]},
            {"kind":"breakdown","title":"Spend by provider","unit":"USD","items":[
                {"label":"Opus 5.5","value":8.4},{"label":"Sonnet 5.5","value":4.2},{"label":"Local cache","value":2.22,"tone":"good"}]}]}},
        {"surface_id":"latency-and-files","surface":"chat","title":"Latency & rollout diff","status":"active",
         "root":{"kind":"stack","direction":"vertical","gap":"md","children":[
            {"kind":"bar_chart","title":"Response trend","unit":"ms","sparkline":true,"bars":[
                {"label":"Mon","value":410},{"label":"Tue","value":365},{"label":"Wed","value":390},{"label":"Thu","value":280},{"label":"Fri","value":240}]},
            {"kind":"table","columns":["Service","Status","P95","Owner"],"rows":[
                ["Gmail Drafts","Ready","142 ms","Priya Nair"],["Linear Sync","Pending","218 ms","Dana Kim"],["Calendar","Ready","96 ms","Viktor"]]},
            {"kind":"diff","reference":"GLASS-412 Pricing page for launch ->","rows":[
                {"label":"Assignee","before":"Unassigned","after":"Dana Kim"},{"label":"Due","before":"None","after":"Thu, Nov 12"},
                {"label":"Status","before":"Triage","after":"In progress"}]}]}},
        {"surface_id":"handoff-artifact","surface":"chat","title":"Workspace file","status":"done",
         "root":{"kind":"artifact","title":"Handoff config","path":"configs/northwind.toml","kind_label":"TOML",
                 "excerpt":"[handoff]\ndate = \"2026-12-11\"\nmilestones = 4"}}
    ]"#,
    )
    .expect("valid gallery fixture")
}

pub fn gallery_view(s: &State, t: Theme) -> El {
    let mut left = col().grow(1.0).min_w(0.0).gap(14.0);
    for surface in s.snapshot.surfaces.iter().take(2) {
        left = left.child(render_surface(s, surface, t));
    }
    let mut right = col().grow(1.0).min_w(0.0).gap(14.0);
    for call in &s.activities {
        right = right.child(crate::cards::activity(s, call, t));
    }
    for card in &s.snapshot.pending_approvals {
        right = right.child(crate::cards::approval(s, card, t));
    }
    if let Some(extra) = s.snapshot.surfaces.get(2) {
        right = right.child(render_surface(s, extra, t));
    }
    crate::scroll(
        col()
            .w_full()
            .max_w(1040.0)
            .px(24.0)
            .pt(20.0)
            .gap(14.0)
            .child(
                row()
                    .w_full()
                    .gap(16.0)
                    .items_start()
                    .child(left)
                    .child(right),
            ),
    )
}

fn init_gallery(s: &mut State, mode: &str) {
    chat::preview(s);
    s.page = crate::state::Page::Gallery;
    s.docs.insert(
        "settings",
        json!({"default_model": "gpt-6-luna", "appearance": {"theme": "stone", "mode": mode}}),
    );
    s.snapshot.surfaces = gallery_surfaces();
    s.snapshot.pending_approvals.push(json!({
        "approval_id": "linear-sync",
        "tool": "update_linear_issue",
        "grantable": true,
        "reference": "GLASS-412 Pricing page for launch ->",
        "review": {"reason": "Updating ticket metadata from #launch-glass triage."},
        "args": {
            "assignee": {"before": "Unassigned", "after": "Dana Kim"},
            "priority": {"before": "No priority", "after": "High"}
        }
    }));
}

pub fn gallery_preview(s: &mut State) {
    init_gallery(s, "dark");
}

pub fn gallery_light_preview(s: &mut State) {
    init_gallery(s, "light");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Page;
    use rune::Env;

    #[test]
    fn malformed_or_deep_surface_renders_read_only_fallback() {
        let mut state = State::default();
        state.session = "preview".into();
        state.page = Page::Chat;
        let deep = json!({"surface_id": "bad", "title": "Too deep", "root": {
            "kind": "stack", "children": [{"kind": "stack", "children": [{"kind": "stack", "children": [
                {"kind": "stack", "children": [{"kind": "stack", "children": [{"kind": "badge", "label": "X"}]}]}
            ]}]}]
        }});
        assert!(validate_surface(&deep).is_none());
        let traversal = json!({
            "surface_id": "badpath", "surface": "chat", "title": "Bad artifact",
            "root": {"kind": "artifact", "title": "Secrets", "path": "../.env"}
        });
        assert!(validate_surface(&traversal).is_none());
        state.snapshot.surfaces.push(traversal);
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((720.0, 510.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("surface-fallback").is_some());
    }

    #[test]
    fn gallery_and_light_scenes_render_without_error() {
        for mode_setup in [gallery_preview, gallery_light_preview] {
            let mut state = State::default();
            mode_setup(&mut state);
            let mut rt = crate::app()
                .init(move || state)
                .headless_runtime((1120.0, 780.0), Env::default());
            rt.frame(0.0);
            assert!(rt.find("surface-weekly-usage").is_some());
            assert!(rt.find("surface-latency-and-files").is_some());
        }
    }
}
