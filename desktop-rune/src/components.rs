use rune::{Color, El, LineCap, Shape, Tx, canvas, col, el, row};
use serde_json::Value;

use crate::{
    actions::{ComponentAction, dispatch},
    chat,
    schema::{
        DiffRow, EventEntry, FileEntry, LifecycleState, PhotoEntry, SeriesPoint, UiNode,
        validate_surface,
    },
    state::{State, string},
    theme::{
        CARD_HEAD, ICON_USER, KPI, LABEL, META, MICRO, ROW_TITLE, TABULAR, Theme, action, badge,
        button, card, catalog_icon, dither_backdrop, dot, hairline, icon, inline, label, paragraph,
        section_header, space,
    },
};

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
        .radius(t.radius.lg)
        .border(1.0, t.rule)
        .clip_rounded(t.radius.lg)
}

fn progress_bar(frac: f64, fill: Color, t: Theme) -> El {
    let clamped = frac.clamp(0.02, 1.0) as f32;
    row()
        .w_full()
        .h(5.0)
        .radius(2.5)
        .fill(t.fill)
        .clip_rounded(2.5)
        .child(el().h_full().grow(clamped).radius(2.5).fill(fill))
        .child(el().h_full().grow((1.0 - clamped).max(0.0)))
}

pub fn render_surface(s: &State, raw: &Value, t: Theme) -> El {
    let Some(spec) = validate_surface(raw) else {
        let title = crate::cards::source_name(string(raw, "title")).unwrap_or("Unsupported view");
        return card(t)
            .key("surface-fallback")
            .padding(10.0)
            .gap(6.0)
            .child(
                label(
                    if title.trim().is_empty() {
                        "Unsupported view"
                    } else {
                        title
                    },
                    ROW_TITLE,
                    t.ink,
                )
                .w_full()
                .min_w(0.0)
                .wrap_anywhere(),
            )
            .child(paragraph("This view isn’t supported.", t.secondary));
    };
    if let Some(surface) = crate::file_flow::surface(s, &spec, t) {
        return surface;
    }
    if let Some(preview) = crate::artifacts::preview(s, &spec, t) {
        return preview;
    }
    let status_col = t.lifecycle_color(spec.status.as_str());
    let mut ctx = RenderCtx {
        spec: &spec,
        state: s,
        surface_id: &spec.surface_id,
        theme: t,
        counter: 0,
    };
    if spec.error.is_none()
        && let UiNode::PhotoCollection { items, .. } = &spec.root
    {
        let group = ctx.next_key("photos");
        let key = crate::decisions::photo_review_key(s, &group);
        if s.flags.contains(&key) || s.flags.contains(&format!("{key}-cancelled")) {
            let defaults = items
                .iter()
                .filter(|photo| photo.selected)
                .map(|photo| photo.path.clone())
                .collect::<Vec<_>>();
            let selected = s.choices.get(&group).unwrap_or(&defaults);
            return crate::decisions::photo_handoff(s, &group, items, selected, t);
        }
        ctx.counter -= 1;
    }

    let mut header_tail = row().gap(6.0).items_center().shrink_by(0.0);
    if let Some(tid) = spec.task_id {
        header_tail = header_tail.child(label(format!("Task #{tid}"), MICRO, t.secondary));
    }
    if spec.revision > 1 {
        header_tail = header_tail.child(label(format!("v{}", spec.revision), MICRO, t.secondary));
    }
    // A completed result is the surface's resting state, not an exception
    // that needs a badge. Review / failure states retain their explicit status.
    if spec.status != LifecycleState::Completed {
        header_tail = header_tail.child(badge(spec.status.label(), status_col, t));
    }

    let extra_meta = (
        spec.summary.as_deref(),
        spec.error.as_deref(),
        spec.progress,
        spec.status,
    );

    if matches!(&spec.root, UiNode::Card { .. }) {
        return ctx
            .render_card(&spec.root, Some((&spec.title, header_tail)), extra_meta)
            .key(format!("surface-{}", spec.surface_id));
    }

    let mut shell = card(t)
        .key(format!("surface-{}", spec.surface_id))
        .padding(10.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    label(&spec.title, CARD_HEAD, t.ink)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere(),
                )
                .child(header_tail),
        );
    if let Some(summary) = spec.summary.as_deref() {
        shell = shell.child(paragraph(summary, t.secondary));
    }
    if let Some(p) = spec.progress {
        shell = shell.child(progress_bar(p, status_col, t));
    }
    if spec.error.is_some() {
        shell = shell.child(
            row()
                .w_full()
                .px(10.0)
                .py(7.0)
                .gap(8.0)
                .radius(t.radius.md)
                .fill(t.error.alpha(0.08))
                .items_center()
                .child(catalog_icon("circle-exclamation-point", t.icon.md, t.error))
                .child(
                    paragraph("This result needs review.", t.error)
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    }
    shell.child(ctx.render(&spec.root))
}

struct RenderCtx<'a> {
    spec: &'a crate::schema::SurfaceSpec,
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

    fn render_card(
        &mut self,
        node: &UiNode,
        surface_hdr: Option<(&str, El)>,
        meta: (Option<&str>, Option<&str>, Option<f64>, LifecycleState),
    ) -> El {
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
            .clip_rounded(t.radius.card);
        if *shader_backdrop {
            shell = shell.child(dither_backdrop(t));
        }
        let mut inner = col().w_full().gap(t.space.md);
        if let Some(heading) = title
            .as_deref()
            .or_else(|| surface_hdr.as_ref().map(|(h, _)| *h))
        {
            let mut hdr = row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(label(heading, CARD_HEAD, t.ink).grow(1.0).min_w(0.0));
            if let Some((_, tail)) = surface_hdr {
                hdr = hdr.child(tail);
            }
            let mut top = col().w_full().gap(4.0).child(hdr);
            if let Some(sub) = subtitle.as_deref().or(meta.0) {
                top = top.child(paragraph(sub, t.secondary));
            }
            if let Some(p) = meta.2 {
                top = top.child(progress_bar(p, t.lifecycle_color(meta.3.as_str()), t));
            }
            if meta.1.is_some() {
                top = top.child(paragraph("This result needs review.", t.error));
            }
            if tone == "accent" {
                let hdr_band = col()
                    .w_full()
                    .px(t.space.xl)
                    .py(t.space.md)
                    .fill(t.tint_header)
                    .child(top);
                return shell.child(
                    inner.child(hdr_band).child(
                        col()
                            .w_full()
                            .px(t.space.xl)
                            .pb(t.space.xl)
                            .gap(t.space.md)
                            .children(items),
                    ),
                );
            }
            inner = inner.child(top);
        }
        shell.child(inner.children(items).padding(10.0))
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
            UiNode::Card { .. } => {
                self.render_card(node, None, (None, None, None, LifecycleState::Working))
            }
            UiNode::Badge { label: txt, tone } => {
                badge(txt, t.tone_color(tone.as_deref().unwrap_or("neutral")), t)
            }
            UiNode::Metric {
                label: title,
                value,
                delta,
                tone,
            } => {
                let mut out = col()
                    .w_full()
                    .padding(t.space.md)
                    .gap(t.space.xs)
                    .radius(t.radius.lg)
                    .fill(t.well)
                    .child(
                        label(title, MICRO, t.secondary)
                            .truncate_fade()
                            .help_when_truncated(title.clone()),
                    )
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
                language,
            } => self.artifact(
                title,
                path,
                kind_label.as_deref().unwrap_or("File"),
                excerpt.as_deref(),
                language.as_deref(),
            ),
            UiNode::ChoiceList {
                title,
                selection_mode,
                allow_skip,
                submit_label,
                options,
            } => self.choice_list(
                title.as_deref(),
                selection_mode.as_deref() == Some("multiple"),
                *allow_skip,
                submit_label.as_deref(),
                options,
            ),
            UiNode::FileList { title, items } => self.file_list(title.as_deref(), items),
            UiNode::EventList { title, items } => self.event_list(title.as_deref(), items),
            UiNode::PhotoCollection {
                title,
                layout,
                items,
            } => self.photo_collection(title.as_deref(), layout.as_deref(), items),
            UiNode::StatusNotice {
                state,
                title,
                detail,
                progress,
                recoverable,
                retry_prompt,
            } => self.status_notice(
                *state,
                title,
                detail.as_deref(),
                *progress,
                *recoverable,
                retry_prompt.as_deref(),
            ),
            UiNode::Receipt {
                label: title,
                decision,
                status,
                decided_at,
                detail,
                ..
            } => {
                let key = self.next_key("receipt");
                receipt_el(
                    ReceiptView {
                        key,
                        title,
                        decision,
                        status,
                        decided_at: decided_at.as_deref(),
                        detail: detail.as_deref(),
                    },
                    self.state,
                    self.theme,
                )
            }
        }
    }

    fn breakdown(&self, title: Option<&str>, unit: Option<&str>, items: &[SeriesPoint]) -> El {
        let t = self.theme;
        let total: f64 = items.iter().map(|i| i.value).sum::<f64>().max(0.0001);
        let mut out = col().w_full().gap(t.space.sm);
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
                    "{} ({:.0}%)",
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
            .radius(t.radius.md)
            .fill(t.well)
            .children(
                columns
                    .iter()
                    .enumerate()
                    .map(|(i, c)| table_cell(&c.to_uppercase(), i, MICRO, t.secondary)),
            );
        let mut tbl = col().w_full().child(hdr);
        if rows.is_empty() {
            tbl = tbl.child(label("No entries.", META, t.secondary).px(10.0).py(10.0));
        }
        for (idx, cells) in rows.iter().enumerate() {
            if idx > 0 {
                tbl = tbl.child(hairline(t));
            }
            tbl = tbl.child(row().w_full().px(10.0).py(8.0).gap(8.0).children(
                cells.iter().enumerate().map(|(i, val)| {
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
                }),
            ));
        }
        match caption {
            Some(c) => col()
                .w_full()
                .gap(5.0)
                .child(tbl)
                .child(label(c, META, t.secondary)),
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
        let mut out = col().w_full().gap(t.space.sm);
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
                    .child(label(range, META, t.secondary).grow(1.0))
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
        let mut out = col().w_full().gap(10.0);
        if let Some(r) = reference {
            out = out.child(label(r, META, t.secondary).truncate_fade());
        }
        for item in rows {
            let after_low = item.after.trim().to_ascii_lowercase();
            let after_col = if after_low.contains("ready")
                || after_low.contains("done")
                || after_low.contains("in progress")
                || after_low.contains("approved")
                || after_low.contains("confirmed")
            {
                t.good
            } else {
                t.ink
            };
            out = out.child(
                row()
                    .w_full()
                    .gap(12.0)
                    .items_center()
                    .child(
                        label(&item.label, META, t.secondary)
                            .w(108.0)
                            .shrink_by(0.0)
                            .truncate_fade(),
                    )
                    .child(label(&item.before, LABEL, t.secondary).truncate_fade())
                    .child(label("→", META, t.muted).shrink_by(0.0))
                    .child(
                        label(&item.after, LABEL, after_col)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate_fade(),
                    ),
            );
        }
        if let Some(n) = note {
            out = out.child(paragraph(n, t.secondary));
        }
        out
    }

    fn artifact(
        &mut self,
        title: &str,
        path: &str,
        kind_label: &str,
        excerpt: Option<&str>,
        language: Option<&str>,
    ) -> El {
        let t = self.theme;
        let copy_id = self.next_key("artifact");
        let open_id = format!("{copy_id}-open");
        let reveal_id = format!("{copy_id}-reveal");
        let rel_copy = path.to_owned();
        let rel_open = path.to_owned();
        let rel_reveal = path.to_owned();
        let mut out = boxed(t).fill(t.well).child(
            row()
                .w_full()
                .px(11.0)
                .py(9.0)
                .gap(8.0)
                .items_center()
                .child(badge(kind_label, t.secondary, t))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(label(title, LABEL, t.ink).truncate_fade())
                        .child(
                            label(path, MICRO.mono(), t.secondary)
                                .truncate_fade()
                                .help_when_truncated(path.to_owned()),
                        ),
                )
                .child(
                    row()
                        .gap(4.0)
                        .shrink_by(0.0)
                        .child(
                            crate::theme::catalog_ghost_icon(
                                "Open",
                                "Open file",
                                "external-link",
                                t,
                            )
                            .key(open_id)
                            .disabled(self.state.busy)
                            .on_press(
                                move |st: &mut State, tx: &mut Tx| {
                                    dispatch(
                                        st,
                                        tx,
                                        ComponentAction::OpenWorkspaceFile {
                                            path: rel_open.clone(),
                                        },
                                    );
                                },
                            ),
                        )
                        .child(
                            crate::theme::catalog_ghost_icon(
                                "Reveal",
                                "Show in Finder",
                                "folder-open",
                                t,
                            )
                            .key(reveal_id)
                            .disabled(self.state.busy)
                            .on_press(
                                move |st: &mut State, tx: &mut Tx| {
                                    dispatch(
                                        st,
                                        tx,
                                        ComponentAction::RevealInFinder {
                                            path: rel_reveal.clone(),
                                        },
                                    );
                                },
                            ),
                        )
                        .child(
                            crate::theme::copy_icon(self.state, &copy_id, "Copy path", t)
                                .key(copy_id.clone())
                                .on_press(move |st: &mut State, tx: &mut Tx| {
                                    dispatch(
                                        st,
                                        tx,
                                        ComponentAction::CopyText {
                                            block_id: copy_id.clone(),
                                            text: rel_copy.clone(),
                                        },
                                    );
                                }),
                        ),
                ),
        );
        if let Some(excerpt) = excerpt {
            let t = t.log();
            let trimmed = excerpt.trim_end();
            let spans = language
                .map(|lang| chat::highlight(trimmed, &lang.to_ascii_lowercase(), t))
                .unwrap_or_default();
            out = out.child(hairline(t)).child(
                label(trimmed, META.mono().lh(18.0), t.prose)
                    .spans(spans)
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

    fn choice_list(
        &mut self,
        title: Option<&str>,
        multi: bool,
        allow_skip: bool,
        submit_label: Option<&str>,
        options: &[crate::schema::ChoiceOption],
    ) -> El {
        let t = self.theme;
        let group_key = self.next_key("choice");
        let defaults: Vec<String> = options
            .iter()
            .filter(|o| o.selected && !o.disabled)
            .map(|o| o.id.clone())
            .collect();
        let active_picks = self
            .state
            .choices
            .get(&group_key)
            .map(Vec::as_slice)
            .unwrap_or(&defaults);
        let skipped = self.state.flags.contains(&format!("{group_key}-skipped"));

        let mut out = col()
            .key(group_key.clone())
            .w_full()
            .max_w(if multi { 360.0 } else { 336.0 })
            .gap(t.space.sm);
        if let Some(heading) = title {
            out = out.child(label(heading, ROW_TITLE, t.ink).w_full().wrap_anywhere());
        }
        let mut rows = col().w_full().gap(4.0);
        for opt in options {
            let picked = !skipped && !opt.disabled && active_picks.contains(&opt.id);
            let g_key = group_key.clone();
            let skip_flag = format!("{group_key}-skipped");
            let val = opt.id.clone();
            let init = defaults.clone();
            let mut copy = col().grow(1.0).min_w(0.0).gap(2.0).child(label(
                &opt.label,
                LABEL,
                if opt.disabled { t.muted } else { t.ink },
            ));
            if let Some(sub) = opt.subtitle.as_deref() {
                copy = copy.child(label(sub, META, t.secondary).w_full().wrap_anywhere());
            }
            let indicator = if picked {
                catalog_icon("check", t.icon.md, t.accent)
            } else {
                el().size(16.0, 16.0).shrink_by(0.0).center().child(
                    el().size(12.0, 12.0)
                        .radius(if multi { 3.0 } else { 6.0 })
                        .border(1.0, if opt.disabled { t.rule } else { t.muted }),
                )
            };
            let mut row_el = action(&opt.label, t)
                .key(format!("{group_key}-{}", opt.id))
                .role(if multi { "checkbox" } else { "radio" })
                .a11y_selected(picked)
                .disabled(opt.disabled)
                .w_full()
                .min_h(if multi { 38.0 } else { 40.0 })
                .px(10.0)
                .py(7.0)
                .gap(10.0)
                .radius(t.radius.md)
                .fill(if picked { t.fill } else { t.well })
                .child(indicator)
                .child(copy);
            if let Some(detail) = opt.detail.as_deref() {
                row_el = row_el.child(
                    label(
                        detail,
                        META,
                        if opt.disabled { t.muted } else { t.secondary },
                    )
                    .shrink_by(0.0),
                );
            }
            row_el = row_el.on_press(move |st: &mut State, tx: &mut Tx| {
                st.flags.remove(&skip_flag);
                st.choices
                    .entry(g_key.clone())
                    .or_insert_with(|| init.clone());
                dispatch(
                    st,
                    tx,
                    ComponentAction::Select {
                        group: g_key.clone(),
                        value: val.clone(),
                        multi,
                    },
                );
            });
            rows = rows.child(row_el);
        }
        out = out.child(rows);
        if allow_skip || submit_label.is_some() {
            let mut footer = row().w_full().gap(8.0).items_center().pt(2.0);
            if allow_skip {
                let sf = format!("{group_key}-skipped");
                footer = footer.child(
                    inline(if skipped { "Skipped" } else { "Skip" }, t)
                        .key(format!("{group_key}-skip"))
                        .on_press(move |st: &mut State, tx: &mut Tx| {
                            dispatch(st, tx, ComponentAction::ToggleFlag { key: sf.clone() });
                        }),
                );
            }
            if submit_label.is_some() {
                let note_text = options
                    .iter()
                    .filter(|o| !o.disabled && active_picks.contains(&o.id))
                    .map(|o| o.label.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let enabled = !self.state.in_activity() && !note_text.is_empty() && !skipped;
                footer = footer.child(space()).child(
                    button("Add to draft", t, enabled)
                        .key(format!("{group_key}-submit"))
                        .disabled(!enabled)
                        .on_press(move |st: &mut State, tx: &mut Tx| {
                            dispatch(
                                st,
                                tx,
                                ComponentAction::AddToDraft {
                                    prompt: note_text.clone(),
                                },
                            );
                        }),
                );
            }
            out = out.child(footer);
        }
        out
    }

    fn file_list(&mut self, title: Option<&str>, items: &[FileEntry]) -> El {
        let key = self.next_key("files");
        crate::file_flow::view(self.state, self.spec, &key, title, items, self.theme)
    }

    fn event_list(&mut self, title: Option<&str>, items: &[EventEntry]) -> El {
        let t = self.theme;
        let list_key = self.next_key("events");
        let mut out = col().key(list_key).w_full().gap(t.space.sm);
        if let Some(heading) = title {
            out = out.child(label(heading, ROW_TITLE, t.ink));
        }
        if items.is_empty() {
            return out.child(
                row()
                    .w_full()
                    .px(12.0)
                    .py(10.0)
                    .radius(t.radius.md)
                    .fill(t.well)
                    .child(label(
                        "Nothing scheduled for this window.",
                        META,
                        t.secondary,
                    )),
            );
        }
        for ev in items {
            let status_color = match ev.status.as_str() {
                "free" | "confirmed" => t.good,
                "tentative" => t.warn,
                _ => t.secondary,
            };
            let status_label = match ev.status.as_str() {
                "tentative" => "Tentative",
                "free" => "Available",
                "busy" => "Busy",
                _ => "Confirmed",
            };
            let stamp = col()
                .size(44.0, 44.0)
                .shrink_by(0.0)
                .center()
                .radius(t.radius.md)
                .fill(t.card)
                .child(label(ev.date_month.to_uppercase(), MICRO, t.rose))
                .child(label(&ev.date_day, LABEL, t.ink));
            let mut meta_parts = vec![ev.time_range.clone()];
            if let Some(loc) = ev.location.as_deref() {
                meta_parts.push(loc.to_owned());
            }
            if !ev.attendees.is_empty() {
                meta_parts.push(ev.attendees.join(", "));
            }
            let mut detail = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(8.0)
                        .child(label(&ev.title, LABEL, t.ink).grow(1.0).min_w(0.0))
                        .child(badge(status_label, status_color, t)),
                )
                .child(
                    label(meta_parts.join(", "), META, t.secondary)
                        .w_full()
                        .wrap_anywhere(),
                );
            if let Some(summary) = ev.summary.as_deref() {
                detail = detail.child(label(summary, META, t.secondary).w_full().wrap_anywhere());
            }
            if !self.state.in_activity() && matches!(ev.status.as_str(), "confirmed" | "tentative")
            {
                let prompt = format!(
                    "Prepare a brief for {} ({} {}, {}).",
                    ev.title, ev.date_month, ev.date_day, ev.time_range
                );
                detail = detail.child(inline("Prep brief", t).on_press(
                    move |s: &mut State, tx: &mut Tx| {
                        dispatch(
                            s,
                            tx,
                            ComponentAction::AddToDraft {
                                prompt: prompt.clone(),
                            },
                        );
                    },
                ));
            }
            out = out.child(
                row()
                    .w_full()
                    .px(12.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(t.radius.md)
                    .fill(t.well)
                    .items_start()
                    .child(stamp)
                    .child(detail),
            );
        }
        out
    }

    fn photo_collection(
        &mut self,
        title: Option<&str>,
        layout: Option<&str>,
        items: &[PhotoEntry],
    ) -> El {
        let t = self.theme;
        let group_key = self.next_key("photos");
        let defaults: Vec<String> = items
            .iter()
            .filter(|p| p.selected)
            .map(|p| p.path.clone())
            .collect();
        let active_picks = self
            .state
            .choices
            .get(&group_key)
            .map(Vec::as_slice)
            .unwrap_or(&defaults);
        let compare = layout == Some("compare");
        let mut out = col().key(group_key.clone()).w_full().gap(t.space.sm);
        if let Some(heading) = title {
            out = out.child(section_header(
                heading,
                compare.then_some("Side-by-side compare"),
                t,
            ));
        }
        if items.is_empty() {
            return out.child(
                row()
                    .w_full()
                    .px(12.0)
                    .py(10.0)
                    .radius(t.radius.md)
                    .fill(t.well)
                    .child(label("No photos in this set.", META, t.secondary)),
            );
        }

        let tiles: Vec<El> = items
            .iter()
            .enumerate()
            .map(|(idx, photo)| {
                let picked = active_picks.contains(&photo.path);
                let g_key = group_key.clone();
                let init = defaults.clone();
                let p_val = photo.path.clone();
                let p_open = photo.path.clone();
                let p_reveal = photo.path.clone();
                let mut tile = col()
                    .key(format!("{group_key}-item-{idx}"))
                    .grow(1.0)
                    .min_w(0.0)
                    .padding(10.0)
                    .gap(8.0)
                    .radius(t.radius.lg)
                    .fill(if picked { t.fill } else { t.well })
                    .border(1.0, if picked { t.accent } else { t.rule })
                    .child(
                        row()
                            .key(format!("{group_key}-placeholder-{idx}"))
                            .w_full()
                            .h(58.0)
                            .min_w(0.0)
                            .radius(t.radius.md)
                            .clip_rounded(t.radius.md)
                            .fill(t.card)
                            .items_center()
                            .px(8.0)
                            .gap(6.0)
                            .child(catalog_icon("image", t.icon.md, t.secondary))
                            .child(
                                label(
                                    photo.metadata.as_deref().unwrap_or(&photo.path),
                                    MICRO,
                                    t.secondary,
                                )
                                .key(format!("{group_key}-metadata-{idx}"))
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate_fade()
                                .help_when_truncated(
                                    photo.metadata.as_deref().unwrap_or(&photo.path),
                                ),
                            ),
                    )
                    .child(
                        label(&photo.title, LABEL, t.ink)
                            .w_full()
                            .min_w(0.0)
                            .truncate_fade()
                            .help_when_truncated(&photo.title),
                    );
                if let Some(cap) = photo.caption.as_deref() {
                    tile = tile.child(label(cap, META, t.secondary).w_full().wrap_anywhere());
                }
                tile.child(
                    row()
                        .w_full()
                        .gap(4.0)
                        .items_center()
                        .child(
                            inline(if picked { "Selected" } else { "Select" }, t)
                                .key(format!("{group_key}-select-{idx}"))
                                .label(format!(
                                    "{} {}",
                                    if picked { "Deselect" } else { "Select" },
                                    photo.path
                                ))
                                .checked(picked)
                                .press_on_return()
                                .h(24.0)
                                .on_press(move |st: &mut State, tx: &mut Tx| {
                                    st.choices
                                        .entry(g_key.clone())
                                        .or_insert_with(|| init.clone());
                                    dispatch(
                                        st,
                                        tx,
                                        ComponentAction::Select {
                                            group: g_key.clone(),
                                            value: p_val.clone(),
                                            multi: true,
                                        },
                                    );
                                }),
                        )
                        .child(space())
                        .child(
                            crate::theme::catalog_ghost_icon(
                                format!("{group_key}-open-{idx}"),
                                format!("Open {}", photo.path),
                                "external-link",
                                t,
                            )
                            .press_on_return()
                            .disabled(self.state.busy)
                            .on_press(
                                move |st: &mut State, tx: &mut Tx| {
                                    dispatch(
                                        st,
                                        tx,
                                        ComponentAction::OpenWorkspaceFile {
                                            path: p_open.clone(),
                                        },
                                    );
                                },
                            ),
                        )
                        .child(
                            crate::theme::catalog_ghost_icon(
                                format!("{group_key}-reveal-{idx}"),
                                format!("Show {} in Finder", photo.path),
                                "folder-open",
                                t,
                            )
                            .press_on_return()
                            .disabled(self.state.busy)
                            .on_press(
                                move |st: &mut State, tx: &mut Tx| {
                                    dispatch(
                                        st,
                                        tx,
                                        ComponentAction::RevealInFinder {
                                            path: p_reveal.clone(),
                                        },
                                    );
                                },
                            ),
                        ),
                )
            })
            .collect();

        let handoff =
            crate::decisions::photo_handoff(self.state, &group_key, items, active_picks, t);
        if compare || tiles.len() == 2 {
            return out
                .child(row().w_full().gap(10.0).items_stretch().children(tiles))
                .child(handoff);
        }
        let mut tiles = tiles.into_iter().peekable();
        while tiles.peek().is_some() {
            out = out.child(
                row()
                    .w_full()
                    .gap(10.0)
                    .items_stretch()
                    .children(tiles.by_ref().take(3)),
            );
        }
        out.child(handoff)
    }

    fn status_notice(
        &mut self,
        state: LifecycleState,
        title: &str,
        detail: Option<&str>,
        progress: Option<f64>,
        recoverable: bool,
        retry_prompt: Option<&str>,
    ) -> El {
        let t = self.theme;
        let k = self.next_key("status-notice");
        let color = t.lifecycle_color(state.as_str());
        let glyph = match state {
            LifecycleState::Completed => catalog_icon("circle-check", t.icon.md, color),
            LifecycleState::Failed | LifecycleState::Interrupted => {
                catalog_icon("circle-exclamation-point", t.icon.md, color)
            }
            LifecycleState::AwaitingInput => icon(ICON_USER, color),
            LifecycleState::AwaitingApproval => catalog_icon("lock", t.icon.md, color),
            _ => catalog_icon("refresh-cw", t.icon.md, color),
        };
        let mut box_el = col()
            .key(k.clone())
            .w_full()
            .padding(12.0)
            .gap(8.0)
            .radius(t.radius.lg)
            .fill(t.well)
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(glyph)
                    .child(label(title, LABEL, t.ink).grow(1.0).min_w(0.0))
                    .child(badge(state.label(), color, t)),
            );
        if let Some(det) = detail {
            box_el = box_el.child(paragraph(det, t.secondary));
        }
        if let Some(p) = progress {
            box_el = box_el.child(progress_bar(p, color, t));
        }
        if !self.state.in_activity()
            && recoverable
            && let Some(prompt) = retry_prompt.filter(|p| !p.trim().is_empty())
        {
            let prompt_owned = prompt.to_owned();
            box_el = box_el.child(
                row().w_full().child(
                    inline("Add retry request to draft", t)
                        .key(format!("{k}-retry"))
                        .on_press(move |st: &mut State, tx: &mut Tx| {
                            dispatch(
                                st,
                                tx,
                                ComponentAction::AddToDraft {
                                    prompt: prompt_owned.clone(),
                                },
                            );
                        }),
                ),
            );
        }
        box_el
    }
}

struct ReceiptView<'a> {
    key: String,
    title: &'a str,
    decision: &'a str,
    status: &'a str,
    decided_at: Option<&'a str>,
    detail: Option<&'a str>,
}

fn receipt_status(decision: &str, status: &str) -> (&'static str, &'static str) {
    match (decision, status) {
        ("approved", "confirmed") => ("Confirmed", "shield-check"),
        ("expired", _) => ("Expired", "clock-3"),
        ("denied", _) | (_, "denied") => ("Declined", "circle-x"),
        ("approved", _) => ("Approved, unconfirmed", "clock-3"),
        _ => ("Recorded", "clock-3"),
    }
}

fn receipt_el(view: ReceiptView<'_>, s: &State, t: Theme) -> El {
    let tone = match (view.decision, view.status) {
        ("approved", "confirmed") => t.good,
        ("denied", _) | (_, "denied") => t.error,
        _ => t.warn,
    };
    let (status_text, glyph) = receipt_status(view.decision, view.status);
    let detail = view.detail.filter(|text| !text.trim().is_empty());
    let timestamp = view
        .decided_at
        .and_then(|text| chrono::DateTime::parse_from_rfc3339(text).ok());
    let flag = format!("receipt-details:{}:{}", s.session, view.key);
    let open = s.flags.contains(&flag);
    let summary = row()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .items_center()
        .child(if glyph == "shield-check" {
            crate::theme::confirmed_receipt_icon(s, &view.key, 14.0, tone, t)
        } else {
            catalog_icon(glyph, 14.0, tone)
        })
        .child(
            label(view.title, LABEL, t.ink)
                .grow(1.0)
                .min_w(0.0)
                .wrap_anywhere(),
        )
        .child(label(status_text, META, tone).shrink_by(0.0));
    let head = if detail.is_some() || timestamp.is_some() {
        action(&format!("{}, {status_text}", view.title), t)
            .key(format!("{}-details", view.key))
            .w_full()
            .min_h(28.0)
            .expanded(open)
            .items_center()
            .gap(4.0)
            .child(summary)
            .child(catalog_icon(
                if open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                11.0,
                t.secondary,
            ))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                dispatch(s, tx, ComponentAction::ToggleFlag { key: flag.clone() });
            })
    } else {
        summary.min_h(28.0)
    };
    let mut receipt = col()
        .key(view.key)
        .w_full()
        .max_w(400.0)
        .gap(4.0)
        .px(8.0)
        .py(2.0)
        .radius(t.radius.md)
        .child(head);
    if open {
        if let Some(at) = timestamp {
            receipt = receipt.child(
                label(
                    format!("Decision: {}", at.format("%b %-d, %Y, %-I:%M %p %:z")),
                    META,
                    t.secondary,
                )
                .w_full()
                .wrap_anywhere(),
            );
        }
        if let Some(detail) = detail {
            receipt = receipt.child(label(detail, META, t.secondary).w_full().wrap_anywhere());
        }
    }
    receipt
}

pub fn receipt_card(s: &State, receipt: &Value, t: Theme) -> El {
    if let Some(view) = crate::decisions::receipt(s, receipt, t) {
        return view;
    }
    let id = string(receipt, "approval_id");
    let card = receipt_el(
        ReceiptView {
            key: format!("receipt-{id}"),
            title: string(receipt, "label"),
            decision: string(receipt, "decision"),
            status: string(receipt, "status"),
            decided_at: receipt["decided_at"].as_str(),
            detail: None,
        },
        s,
        t,
    );
    let Some(tool) = crate::actions::receipt_grant(s, receipt) else {
        return card;
    };
    let tool = tool.to_owned();
    let session = s.session.clone();
    let approval_id = id.to_owned();
    card.child(
        row().w_full().pt(2.0).child(
            inline("Undo always-allow", t)
                .key(format!("receipt-{id}-undo"))
                .label(format!("Revoke always-allow for {tool}"))
                .disabled(s.busy)
                .press_on_return()
                .on_press(move |st: &mut State, tx: &mut Tx| {
                    dispatch(
                        st,
                        tx,
                        ComponentAction::RevokeGrant {
                            session: session.clone(),
                            approval_id: approval_id.clone(),
                            tool: tool.clone(),
                        },
                    );
                }),
        ),
    )
}

pub fn permission_card(s: &State, item: &Value, t: Theme) -> El {
    let capability = string(item, "capability").to_owned();
    let site = string(item, "url").to_owned();
    let cap_check = capability.clone();
    let cap_cancel = capability.clone();
    let mut actions = row().gap(8.0).items_center().child(
        button("Not now", t, false)
            .key(format!("setup-cancel-{capability}"))
            .disabled(s.busy)
            .on_press(move |st: &mut State, tx: &mut Tx| {
                dispatch(
                    st,
                    tx,
                    ComponentAction::CancelAccess {
                        capability: cap_cancel.clone(),
                    },
                );
            }),
    );
    if !site.is_empty() {
        actions = actions.child(
            button("Open sign-in", t, false)
                .key(format!("setup-open-{capability}"))
                .on_press(move |st: &mut State, tx: &mut Tx| {
                    crate::onboarding::open_link(st, tx, &site);
                }),
        );
    }
    card(t)
        .key(format!("setup-{capability}"))
        .gap(10.0)
        .padding(10.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(catalog_icon("lock", t.icon.md, t.warn))
                .child(
                    label(string(item, "label"), CARD_HEAD, t.ink)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(badge("Access needed", t.warn, t)),
        )
        .child(paragraph(
            crate::cards::source_name(string(item, "reason"))
                .unwrap_or("Connect an account to continue."),
            t.secondary,
        ))
        .child(
            actions.child(
                button("Verify connection", t, true)
                    .key(format!("setup-check-{capability}"))
                    .disabled(s.busy)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(
                            st,
                            tx,
                            ComponentAction::CheckAccess {
                                capability: cap_check.clone(),
                            },
                        );
                    }),
            ),
        )
}

/// A completed job has stopped working; only its filed outcome says what
/// it delivered. Keep earlier reports with no outcome neutral.
pub(crate) fn task_status(task: &Value, t: Theme) -> (&'static str, Color) {
    match string(task, "status") {
        "completed" => match string(task, "outcome") {
            "delivered" if task["outcome_checked"].as_bool() == Some(true) => ("Delivered", t.good),
            "delivered" => ("Reported delivered", t.secondary),
            "partly_delivered" if task["outcome_checked"].as_bool() == Some(true) => {
                ("Partly delivered", t.warn)
            }
            "partly_delivered" => ("Reported partial delivery", t.warn),
            "not_delivered" => ("Not delivered", t.warn),
            _ => ("Finished", t.secondary),
        },
        "queued" => ("Queued", t.secondary),
        "paused" => ("Paused", t.warn),
        "running" => ("Working", t.accent),
        "awaiting_approval" => ("Needs approval", t.warn),
        "awaiting_input" | "needs_you" => ("Needs input", t.warn),
        "needs_review" => ("Needs review", t.warn),
        "stopping" => ("Stopping", t.secondary),
        "failed" => ("Failed", t.error),
        "cancelled" => ("Cancelled", t.secondary),
        "interrupted" => ("Interrupted", t.warn),
        _ => ("Status unavailable", t.secondary),
    }
}

pub fn task_bar(s: &State, t: Theme) -> Option<El> {
    if s.snapshot.background_items.is_empty() && s.snapshot.tasks.is_empty() {
        return None;
    }
    let mut list = col().key("task-bar").w_full().gap(6.0);
    for item in &s.snapshot.background_items {
        let item_id = item["id"].as_i64().unwrap_or(0);
        let title = item["title"]
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or("Background task");
        let status = string(item, "status");
        let mut bar = row()
            .key(format!("bg-task-{item_id}"))
            .w_full()
            .px(10.0)
            .py(5.0)
            .gap(7.0)
            .radius(t.radius.md)
            .fill(t.well)
            .items_center()
            .child(dot(t.lifecycle_color(status), 6.0))
            .child(
                label(title, LABEL, t.ink)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate_fade(),
            )
            .child(label(Theme::lifecycle_label(status), META, t.secondary).shrink_by(0.0));
        if item_id > 0 {
            bar = bar.child(
                inline("Cancel task", t)
                    .key(format!("bg-cancel-{item_id}"))
                    .h(24.0)
                    .disabled(s.busy)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        dispatch(st, tx, ComponentAction::CancelTask { item_id });
                    }),
            );
        }
        list = list.child(bar);
    }
    for (idx, task) in s.snapshot.tasks.iter().enumerate() {
        let text = task["prompt"]
            .as_str()
            .or_else(|| task["title"].as_str())
            .filter(|v| !v.trim().is_empty())
            .unwrap_or("Queued request");
        let (status, tone) = task_status(task, t);
        let bar = if let Some(tid) = task["task_id"].as_i64().filter(|id| *id > 0) {
            action(&format!("{text}, {status}"), t)
                .key(format!("queued-task-{tid}"))
                .help(format!("{text}: {status}"))
                .press_on_return()
                .disabled(s.task_fetch.is_some_and(|(_, id)| id == tid))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::chat::open_task(s, tid, tx.by_keys())
                })
        } else {
            row().key(format!("queued-task-missing-{idx}"))
        };
        list = list.child(
            bar.w_full()
                .px(12.0)
                .py(7.0)
                .gap(10.0)
                .radius(t.radius.md)
                .fill(t.well)
                .items_center()
                .child(dot(tone, 6.0).key("task-status-mark"))
                .child(
                    label(text, META, t.ink)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate_fade(),
                )
                .child(
                    label(status, MICRO, t.secondary)
                        .key("task-status-label")
                        .shrink_by(0.0),
                ),
        );
    }
    Some(list)
}

#[cfg(test)]
mod tests {
    use super::receipt_status;
    use crate::state::Page;
    use rune::Env;
    use serde_json::json;

    #[test]
    fn task_status_uses_filed_outcome_only_for_finished_jobs() {
        for palette in ["studio", "paper", "stone"] {
            for mode in ["light", "dark"] {
                let t = crate::theme::Theme::new(&json!({"theme":palette,"mode":mode}), false);
                for (status, outcome, expected, color) in [
                    ("completed", "delivered", "Delivered", t.good),
                    ("completed", "partly_delivered", "Partly delivered", t.warn),
                    ("completed", "not_delivered", "Not delivered", t.warn),
                    ("completed", "", "Finished", t.secondary),
                    ("completed", "unrecognized", "Finished", t.secondary),
                    ("queued", "delivered", "Queued", t.secondary),
                    ("running", "not_delivered", "Working", t.accent),
                    ("paused", "not_delivered", "Paused", t.warn),
                    ("awaiting_approval", "", "Needs approval", t.warn),
                    ("needs_review", "", "Needs review", t.warn),
                    ("failed", "delivered", "Failed", t.error),
                    ("cancelled", "delivered", "Cancelled", t.secondary),
                    ("", "delivered", "Status unavailable", t.secondary),
                ] {
                    assert_eq!(
                        super::task_status(
                            &json!({"status":status,"outcome":outcome,"outcome_checked":true}),
                            t
                        ),
                        (expected, color)
                    );
                }
                for checked in [serde_json::Value::Bool(false), serde_json::Value::Null] {
                    assert_eq!(
                        super::task_status(
                            &json!({"status":"completed","outcome":"delivered","outcome_checked":checked}),
                            t
                        ),
                        ("Reported delivered", t.secondary)
                    );
                    assert_eq!(
                        super::task_status(
                            &json!({"status":"completed","outcome":"partly_delivered","outcome_checked":checked}),
                            t
                        ),
                        ("Reported partial delivery", t.warn)
                    );
                }
            }
        }
    }

    #[test]
    fn only_native_receipts_with_a_current_session_grant_offer_undo() {
        let mut state = crate::state::State::default();
        state.session = "preview".into();
        state.page = Page::Chat;
        state
            .docs
            .insert("grants", json!({"tools":["read_calendar"]}));
        state
            .receipt_grants
            .insert(("preview".into(), "a1".into()), "read_calendar".into());
        state.snapshot.transcript.push(serde_json::from_value(json!({
            "role":"assistant","text":"Done","approval_receipts":[
                {"approval_id":"a1","label":"Read calendar","decision":"approved","status":"confirmed"},
                {"approval_id":"a2","label":"Read calendar","decision":"approved","status":"confirmed"}
            ]
        })).unwrap());
        state.snapshot.surfaces.push(json!({
            "surface_id":"model","title":"Model receipt","approval_id":"a1",
            "root":{"kind":"receipt","label":"Read calendar","decision":"approved",
                    "status":"confirmed","reversible_grant_tool":"read_calendar"}
        }));
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((960.0, 800.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("model-receipt-1").is_some());
        assert!(rt.find("model-receipt-1-undo").is_none());
        assert!(rt.find("receipt-a1-undo").is_some());
        assert!(rt.find("receipt-a2-undo").is_none());
    }

    #[test]
    fn choice_and_retry_append_to_the_focused_draft_without_sending() {
        let mut state = crate::state::State::default();
        state.session = "preview".into();
        state.page = Page::Chat;
        state.draft = rune::TextEdit::new("Existing");
        state.snapshot.surfaces = vec![
            json!({"surface_id":"pick","title":"Choose","root":{
                "kind":"choice_list","selection_mode":"multiple","submit_label":"Send now",
                "options":[{"id":"x","label":"Unavailable","selected":true,"disabled":true},
                           {"id":"y","label":"Tuesday"}]}}),
            json!({"surface_id":"again","title":"Paused","root":{
                "kind":"status_notice","state":"interrupted","title":"Try again",
                "recoverable":true,"retry_prompt":"Resume export"}}),
        ];
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((960.0, 800.0), Env::default());
        rt.frame(0.0);
        rt.click("pick-choice-1-y");
        rt.frame(0.016);
        rt.click("pick-choice-1-submit");
        rt.frame(0.016);
        assert_eq!(rt.state.draft.text, "Existing\nTuesday");
        rt.click("again-status-notice-1-retry");
        rt.frame(0.016);
        assert_eq!(rt.state.draft.text, "Existing\nTuesday\nResume export");
        rt.key(rune::KeyEvent {
            key: rune::Key::Text("!".into()),
            mods: Default::default(),
        });
        rt.frame(0.016);
        assert_eq!(rt.state.draft.text, "Existing\nTuesday\nResume export!");
        assert!(!rt.state.sending && rt.state.snapshot.transcript.is_empty());
    }

    #[test]
    fn only_confirmed_approval_uses_a_check() {
        assert_eq!(receipt_status("approved", "confirmed").1, "shield-check");
        for (decision, status) in [
            ("denied", "denied"),
            ("expired", "unknown"),
            ("approved", "unknown"),
        ] {
            assert_ne!(receipt_status(decision, status).1, "shield-check");
        }
    }
    #[test]
    fn empty_components_remain_readable_with_long_unbroken_titles() {
        let mut rt = crate::app()
            .init(|| {
                let mut state = crate::state::State::default();
                state.session = "preview".into();
                state.page = Page::Chat;
                state.snapshot.surfaces = vec![
                    json!({"surface_id":"empty-table","title":"Benachrichtigungseinstellungen","surface":"chat",
                           "root":{"kind":"table","columns":["Product","Price"],"rows":[]}}),
                    json!({"surface_id":"empty-files","title":"Receipts","surface":"chat",
                           "root":{"kind":"file_list","items":[]}}),
                ];
                state
            })
            .headless_runtime((320.0, 760.0), Env::default());
        rt.frame(0.0);
        for expected in ["No entries.", "No files matching this request."] {
            assert!(rt.elements().iter().any(|element| {
                element
                    .text
                    .as_deref()
                    .is_some_and(|text| text.contains(expected))
            }));
        }
        assert!(rt.find("artifact-preview-empty-table").is_none());
        assert!(rt.find("surface-fallback").is_none());
    }

    #[test]
    fn malformed_or_deep_surface_renders_read_only_fallback() {
        let mut state = crate::state::State::default();
        state.session = "preview".into();
        state.page = Page::Chat;
        let traversal = json!({
            "surface_id": "badpath", "surface": "chat", "title": "Bad artifact",
            "root": {"kind": "artifact", "title": "Secrets", "path": "../.env"}
        });
        state.snapshot.surfaces.push(traversal);
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((720.0, 510.0), Env::default());
        rt.frame(0.0);
        assert!(rt.find("surface-fallback").is_some());
    }
}

#[cfg(test)]
#[test]
fn photo_selection_metadata_cannot_bleed_past_tile_after_returning_from_review() {
    let path = format!("Saturday/{}.jpg", "a".repeat(150));
    for size in [(720., 510.), (1120., 780.)] {
        let long = path.clone();
        let mut rt = crate::app()
            .init(move || {
                let mut s = State::default();
                crate::decisions::preview_photo_review(&mut s);
                s.snapshot.surfaces[0]["root"]["items"][0]["path"] = serde_json::json!(long);
                s.snapshot.surfaces[0]["root"]["items"][0]["title"] = serde_json::json!(
                    "Very long international research conference photo from an overnight experiment"
                );
                s
            })
            .headless_runtime(size, rune::Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.settle_all();
        rt.click("share-preview-saturday-photos-1-back");
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        let group = "saturday-photos-1";
        rt.update(|_, tx| tx.scroll_into_view(format!("{group}-item-0")));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        let [x, _, w, _] = rt.presented(&format!("{group}-placeholder-0")).unwrap().0;
        let [mx, _, mw, _] = rt.presented(&format!("{group}-metadata-0")).unwrap().0;
        assert!(
            mx >= x && mx + mw <= x + w + 0.5,
            "metadata escaped its tile: {mx}/{mw} vs {x}/{w}"
        );
        assert!(
            rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some(format!("Open {path}").as_str()))
        );
        if let Ok(dir) = std::env::var("BUD_PHOTO_PROOF_DIR") {
            rt.set_viewport(size, 2.0);
            let dims = (size.0 as u32 * 2, size.1 as u32 * 2);
            let pixels = crate::cpu_frame(&mut rt, dims).unwrap();
            rune::render::write_png(
                &std::path::Path::new(&dir).join(format!("photo-selection-worst-{}.png", size.0)),
                dims.0,
                dims.1,
                &pixels,
            )
            .unwrap();
        }
    }
}
