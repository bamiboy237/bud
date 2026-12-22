use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
    time::Duration,
};

use reqwest::{Method, Url};
use rune::{
    Color, El, ImageCache, ImageLimits, Pixels, ScrollSpec, SurfaceFit, Tx, col, el, row,
    tok::TextStyle,
};
use tokio::task::JoinHandle;

use crate::{
    actions::{ComponentAction, dispatch},
    api::Api,
    chat, review_motion,
    schema::{LifecycleState, SurfaceSpec, UiNode, safe_rel_path, validate_surface},
    state::{Page, State, string},
    theme::{
        BODY, LABEL, META, MICRO, ROW_TITLE, TITLE, Theme, action, badge, card, catalog_ghost_icon,
        catalog_icon, catalog_primary_icon, hairline, inline, label, paragraph, space,
    },
};

const PAGE_SIZE: usize = 6;
const SHORTLIST: usize = 3;
const GUIDE_TITLE: TextStyle = TextStyle::new(28.0, 500.0).tracking(-0.45).lh(34.0);
const GUIDE_BODY: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);
const PRODUCT_TITLE: TextStyle = TextStyle::new(15.5, 500.0).lh(21.0);
const PRICE: TextStyle = TextStyle::new(16.0, 500.0).lh(21.0).features("tnum");

#[derive(Default)]
pub struct Browser {
    pub saved: HashSet<String>,
    active: Option<String>,
    origin: Page,
    guides: HashMap<String, Guide>,
    images: HashMap<String, Pixels>,
    // Populated only by static screenshot scene builders, never a server response.
    fixture_images: HashMap<String, Pixels>,
    loading: Option<JoinHandle<()>>,
    collage: HashMap<String, Collage>,
}

struct Collage {
    images: HashMap<String, Pixels>,
    job: JoinHandle<()>,
}

#[derive(Default)]
struct Guide {
    revision: u32,
    category: Option<String>,
    extra: usize,
    selected: Vec<usize>,
    comparing: bool,
    replacing: Option<usize>,
    detail: Option<usize>,
    slide: usize,
}

impl Guide {
    fn toggle(&mut self, index: usize) {
        if let Some(slot) = self.selected.iter().position(|&i| i == index) {
            self.selected.remove(slot);
            self.comparing &= self.selected.len() >= 2;
        } else if let Some(slot) = self.replacing.take() {
            self.selected[slot] = index;
        } else if self.selected.len() < SHORTLIST {
            self.selected.push(index);
        }
    }

    fn back(&mut self) -> bool {
        self.detail.take().is_some()
            || self.replacing.take().is_some()
            || std::mem::take(&mut self.comparing)
    }
}

impl Browser {
    pub fn close(&mut self) {
        if let Some(key) = self.active.take()
            && let Some(g) = self.guides.get_mut(&key)
        {
            g.detail = None;
            g.replacing = None;
            g.comparing = false;
        }
        if let Some(job) = self.loading.take() {
            job.abort();
        }
        self.images.clear();
        for (_, item) in self.collage.drain() {
            item.job.abort();
        }
    }

    fn current(&mut self) -> Option<&mut Guide> {
        self.guides.get_mut(self.active.as_ref()?)
    }
}

pub fn back(s: &mut State) -> bool {
    if !is_open(s) {
        return false;
    }
    if !s.artifacts.current().is_some_and(Guide::back) {
        leave(s);
    }
    true
}

pub fn is_open(s: &State) -> bool {
    s.page == Page::Chat && s.artifacts.active.is_some()
}

fn leave(s: &mut State) {
    let origin = s.artifacts.origin;
    s.artifacts.close();
    if origin == Page::Home {
        s.navigate(origin);
    }
}

struct Table<'a> {
    columns: &'a [String],
    rows: &'a [Vec<String>],
    name: usize,
    price: Option<usize>,
    category: Option<usize>,
    url: Option<usize>,
    image: Option<usize>,
    caption: Option<&'a str>,
}

impl<'a> Table<'a> {
    fn parse(node: &'a UiNode) -> Option<Self> {
        let UiNode::Table {
            columns,
            rows,
            caption,
        } = node
        else {
            return None;
        };
        let find = |names: &[&str]| {
            columns
                .iter()
                .position(|c| names.iter().any(|n| c.trim().eq_ignore_ascii_case(n)))
        };
        let price = find(&["Price"]);
        let name = if price.is_some() {
            find(&["Product", "Item", "Name"])?
        } else {
            find(&["Content"])?;
            find(&["Slide"])?
        };
        if rows.is_empty() || rows.iter().any(|r| r[name].trim().is_empty()) {
            return None;
        }
        Some(Self {
            columns,
            rows,
            name,
            price,
            category: find(&["Category", "Style"]),
            url: find(&["URL", "Link"]),
            image: find(&["Image", "Thumbnail"]),
            caption: caption.as_deref(),
        })
    }

    fn name(&self, i: usize) -> &str {
        &self.rows[i][self.name]
    }

    fn field(&self, i: usize, column: Option<usize>) -> &str {
        column.map_or("", |c| self.rows[i][c].trim())
    }

    fn image(&self, i: usize) -> &str {
        self.field(i, self.image)
    }

    fn column(&self, names: &[&str]) -> Option<usize> {
        self.columns.iter().position(|column| {
            names
                .iter()
                .any(|name| column.trim().eq_ignore_ascii_case(name))
        })
    }

    fn categories(&self) -> Vec<Option<&str>> {
        let mut values = vec![None];
        for i in 0..self.rows.len() {
            let category = self.field(i, self.category);
            if !category.is_empty() && !values.contains(&Some(category)) {
                values.push(Some(category));
            }
        }
        values
    }

    fn representatives(&self) -> Vec<usize> {
        let mut indices = Vec::new();
        let mut categories = HashSet::new();
        for i in 0..self.rows.len() {
            if categories.insert(self.field(i, self.category)) {
                indices.push(i);
            }
            if indices.len() == SHORTLIST {
                return indices;
            }
        }
        for i in 0..self.rows.len() {
            if !indices.contains(&i) {
                indices.push(i);
            }
            if indices.len() == SHORTLIST {
                break;
            }
        }
        indices
    }

    fn comparable_attributes(&self) -> impl Iterator<Item = usize> + '_ {
        let excluded = [
            self.category,
            self.column(&["Pick", "Recommendation"]),
            self.column(&["Description"]),
            self.column(&["Retailer", "Store"]),
            self.column(&["Detail"]),
            self.column(&["Detail image"]),
            self.column(&["Alternate image"]),
        ];
        self.attributes()
            .filter(move |c| !excluded.contains(&Some(*c)))
    }

    fn attributes(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.columns.len())
            .filter(|&c| c != self.name && ![self.image, self.url, self.price].contains(&Some(c)))
    }

    fn bookmark(&self, session: &str, id: &str, i: usize) -> String {
        let mut key = DefaultHasher::new();
        (
            session,
            id,
            self.name(i),
            self.field(i, self.url),
            self.field(i, self.category),
        )
            .hash(&mut key);
        format!("{:016x}", key.finish())
    }
}

fn image_path(path: &str) -> bool {
    safe_rel_path(path)
        && path.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(ext.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png")
        })
}

async fn thumbnail(api: &Api, path: &str) -> Option<Pixels> {
    let mut response = api
        .request(Method::GET, "workspace/file")
        .query(&[("path", path)])
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 4 * 1024 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") && !bytes.starts_with(b"\xff\xd8\xff") {
        return None;
    }
    tokio::task::spawn_blocking(move || {
        let limits = ImageLimits::new()
            .with_max_source_side(4096)
            .with_max_source_pixels(8_000_000)
            .with_max_source_alloc(48 * 1024 * 1024)
            .with_first_frame_only(true);
        let cache = ImageCache::new(Arc::new(|| {}));
        let image = cache.load_scaled_with_limits(bytes, 480.0, 1.0, limits);
        image.wait().ok()?;
        Some(image.pixels().clone())
    })
    .await
    .ok()?
}

fn open(s: &mut State, id: &str, revision: u32, paths: &[String]) {
    let origin = s.page;
    let collage = s
        .artifacts
        .collage
        .remove(&format!("{}:{id}:{revision}", s.session));
    s.navigate(Page::Chat);
    if let Some(collage) = collage {
        collage.job.abort();
        s.artifacts.images = collage.images;
    }
    s.artifacts.origin = origin;
    let key = format!("{}:{id}", s.session);
    let g = s.artifacts.guides.entry(key.clone()).or_default();
    if g.revision != revision {
        *g = Guide {
            revision,
            ..Guide::default()
        };
    }
    s.artifacts.active = Some(key.clone());
    let (Some(api), Some(handle)) = (s.api.clone(), s.handle.clone()) else {
        return;
    };
    let mut seen = HashSet::new();
    let paths: Vec<_> = paths
        .iter()
        .filter(|p| {
            image_path(p) && !s.artifacts.images.contains_key(p.as_str()) && seen.insert(p.as_str())
        })
        .take(24)
        .cloned()
        .collect();
    if paths.is_empty() {
        return;
    }
    s.artifacts.loading = Some(tokio::spawn(async move {
        for path in paths {
            if let Some(image) = thumbnail(&api, &path).await {
                let target = key.clone();
                handle.update(move |s, _| {
                    if s.artifacts.active.as_ref() == Some(&target)
                        && s.artifacts
                            .current()
                            .is_some_and(|g| g.revision == revision)
                    {
                        s.artifacts.images.insert(path, image);
                    }
                });
            }
        }
    }));
}

fn load_collage(s: &mut State, key: &str, paths: &[String]) {
    let (Some(api), Some(handle)) = (s.api.clone(), s.handle.clone()) else {
        return;
    };
    if s.artifacts.collage.len() >= 4 || s.artifacts.collage.contains_key(key) {
        return;
    }
    let paths: Vec<_> = paths.iter().filter(|p| image_path(p)).cloned().collect();
    if paths.is_empty() {
        return;
    }
    let target = key.to_owned();
    let job = tokio::spawn(async move {
        for path in paths {
            if let Some(image) = thumbnail(&api, &path).await {
                let target = target.clone();
                handle.update(move |s, _| {
                    if let Some(collage) = s.artifacts.collage.get_mut(&target) {
                        collage.images.insert(path, image);
                    }
                });
            }
        }
    });
    s.artifacts.collage.insert(
        key.to_owned(),
        Collage {
            images: HashMap::new(),
            job,
        },
    );
}

fn product_url(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.domain().is_some_and(|host| {
            host.contains('.') && !host.ends_with(".localhost") && !host.ends_with(".local")
        })
        && url.port().is_none()
        && !raw.contains(['\\', '\n', '\r', '\t']))
    .then_some(url)
}

fn product_link(raw: &str, icon_for: Option<usize>, t: Theme) -> Option<El> {
    let url = product_url(raw)?;
    let title = format!("View product at {}", url.domain()?);
    let control = if let Some(i) = icon_for {
        catalog_ghost_icon(format!("product-link-{i}"), &title, "external-link", t).radius(14.0)
    } else {
        catalog_primary_icon("product-link", &title, "external-link", t)
            .h(36.0)
            .radius(9.0)
    };
    Some(
        control
            .help(format!("{title}: {url}"))
            .press_on_return()
            .on_press(move |s: &mut State, tx: &mut Tx| {
                let result = tx.open_url_redacted_then(url.as_str(), |s: &mut State, result, _| {
                    if result.is_err() {
                        s.error = Some("Couldn’t open this product link.".into());
                    }
                });
                if result.is_err() {
                    s.error = Some("Couldn’t open this product link.".into());
                }
            }),
    )
}

fn file_actions(s: &State, path: &str, t: Theme) -> El {
    let open = path.to_owned();
    let reveal = path.to_owned();
    let copy = path.to_owned();
    let block_id = format!("artifact-path-{path}");
    row()
        .w_full()
        .flex_wrap()
        .gap(6.0)
        .child(
            catalog_primary_icon("Open", "Open file", "external-link", t)
                .press_on_return()
                .disabled(s.busy)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    dispatch(
                        s,
                        tx,
                        ComponentAction::OpenWorkspaceFile { path: open.clone() },
                    )
                }),
        )
        .child(
            catalog_ghost_icon("Reveal", "Show in Finder", "folder-open", t)
                .press_on_return()
                .disabled(s.busy)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    dispatch(
                        s,
                        tx,
                        ComponentAction::RevealInFinder {
                            path: reveal.clone(),
                        },
                    )
                }),
        )
        .child(
            crate::theme::copy_icon(s, &block_id, "Copy path", t).on_press(
                move |s: &mut State, tx: &mut Tx| {
                    dispatch(
                        s,
                        tx,
                        ComponentAction::CopyText {
                            block_id: block_id.clone(),
                            text: copy.clone(),
                        },
                    )
                },
            ),
        )
}

pub fn preview(s: &State, spec: &SurfaceSpec, t: Theme) -> Option<El> {
    if !s.snapshot.surfaces.iter().any(|raw| {
        string(raw, "surface_id") == spec.surface_id
            && string(raw, "title") == spec.title
            && raw["revision"].as_u64().unwrap_or(1) == u64::from(spec.revision)
    }) || spec.error.is_some()
        || spec.approval_id.is_some()
        || spec.progress.is_some_and(|p| p < 1.0)
    {
        return None;
    }
    if spec.status == LifecycleState::Completed
        && let Some(table) = Table::parse(&spec.root)
        && table.price.is_some()
    {
        return Some(shopping_preview(s, spec, &table, t));
    }
    let mut body = col().min_w(0.0).grow(1.0).gap(4.0);
    let mut heading = row().w_full().gap(6.0).items_center().child(
        label(&spec.title, ROW_TITLE, t.ink)
            .min_w(0.0)
            .grow(1.0)
            .wrap_anywhere()
            .max_lines(2)
            .help_when_truncated(spec.title.clone()),
    );
    if spec.status != LifecycleState::Completed {
        heading = heading.child(badge(
            spec.status.label(),
            t.lifecycle_color(spec.status.as_str()),
            t,
        ));
    }
    body = body.child(heading);
    let mut out = card(t)
        .key(format!("surface-{}", spec.surface_id))
        .padding(10.0)
        .gap(6.0)
        .max_w(400.0);
    let mut paths = Vec::new();
    if let UiNode::Artifact {
        title,
        path,
        excerpt,
        kind_label,
        ..
    } = &spec.root
    {
        if title != &spec.title {
            body = body.child(
                label(title, LABEL, t.ink)
                    .wrap_anywhere()
                    .max_lines(2)
                    .help_when_truncated(title.clone()),
            );
        }
        if let Some(text) = excerpt {
            body = body.child(label(text, META, t.secondary).wrap_anywhere().max_lines(3));
        }
        body = body.child(
            label(
                format!("{}: {path}", kind_label.as_deref().unwrap_or("File")),
                META,
                t.secondary,
            )
            .wrap_anywhere()
            .max_lines(2)
            .help_when_truncated(path.clone()),
        );
        paths.push(path.clone());
    } else {
        let table = Table::parse(&spec.root)?;
        let kind = if table.price.is_some() {
            "options"
        } else {
            "slides"
        };
        body = body.child(label(
            format!("{} {kind}", table.rows.len()),
            META,
            t.secondary,
        ));
        let mut samples = row().w_full().gap(6.0);
        for i in 0..table.rows.len().min(3) {
            let mut tile = col()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .radius(8.0)
                .padding(6.0)
                .gap(4.0)
                .fill(t.fill)
                .child(
                    label(table.name(i), LABEL, t.ink)
                        .wrap_anywhere()
                        .max_lines(2),
                );
            if let Some(price) = table.price {
                tile = tile.child(label(&table.rows[i][price], META, t.secondary).truncate_fade());
            }
            samples = samples.child(tile);
        }
        body = body.child(samples);
        paths.extend((0..table.rows.len()).map(|i| table.image(i).to_owned()));
    }
    if let UiNode::Artifact { path, .. } = &spec.root
        && let Some(pixels) = product_pixels(s, path)
    {
        out = out.child(
            el().w_full()
                .aspect_ratio(16.0 / 9.0)
                .radius(t.radius.sm)
                .clip_rounded(t.radius.sm)
                .pixels_fit(pixels, SurfaceFit::Fill),
        );
    }
    let id = spec.surface_id.clone();
    let revision = spec.revision;
    out = out.child(
        action(&format!("View {}", spec.title), t)
            .key(format!("artifact-preview-{id}"))
            .help(format!("View {}", spec.title))
            .w_full()
            .gap(8.0)
            .child(catalog_icon("file-text", t.icon.md, t.secondary))
            .child(body)
            .child(catalog_icon("maximize-2", t.icon.md, t.accent))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if t.reduced_motion {
                    tx.instant();
                } else {
                    tx.animated();
                }
                open(s, &id, revision, &paths);
            }),
    );
    if let Some(summary) = &spec.summary {
        out = out.child(paragraph(summary, t.secondary));
    }
    if let UiNode::Artifact { path, .. } = &spec.root {
        out = out.child(file_actions(s, path, t));
    }
    Some(out)
}

fn shopping_preview(s: &State, spec: &SurfaceSpec, table: &Table, t: Theme) -> El {
    let id = spec.surface_id.clone();
    let revision = spec.revision;
    let key = format!("{}:{id}:{revision}", s.session);
    let media: Vec<_> = table
        .representatives()
        .iter()
        .map(|&i| table.image(i))
        .filter(|path| image_path(path))
        .map(str::to_owned)
        .collect();
    let paths = (0..table.rows.len())
        .flat_map(|i| {
            [
                table.image(i),
                table.field(i, table.column(&["Detail image"])),
                table.field(i, table.column(&["Alternate image"])),
            ]
        })
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut preview = col().w_full();
    let show_file_icon = media.is_empty();
    if let Some(lead) = media.first() {
        let tile = |path: &str| {
            let pixels = s
                .artifacts
                .collage
                .get(&key)
                .and_then(|item| item.images.get(path))
                .or_else(|| {
                    if s.api.is_none() {
                        s.artifacts.fixture_images.get(path)
                    } else {
                        None
                    }
                });
            photo(pixels, t)
                .h(0.0)
                .grow(1.0)
                .aspect_ratio(0.0)
                .radius(0.0)
                .clip_rounded(0.0)
        };
        let mut band = row()
            .key(format!("artifact-mosaic-{key}"))
            .w_full()
            .h(146.0)
            .gap(2.0)
            .child(col().w(0.0).min_w(0.0).grow(1.35).child(tile(lead)));
        if media.len() > 1 {
            band = band.child(
                col()
                    .w(0.0)
                    .min_w(0.0)
                    .grow(1.0)
                    .gap(2.0)
                    .children(media[1..].iter().map(|path| tile(path))),
            );
        }
        preview = preview.child(band.on_mount(move |s: &mut State, tx: &mut Tx| {
            load_collage(s, &key, &media);
            tx.live_only();
        }));
    }
    let mut caption = row().w_full().px(10.0).py(8.0).items_center().gap(8.0);
    if show_file_icon {
        caption = caption.child(catalog_icon("file-text", t.icon.md, t.secondary));
    }
    preview = preview.child(
        caption
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(label(&spec.title, ROW_TITLE, t.ink).wrap_anywhere())
                    .child(label(
                        format!(
                            "{} option{}",
                            table.rows.len(),
                            if table.rows.len() == 1 { "" } else { "s" }
                        ),
                        META,
                        t.secondary,
                    )),
            )
            .child(catalog_icon("maximize-2", t.icon.md, t.secondary)),
    );
    card(t)
        .key(format!("surface-{id}"))
        .max_w(400.0)
        .clip_rounded(t.radius.card)
        .child(
            action(&format!("View {}", spec.title), t)
                .key(format!("artifact-preview-{id}"))
                .w_full()
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if t.reduced_motion {
                        tx.instant();
                    } else {
                        tx.animated();
                    }
                    open(s, &id, revision, &paths);
                })
                .child(preview),
        )
}

fn follow_up(s: &State, subject: &str, t: Theme) -> El {
    if s.in_activity() {
        return rune::el().key("activity-follow-up-space");
    }
    let prompt = format!("About {subject}: ");
    inline("Ask Bud", t)
        .key("artifact-ask")
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.artifacts.close();
            dispatch(
                s,
                tx,
                ComponentAction::AddToDraft {
                    prompt: prompt.clone(),
                },
            );
        })
}

fn change(f: impl Fn(&mut Guide) + 'static) -> impl Fn(&mut State) {
    move |s| {
        if let Some(g) = s.artifacts.current() {
            f(g)
        }
    }
}

fn detail_button(table: &Table, i: usize, t: Theme) -> El {
    review_motion::interaction(action(table.name(i), t), t)
        .key(format!("product-{i}"))
        .fill(Color::TRANSPARENT)
        .hover_fill(Color::TRANSPARENT)
        .w_full()
        .on_press(change(move |g| g.detail = Some(i)))
}

fn save_button(s: &State, table: &Table, i: usize, t: Theme) -> El {
    let key = table.bookmark(
        &s.session,
        s.artifacts.active.as_deref().unwrap_or_default(),
        i,
    );
    let saved = s.artifacts.saved.contains(&key);
    let title = if saved { "Unsave" } else { "Save" };
    catalog_ghost_icon(
        format!("save-{i}"),
        format!("{title} {}", table.name(i)),
        if saved { "bookmark-check" } else { "bookmark" },
        t,
    )
    .radius(14.0)
    .a11y_selected(saved)
    .press_on_return()
    .on_press(move |s: &mut State| {
        if saved {
            s.artifacts.saved.remove(&key);
        } else {
            s.artifacts.saved.insert(key.clone());
        }
        if !s.try_save_ui_state() {
            if saved {
                s.artifacts.saved.insert(key.clone());
            } else {
                s.artifacts.saved.remove(&key);
            }
            s.error = Some("Couldn’t save your bookmarks. Try again.".into());
        }
    })
}

fn toggle_button(g: &Guide, table: &Table, i: usize, t: Theme) -> El {
    let selected = g.selected.contains(&i);
    let replacing = g.replacing.is_some();
    let title = match (selected, replacing) {
        (true, _) => "Selected",
        (false, true) => "Use instead",
        _ => "Compare",
    };
    let mut control = catalog_ghost_icon(
        format!("select-{i}"),
        format!("{title} {}", table.name(i)),
        if selected { "check" } else { "columns-2" },
        t,
    )
    .radius(14.0)
    .a11y_selected(selected)
    .press_on_return()
    .disabled(if replacing {
        selected
    } else {
        !selected && g.selected.len() >= SHORTLIST
    })
    .on_press(change(move |g| g.toggle(i)));
    if selected {
        control = control.fill(t.selected);
    }
    control
}

fn picture(s: &State, path: &str, height: f32) -> Option<El> {
    Some(
        el().w_full()
            .h(height)
            .radius(10.0)
            .pixels_fit(s.artifacts.images.get(path)?, SurfaceFit::Fit),
    )
}

fn photo(pixels: Option<&Pixels>, t: Theme) -> El {
    let base = el()
        .w_full()
        .aspect_ratio(16.0 / 10.0)
        .center()
        .radius(t.radius.md)
        .clip_rounded(t.radius.md)
        .fill(t.well);
    if let Some(pixels) = pixels {
        base.pixels_fit(pixels, SurfaceFit::Fill)
    } else {
        base.child(catalog_icon("image", t.icon.md, t.muted))
    }
}

fn product_pixels<'a>(s: &'a State, path: &str) -> Option<&'a Pixels> {
    s.artifacts.images.get(path).or_else(|| {
        if s.api.is_none() {
            s.artifacts.fixture_images.get(path)
        } else {
            None
        }
    })
}

fn product_photo(s: &State, table: &Table, i: usize, t: Theme) -> Option<El> {
    let path = table.image(i);
    image_path(path).then(|| {
        photo(product_pixels(s, path), t)
            .key(format!("product-image-{i}"))
            .max_h(132.0)
    })
}

fn filter_tabs(g: &Guide, table: &Table, t: Theme) -> El {
    let mut tabs = row().gap(4.0).items_center();
    let comparison = g.comparing && g.replacing.is_none() && g.detail.is_none();
    let segment = |title: &str, selected| {
        action(title, t)
            .h(28.0)
            .max_w(166.0)
            .min_w(0.0)
            .shrink_by(0.0)
            .help(title)
            .press_on_return()
            .px(10.0)
            .radius(t.radius.sm)
            .a11y_selected(selected)
            .center()
            .fill(if selected { t.card } else { Color::TRANSPARENT })
            .child(label(title, LABEL, if selected { t.ink } else { t.secondary }).truncate_fade())
    };
    let categories = table.categories();
    let reveal_category = (!comparison)
        .then(|| {
            categories
                .iter()
                .position(|category| g.category.as_deref() == *category)
        })
        .flatten();
    for (n, category) in categories.into_iter().enumerate() {
        let active = !comparison && g.category.as_deref() == category;
        let value = category.map(str::to_owned);
        let key = format!("category-{n}");
        tabs = tabs.child(
            segment(category.unwrap_or("All"), active)
                .key(key.clone())
                .on_focus_change(move |_: &mut State, focused, tx| {
                    if focused {
                        tx.scroll_into_view(key.clone());
                    }
                })
                .on_press(change(move |g| {
                    g.category = value.clone();
                    g.extra = 0;
                    g.comparing = false;
                    g.detail = None;
                })),
        );
    }
    let mut out = row()
        .key("artifact-filters")
        .w_full()
        .min_w(0.0)
        .h(34.0)
        .items_center()
        .gap(4.0)
        .padding(3.0)
        .radius(t.radius.md)
        .fill(t.well)
        .child(
            row()
                .key("artifact-category-scroll")
                .grow(1.0)
                .min_w(0.0)
                .h(28.0)
                .scroll_x()
                .scroll_x_wheel(true)
                .scroll_edge_fade(8.0)
                .on_mount(move |_: &mut State, tx| {
                    if let Some(index) = reveal_category {
                        tx.scroll_into_view(format!("category-{index}"));
                    }
                })
                .child(tabs),
        );
    // Comparison stays available even when the category list overflows.
    if table.rows.len() > 1 && g.replacing.is_none() {
        let fallback = table.representatives();
        out = out.child(
            segment("Compare", comparison)
                .key("compare-products")
                .on_press(change(move |g| {
                    if g.selected.len() < 2 {
                        g.selected = fallback.clone();
                    }
                    g.detail = None;
                    g.comparing = true;
                })),
        );
    }
    out
}

fn product_heading(table: &Table, i: usize, t: Theme) -> El {
    row()
        .w_full()
        .gap(8.0)
        .justify_between()
        .child(
            label(table.name(i), PRODUCT_TITLE, t.ink)
                .key(format!("product-heading-{i}"))
                .help_when_truncated(table.name(i))
                .max_lines(2)
                .grow(1.0)
                .w(0.0)
                .min_w(0.0)
                .wrap_anywhere(),
        )
        .child(
            label(
                table.field(i, table.price),
                PRODUCT_TITLE.features("tnum"),
                t.ink,
            )
            .max_w(150.0)
            .min_w(0.0)
            .wrap_anywhere()
            .max_lines(2)
            .help_when_truncated(table.field(i, table.price)),
        )
}

fn grid(s: &State, g: &Guide, table: &Table, t: Theme) -> El {
    let mut grid = col().w_full().gap(16.0);
    let mut tiles = Vec::new();
    let indices: Vec<_> = (0..table.rows.len())
        .filter(|&i| {
            g.category
                .as_deref()
                .is_none_or(|category| table.field(i, table.category) == category)
        })
        .collect();
    let visible = PAGE_SIZE + g.extra;
    let pick = table.column(&["Pick", "Recommendation"]);
    for (at, &i) in indices.iter().take(visible).enumerate() {
        let lane_start = (at / 3) * 3;
        let lane_end = (lane_start + 3).min(indices.len()).min(visible);
        let lane = &indices[lane_start..lane_end];
        let mut info = col().w_full().gap(4.0);
        let recommendation = table.field(i, pick);
        if lane.iter().any(|&j| !table.field(j, pick).is_empty()) {
            info = info.child(if recommendation.is_empty() {
                el().key(format!("recommendation-gap-{i}"))
                    .w_full()
                    .h(16.0)
                    .a11y_hidden()
            } else {
                label(recommendation, MICRO, t.primary)
                    .key(format!("recommendation-{i}"))
                    .h(16.0)
                    .truncate_fade()
                    .help_when_truncated(recommendation)
            });
        }
        info = info.child(product_heading(table, i, t));
        let details = if table
            .column(&["Description", "Retailer", "Store"])
            .is_some()
        {
            [
                table.column(&["Description"]),
                table.column(&["Retailer", "Store"]),
            ]
        } else {
            let mut attributes = table.comparable_attributes();
            [attributes.next(), attributes.next()]
        };
        for (idx, field) in details.into_iter().enumerate() {
            let text = table.field(i, field);
            if !text.is_empty() {
                let size = if idx == 0 {
                    TextStyle::new(13.5, 400.0).lh(19.0)
                } else {
                    META
                };
                info = info.child(label(text, size, t.secondary).wrap_anywhere().max_lines(3));
            }
        }
        let mut controls = row().w_full().flex_wrap().items_center().gap(4.0);
        if g.replacing.is_none() {
            controls = controls.child(save_button(s, table, i, t));
            if let Some(link) = product_link(table.field(i, table.url), Some(i), t) {
                controls = controls.child(link);
            }
        }
        if table.rows.len() > 1 {
            controls = controls.child(toggle_button(g, table, i, t));
        }
        tiles.push(
            col()
                .w(0.0)
                .min_w(0.0)
                .grow(1.0)
                .gap(4.0)
                .child(
                    detail_button(table, i, t).child(
                        col()
                            .w_full()
                            .gap(6.0)
                            .children(if lane.iter().any(|&j| image_path(table.image(j))) {
                                Some(
                                    photo(product_pixels(s, table.image(i)), t)
                                        .key(format!("product-photo-{i}"))
                                        .max_h(132.0),
                                )
                            } else {
                                None
                            })
                            .child(info),
                    ),
                )
                .child(space())
                .child(controls.key(format!("product-controls-{i}"))),
        );
    }
    let mut tiles = tiles.into_iter().peekable();
    while tiles.peek().is_some() {
        let mut lane = row().w_full().gap(12.0).items_stretch();
        let mut count = 0;
        for tile in tiles.by_ref().take(3) {
            lane = lane.child(tile);
            count += 1;
        }
        for _ in count..3 {
            lane = lane.child(col().w(0.0).grow(1.0));
        }
        grid = grid.child(lane);
    }
    let mut out = col().w_full().gap(14.0);
    if let Some(slot) = g.replacing {
        let i = g.selected[slot];
        out = out.child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    label(format!("Replace {}", table.name(i)), LABEL, t.ink)
                        .grow(1.0)
                        .wrap_anywhere(),
                )
                .child(
                    catalog_ghost_icon(
                        format!("remove-{i}"),
                        format!("Remove {}", table.name(i)),
                        "x",
                        t,
                    )
                    .on_press(change(move |g| {
                        g.replacing = None;
                        g.toggle(i);
                    })),
                )
                .child(inline("Cancel", t).on_press(change(|g| g.replacing = None))),
        );
    }
    out = out.child(grid);
    if indices.len() > visible {
        out = out.child(
            row().w_full().justify_center().child(
                inline(
                    &format!("Show {} more", (indices.len() - visible).min(PAGE_SIZE)),
                    t,
                )
                .key("show-more")
                .h(30.0)
                .px(10.0)
                .radius(t.radius.sm)
                .fill(t.well)
                .on_press(change(|g| g.extra += PAGE_SIZE)),
            ),
        );
    }
    out
}

fn comparison(s: &State, g: &Guide, table: &Table, available: f32, t: Theme) -> El {
    let lanes = || row().w_full().gap(12.0).items_start();
    let lane = || col().w(0.0).min_w(0.0).grow(1.0);
    let label_lane = || el().w(126.0).min_w(94.0).shrink();
    let mut heads = lanes().items_start().pb(12.0).child(label_lane());
    let has_images = g.selected.iter().any(|&i| image_path(table.image(i)));
    for (slot, &i) in g.selected.iter().enumerate() {
        let can_replace = g.selected.len() < table.rows.len();
        let control = catalog_ghost_icon(
            if can_replace {
                format!("replace-{i}")
            } else {
                format!("remove-{i}")
            },
            if can_replace {
                format!("Remove or replace {}", table.name(i))
            } else {
                format!("Remove {}", table.name(i))
            },
            "x",
            t,
        )
        .on_press(change(move |g| {
            if can_replace {
                g.category = None;
                g.extra = 0;
                g.replacing = Some(slot);
            } else {
                g.toggle(i);
            }
        }));
        let item = col()
            .w_full()
            .gap(4.0)
            .children(has_images.then(|| {
                photo(product_pixels(s, table.image(i)), t)
                    .key(format!("comparison-image-{i}"))
                    .max_h(132.0)
            }))
            .child(
                label(table.name(i), ROW_TITLE, t.ink)
                    .key(format!("comparison-title-{i}"))
                    .h(38.0)
                    .wrap_anywhere()
                    .max_lines(2)
                    .help_when_truncated(table.name(i)),
            )
            .child(
                label(table.field(i, table.price), PRICE, t.ink)
                    .key(format!("comparison-price-{i}"))
                    .wrap_anywhere()
                    .selectable(true),
            );
        heads = heads.child(
            lane().child(
                row()
                    .w_full()
                    .items_start()
                    .gap(3.0)
                    .child(detail_button(table, i, t).grow(1.0).min_w(0.0).child(item))
                    .child(control),
            ),
        );
    }
    // Rune's horizontal viewport proposes natural width. Explicitly fit the content to
    // the workspace at normal sizes so long values wrap instead of hiding the last column.
    let content_width = available.max(118.0 + (g.selected.len() as f32) * 140.0);
    let mut out = col().w(content_width).child(heads);
    for c in table.comparable_attributes() {
        if g.selected
            .iter()
            .all(|&i| table.field(i, Some(c)).is_empty())
        {
            continue;
        }
        out = out.child(
            lanes()
                .py(6.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], t.rule)
                .child(
                    label_lane()
                        .child(label(&table.columns[c], LABEL, t.secondary).wrap_anywhere()),
                )
                .children(g.selected.iter().map(|&i| {
                    lane().child(
                        paragraph(table.field(i, Some(c)), t.ink)
                            .wrap_anywhere()
                            .selectable(true),
                    )
                })),
        );
    }
    if let Some(caption) = table.caption {
        out = out.child(
            col().w_full().max_w(720.0).mt(10.0).child(
                label(caption, GUIDE_BODY, t.ink)
                    .wrap_anywhere()
                    .selectable(true),
            ),
        );
    }
    row()
        .key("artifact-comparison-scroll")
        .w_full()
        .min_w(0.0)
        .scroll_x()
        .scroll_edge_fade(8.0)
        .child(out)
}

fn product_detail(s: &State, g: &Guide, table: &Table, i: usize, t: Theme) -> El {
    let retailer = table.field(i, table.column(&["Retailer", "Store"]));
    let mut price = row()
        .w_full()
        .flex_wrap()
        .gap(7.0)
        .items_center()
        .child(label(table.field(i, table.price), PRICE, t.ink).wrap_anywhere());
    if !retailer.is_empty() {
        price = price.child(
            label(retailer, META, t.secondary)
                .min_w(0.0)
                .wrap_anywhere(),
        );
    }
    let info = col().w(300.0).min_w(0.0).grow(1.0).gap(8.0).child(
        row()
            .w_full()
            .gap(8.0)
            .items_start()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(
                        label(table.name(i), TextStyle::new(22.0, 500.0).lh(28.0), t.ink)
                            .wrap_anywhere(),
                    )
                    .child(price),
            )
            .child(
                catalog_ghost_icon("artifact-back", "Close detail", "x", t)
                    .radius(14.0)
                    .press_on_return()
                    .on_press(change(|g| {
                        g.detail = None;
                    })),
            ),
    );
    let mut description = col().w_full().gap(8.0);
    let short = table.field(i, table.column(&["Description"]));
    let long = table.field(i, table.column(&["Detail"]));
    if !short.is_empty() && (long.is_empty() || !long.starts_with(short)) {
        description = description.child(paragraph(short, t.secondary).selectable(true));
    }
    if !long.is_empty() {
        description = description.child(paragraph(long, t.secondary).selectable(true));
    }
    for c in table.comparable_attributes() {
        let value = table.field(i, Some(c));
        if !value.is_empty() {
            description = description.child(paragraph(value, t.secondary).selectable(true));
        }
    }
    let mut tools = row().w_full().flex_wrap().items_center().gap(8.0);
    if let Some(link) = product_link(table.field(i, table.url), None, t) {
        tools = tools.child(link);
    }
    tools = tools.child(
        save_button(s, table, i, t)
            .size(30.0, 30.0)
            .radius(t.radius.sm)
            .fill(t.well),
    );
    let tools = tools.child(follow_up(s, table.name(i), t));
    let lead = table.image(i);
    let mut paths = [
        lead,
        table.field(i, table.column(&["Detail image"])),
        table.field(i, table.column(&["Alternate image"])),
    ];
    if lead == "fixtures/earrings-2.jpg" && s.artifacts.fixture_images.contains_key(lead) {
        paths[1..].copy_from_slice(&[
            "fixtures/earrings-2-detail.jpg",
            "fixtures/earrings-2-alt.jpg",
        ]);
    }
    let media: Vec<_> = paths.into_iter().filter(|path| image_path(path)).collect();
    let mut panel = row()
        .key("artifact-product-detail")
        .w_full()
        .gap(12.0)
        .items_start()
        .padding(10.0)
        .radius(t.radius.md)
        .fill(t.card)
        .border(1.0, t.rule);
    if let Some((lead, alt)) = media.split_first() {
        let tile = |path| {
            photo(product_pixels(s, path), t)
                .h(0.0)
                .grow(1.0)
                .aspect_ratio(0.0)
        };
        let mut media = row()
            .w(0.0)
            .min_w(0.0)
            .grow(1.0)
            .h(144.0)
            .gap(4.0)
            .child(col().w(0.0).min_w(0.0).grow(1.5).child(tile(lead)));
        if !alt.is_empty() {
            media = media.child(
                col()
                    .w(0.0)
                    .min_w(0.0)
                    .grow(1.0)
                    .gap(4.0)
                    .children(alt.iter().map(|path| tile(path))),
            );
        }
        panel = panel.child(media);
    }
    let panel = panel.child(info.child(description).child(tools));

    let more = row().w_full().gap(12.0).items_start().children(
        (0..table.rows.len())
            .filter(|&j| {
                j != i
                    && g.category
                        .as_deref()
                        .is_none_or(|category| table.field(j, table.category) == category)
            })
            .take(3)
            .map(|j| {
                col().w(0.0).grow(1.0).min_w(0.0).child(
                    detail_button(table, j, t).child(
                        col()
                            .w_full()
                            .gap(10.0)
                            .children(product_photo(s, table, j, t))
                            .child(product_heading(table, j, t)),
                    ),
                )
            }),
    );
    col().w_full().gap(14.0).child(panel).child(more)
}

fn detail(s: &State, g: &Guide, table: &Table, i: usize, t: Theme) -> El {
    let mut out = card(t).padding(10.0).gap(8.0);
    if let Some(image) = picture(s, table.image(i), 240.0) {
        out = out.child(image);
    }
    out = out.child(label(table.name(i), TITLE, t.ink).wrap_anywhere());
    if table.price.is_some() {
        out = out.child(label(table.field(i, table.price), ROW_TITLE, t.accent).wrap_anywhere());
    }
    for c in table.attributes() {
        if !table.rows[i][c].trim().is_empty() {
            out = out.child(
                col()
                    .w_full()
                    .gap(3.0)
                    .child(label(&table.columns[c], META, t.secondary).wrap_anywhere())
                    .child(paragraph(&table.rows[i][c], t.ink).selectable(true)),
            );
        }
    }
    let mut tools = row().w_full().flex_wrap().items_center().gap(6.0);
    if table.price.is_some() {
        if let Some(link) = product_link(table.field(i, table.url), None, t) {
            tools = tools.child(link);
        }
        tools = tools.child(save_button(s, table, i, t));
        if table.rows.len() > 1 {
            tools = tools.child(toggle_button(g, table, i, t));
        }
    } else {
        tools = tools
            .child(
                catalog_ghost_icon("Previous", "Previous slide", "chevron-left", t)
                    .disabled(i == 0)
                    .on_press(change(|g| g.slide = g.slide.saturating_sub(1))),
            )
            .child(label(
                format!("{} / {}", i + 1, table.rows.len()),
                META,
                t.secondary,
            ))
            .child(
                catalog_ghost_icon("Next", "Next slide", "chevron-right", t)
                    .disabled(i + 1 == table.rows.len())
                    .on_press(change(|g| g.slide += 1)),
            );
    }
    out.child(tools.child(space()).child(follow_up(s, table.name(i), t)))
}

pub fn view(s: &State, t: Theme, viewport_width: f32) -> Option<El> {
    let key = s.artifacts.active.as_ref()?;
    let id = key.strip_prefix(&format!("{}:", s.session))?;
    let g = s.artifacts.guides.get(key)?;
    let spec = s
        .snapshot
        .surfaces
        .iter()
        .find(|raw| string(raw, "surface_id") == id)
        .and_then(validate_surface);
    let top = row()
        .w_full()
        .h(36.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .shrink_by(0.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.rule)
        .child(
            catalog_ghost_icon(
                "artifact-close",
                if s.artifacts.origin == Page::Home {
                    "Back to Home"
                } else {
                    "Back to chat"
                },
                "chevron-left",
                t,
            )
            .press_on_return()
            .on_press(leave),
        );
    let shell = col()
        .w_full()
        .min_h(0.0)
        .grow(1.0)
        .items_center()
        .child(top);
    let stale = || {
        paragraph(
            "This result changed. Reopen it from the conversation.",
            t.secondary,
        )
    };
    let Some(spec) = spec.filter(|spec| spec.revision == g.revision) else {
        return Some(shell.child(stale()));
    };
    let mut heading = col()
        .w_full()
        .max_w(640.0)
        .gap(4.0)
        .child(label(&spec.title, GUIDE_TITLE, t.ink).wrap_anywhere());
    if let Some(summary) = spec.summary.as_deref() {
        heading = heading.child(label(summary, GUIDE_BODY, t.secondary).wrap_anywhere());
    }
    const PAGE_MAX_WIDTH: f32 = 1060.0;
    const PAGE_PADDING: f32 = 20.0;
    let content_width = (viewport_width - 16.0).min(PAGE_MAX_WIDTH) - PAGE_PADDING * 2.0;
    let mut page = col()
        .w_full()
        .max_w(PAGE_MAX_WIDTH)
        .px(PAGE_PADDING)
        .pt(16.0)
        .pb(20.0)
        .gap(12.0);
    let show_composer;
    if let UiNode::Artifact {
        title,
        path,
        kind_label,
        excerpt,
        language,
    } = &spec.root
    {
        let mut identity = col().grow(1.0).min_w(0.0).gap(3.0);
        if title != &spec.title {
            identity = identity.child(
                label(title, ROW_TITLE, t.ink)
                    .wrap_anywhere()
                    .max_lines(2)
                    .help_when_truncated(title.clone()),
            );
        }
        let kind = kind_label.as_deref().unwrap_or("File");
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
        let location = if folder.is_empty() {
            kind.to_owned()
        } else {
            format!("{kind} in {folder}/")
        };
        identity = identity
            .child(
                label(name, LABEL, t.ink)
                    .min_w(0.0)
                    .truncate_fade()
                    .selectable(true)
                    .help(path.clone()),
            )
            .child(
                label(location, META, t.secondary)
                    .min_w(0.0)
                    .truncate_fade()
                    .help(path.clone()),
            );
        let mut file = card(t).padding(10.0).gap(8.0).child(
            row()
                .key("artifact-file-toolbar")
                .w_full()
                .gap(8.0)
                .items_center()
                .child(catalog_icon("file-text", t.icon.md, t.secondary))
                .child(identity)
                .child(
                    file_actions(s, path, t)
                        .w(120.0)
                        .h(32.0)
                        .items_center()
                        .shrink_by(0.0),
                ),
        );
        if let Some(image) = picture(s, path, 300.0) {
            file = file.child(image);
        }
        if let Some(text) = excerpt {
            let mut preview = label(text, BODY, t.prose)
                .w_full()
                .wrap_anywhere()
                .selectable(true);
            if let Some(lang) = language {
                preview = label(text, META.mono(), t.prose)
                    .spans(chat::highlight(text, &lang.to_ascii_lowercase(), t))
                    .w_full()
                    .wrap_anywhere()
                    .selectable(true);
            }
            file = file
                .child(hairline(t))
                .child(label("Excerpt", MICRO, t.secondary))
                .child(preview);
        }
        show_composer = true;
        page = page
            .child(heading)
            .child(file)
            .child(follow_up(s, title, t));
    } else {
        let Some(table) = Table::parse(&spec.root) else {
            return Some(shell.child(stale()));
        };
        if g.selected
            .iter()
            .chain(g.detail.iter())
            .any(|&i| i >= table.rows.len())
            || g.slide >= table.rows.len()
        {
            return Some(shell.child(stale()));
        }
        let shopping = table.price.is_some();
        let comparing = g.comparing && g.replacing.is_none() && g.detail.is_none();
        show_composer = !shopping || g.detail.is_some();
        if !comparing && let Some(caption) = table.caption {
            heading = heading.child(label(caption, GUIDE_BODY, t.secondary).wrap_anywhere());
        }
        if comparing && spec.summary.is_none() {
            heading = heading.child(label(
                format!("{} shortlisted options", g.selected.len()),
                GUIDE_BODY,
                t.secondary,
            ));
        }
        let mut intro = col().w_full().gap(8.0).child(heading);
        if shopping {
            intro = intro.child(filter_tabs(g, &table, t));
        }
        page = page.child(intro).child(if !shopping {
            detail(s, g, &table, g.slide, t)
        } else if let Some(i) = g.detail {
            product_detail(s, g, &table, i, t)
        } else if comparing {
            comparison(s, g, &table, content_width, t)
        } else {
            grid(s, g, &table, t)
        });
    }
    let scroll_key = format!(
        "artifact-body-{id}-{:?}-{}-{:?}-{}",
        g.detail, g.comparing, g.replacing, g.slide
    );
    // Keep chrome and composer stable. Only the keyed mode/slide viewport enters,
    // not results appended within it or images arriving asynchronously.
    let viewport = col()
        .key(scroll_key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .shrink()
        .items_center()
        .scroll(ScrollSpec::default())
        .child(page);
    let mut shell = shell.child(review_motion::reveal_without_exit(viewport, t));
    if show_composer && !s.in_activity() {
        shell = shell.child(col().w_full().max_w(660.0).child(chat::composer(s, t)));
    }
    Some(shell)
}

pub(crate) fn fixture_image(s: &mut State, path: &str, bytes: &'static [u8]) {
    let cache = ImageCache::new(Arc::new(|| {}));
    let image = cache.load(bytes);
    if image.wait().is_ok() {
        s.artifacts
            .fixture_images
            .insert(path.to_owned(), image.pixels().clone());
    }
}

pub fn preview_gallery(s: &mut State) {
    crate::home::preview(s);
    s.snapshot.pending_approvals.clear();
    s.page = Page::Chat;
    s.snapshot.surfaces.push(serde_json::json!({
        "surface_id":"guide","title":"Daypacks under $100","status":"completed","surface":"chat",
        "root":{"kind":"table","columns":["Product","Price","Category","Capacity","Weight"],
            "rows":[["Summit","$89","Trail","18 L","440 g"],["Ridge","$75","Trail","20 L","520 g"],
            ["Alder","$65","City","14 L","410 g"],["Grove","$85","City","16 L","470 g"]]}
    }));
    open(s, "guide", 1, &[]);
}

const STITCH_GUIDE: &str = "earrings";

pub fn preview_artifact(s: &mut State) {
    stitch_guide(s, false);
}

pub fn preview_shopping_guide(s: &mut State) {
    preview_artifact(s);
    open(s, STITCH_GUIDE, 1, &[]);
}

pub fn preview_product_comparison(s: &mut State) {
    stitch_guide(s, true);
    open(s, STITCH_GUIDE, 1, &[]);
    let guide = s.artifacts.current().unwrap();
    guide.selected = vec![0, 1, 2];
    guide.comparing = true;
}

pub fn preview_artifact_follow_up(s: &mut State) {
    preview_shopping_guide(s);
    s.artifacts.current().unwrap().detail = Some(2);
}

fn stitch_guide(s: &mut State, comparing: bool) {
    use serde_json::json;

    crate::home::preview(s);
    s.artifacts.close();
    s.page = Page::Chat;
    s.snapshot.pending_approvals.clear();
    s.snapshot.pending_setup.clear();
    s.snapshot.transcript = serde_json::from_value(json!([
        {"role":"user", "seq":1, "text":"Find me some nice earrings under $25 that don’t require a piercing. Something understated that I could wear every day."},
        {"role":"assistant", "seq":3, "text":"I found a few understated options. I’d start with the matte black magnetic studs."}
    ])).unwrap();
    s.activities = vec![crate::state::Activity {
        seq: 2,
        id: "compare-earrings".into(),
        title: "Compared 12 options".into(),
        args: json!({}),
        result: Some(("ok".into(), String::new())),
    }];
    for (path, bytes) in [
        (
            "fixtures/earrings-0.jpg",
            include_bytes!("../assets/fixtures/earrings-0.jpg").as_slice(),
        ),
        (
            "fixtures/earrings-1.jpg",
            include_bytes!("../assets/fixtures/earrings-1.jpg").as_slice(),
        ),
        (
            "fixtures/earrings-2.jpg",
            include_bytes!("../assets/fixtures/earrings-2.jpg").as_slice(),
        ),
        (
            "fixtures/earrings-3.jpg",
            include_bytes!("../assets/fixtures/earrings-3.jpg").as_slice(),
        ),
        (
            "fixtures/earrings-4.jpg",
            include_bytes!("../assets/fixtures/earrings-4.jpg").as_slice(),
        ),
        (
            "fixtures/earrings-5.jpg",
            include_bytes!("../assets/fixtures/earrings-5.jpg").as_slice(),
        ),
        (
            "fixtures/earrings-2-detail.jpg",
            include_bytes!("../assets/fixtures/earrings-2-detail.jpg").as_slice(),
        ),
        (
            "fixtures/earrings-2-alt.jpg",
            include_bytes!("../assets/fixtures/earrings-2-alt.jpg").as_slice(),
        ),
    ] {
        fixture_image(s, path, bytes);
    }
    let root = if comparing {
        json!({
            "kind":"table",
            "columns":["Product","Price","Category","Attachment method","Material","Fit","Best suited for","Image"],
            "caption":"For everyday wear, I’d go with the magnetic studs. The hoops are a better option if magnets feel uncomfortable.",
            "rows":[
                ["Matte black magnetic studs","$18","Magnetic studs","Neodymium magnetic backing","Matte black stainless steel","Flush to lobe · light magnetic hold","Understated daily wear","fixtures/earrings-0.jpg"],
                ["Silver clip-on hoops","$22","Clip-ons","Silicone-cushioned spring clasp","Brushed silver-plated brass","Close 10mm huggie · cushioned clasp","Classic small hoop look","fixtures/earrings-2-alt.jpg"],
                ["Double-band ear cuff","$16","Ear cuffs","Slide-on tension","316L stainless steel","Mid-helix · zero lobe pressure","Mid-ear layering","fixtures/earrings-4.jpg"]
            ]
        })
    } else {
        json!({
            "kind":"table",
            "columns":["Product","Price","Category","Description","Retailer","Pick","Fit","Image"],
            "rows":[
                ["Matte black magnetic studs","$18","Magnetic studs","Light neodymium hold; disappears cleanly against dark hair.","Ana Luisa","Best everyday pick","","fixtures/earrings-0.jpg"],
                ["Brushed silver magnetic studs","$19","Magnetic studs","Soft satin finish that catches daylight without harsh glare.","Pavoi","","","fixtures/earrings-1.jpg"],
                ["Silver clip-on hoops","$22","Clip-ons","Brushed silver-plated brass in a 10mm huggie silhouette. Sits close to the earlobe like a standard pierced hoop.","Madewell","","Cushioned with a soft silicone pad behind the spring clasp to distribute pressure evenly.","fixtures/earrings-2.jpg"],
                ["Small black clip-on hoops","$21","Clip-ons","10mm huggie silhouette with wide tension pad for thicker lobes.","COS","","","fixtures/earrings-3.jpg"],
                ["Double-band ear cuff","$16","Ear cuffs","Slides onto mid-helix with no lobe pressure point.","Mejuri","","","fixtures/earrings-4.jpg"],
                ["Understated gold ear cuff","$24","Ear cuffs","Warm brushed brass; sits low for solo wear or stacking.","Quince","","","fixtures/earrings-5.jpg"]
            ]
        })
    };
    s.snapshot.surfaces = vec![json!({
        "surface_id":STITCH_GUIDE,
        "title":"Earrings without piercings",
        "summary": if comparing {
            "Three shortlisted options compared side by side on fit, materials, and attachment."
        } else {
            "Six understated options under $25, grouped by how they stay on. Prices checked Dec 14."
        },
        "status":"completed", "surface":"chat", "root":root
    })];
}
#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, TextEdit};
    use serde_json::{Value, json};

    fn fixture(root: Value) -> State {
        let mut state = State::default();
        state.session = "offline".into();
        state.page = Page::Chat;
        state.draft = TextEdit::new("Keep my notes");
        state.snapshot.surfaces.push(json!({
            "surface_id":"guide","title":"Weekend","status":"completed","surface":"chat","root":root
        }));
        state
    }

    fn products() -> State {
        fixture(
            json!({"kind":"table","columns":["Product","Price","Category","Material","URL"],
            "rows":[["Studs","$19","Magnetic","Silver","https://example.com/studs"],
                    ["Hoops","$18","Clip","Brass",""],
                    ["Cuff","$16","Cuff","Steel",""],
                    ["Small hoops","$20","Clip","Gold",""],
                    ["Rings","$21","Cuff","Silver",""],
                    ["Drop","$24","Clip","Gold",""],
                    ["Mini","$17","Magnetic","Silver",""]]}),
        )
    }

    #[test]
    fn rapid_viewer_navigation_keeps_one_active_surface_and_the_draft() {
        for reduced in [false, true] {
            let mut rt = crate::app()
                .init(products)
                .headless_runtime((1120.0, 780.0), Env::default());
            rt.set_system_reduced_motion(reduced);
            rt.frame(0.0);
            // Do not settle the entrance before the next action.
            for key in [
                "artifact-preview-guide",
                "product-0",
                "artifact-back",
                "compare-products",
                "artifact-close",
            ] {
                let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
                rt.pointer_move(x, y);
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(1.0 / 60.0);
            }
            assert!(!is_open(&rt.state));
            assert!(rt.find("artifact-preview-guide").is_some());
            assert_eq!(rt.state.draft.text, "Keep my notes");
            assert!(rt.duplicate_keys().is_empty());
        }
    }

    #[test]
    fn compact_guide_keeps_the_first_product_actions_above_the_fold() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_shopping_guide(&mut s);
                s
            })
            .headless_runtime((720.0, 510.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        for key in ["product-0", "save-0", "select-0", "compare-products"] {
            let ([_, y, _, height], _) = rt.presented(key).expect(key);
            assert!(y >= 0.0 && y + height < 510.0, "{key} is clipped");
        }
        let compare_target = rt.presented("select-0").unwrap().0;
        rt.click("select-0");
        rt.frame(0.0);
        assert_eq!(rt.presented("select-0").unwrap().0, compare_target);
        rt.click("select-1");
        rt.click("compare-products");
        assert_eq!(rt.state.artifacts.current().unwrap().selected, [0, 1]);
        assert!(rt.find("replace-0").is_some());
    }

    #[test]
    fn product_detail_shows_full_text_from_the_compact_listing() {
        let mut rt = crate::app()
            .init(|| {
                let mut s = State::default();
                preview_shopping_guide(&mut s);
                s
            })
            .headless_runtime((1120.0, 780.0), Env::default());
        rt.frame(0.0);
        rt.click("product-2");
        assert!(rt.find("artifact-product-detail").is_some());
        assert!(
            rt.elements()
                .iter()
                .any(|part| part
                    .text
                    .as_deref()
                    .is_some_and(|text| text
                        .contains("Sits close to the earlobe like a standard pierced hoop.")))
        );
    }

    #[test]
    fn shortlist_survives_detail_follow_up_and_reopening() {
        let mut rt = crate::app()
            .init(products)
            .headless_runtime((1200.0, 980.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.click("artifact-preview-guide");
        assert!(rt.find("product-6").is_none());
        rt.click("show-more");
        assert!(rt.find("product-6").is_some());
        rt.click("category-2");
        assert!(rt.find("product-0").is_none());
        rt.click("category-0");
        rt.click("select-0");
        rt.click("select-1");
        rt.click("select-2");
        rt.click("compare-products");
        rt.click("replace-1");
        rt.click("select-3");
        assert_eq!(rt.state.artifacts.current().unwrap().selected, [0, 3, 2]);
        rt.click("replace-2");
        rt.click("remove-2");
        rt.click("product-0");
        assert!(rt.find("product-link").is_some());
        rt.click("artifact-back");
        assert!(rt.find("replace-3").is_some());
        rt.click("product-3");
        rt.click("artifact-ask");
        assert_eq!(rt.state.draft.text, "Keep my notes\nAbout Small hoops:");
        assert!(!rt.state.sending);
        rt.click("artifact-preview-guide");
        assert_eq!(rt.state.artifacts.current().unwrap().selected, [0, 3]);
        rt.click("artifact-close");
        assert!(rt.find("transcript").is_some());
    }

    #[test]
    fn bookmarks_require_persistence_and_do_not_store_product_data() {
        let mut rt = crate::app().init(products).headless_runtime(
            (850.0, 720.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.click("artifact-preview-guide");
        let bookmark_target = rt.presented("save-0").unwrap().0;
        rt.click("save-0");
        assert!(rt.state.error.is_some());
        assert!(rt.state.artifacts.saved.is_empty());
        let path =
            std::env::temp_dir().join(format!("bud-bookmarks-{}.json", uuid::Uuid::new_v4()));
        rt.state.load_ui_state(path.clone());
        rt.state.error = None;
        rt.invalidate();
        rt.frame(0.1);
        rt.click("save-0");
        rt.frame(0.0);
        assert_eq!(rt.presented("save-0").unwrap().0, bookmark_target);
        let mut restored = State::default();
        restored.load_ui_state(path.clone());
        let raw = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(!raw.contains("Studs") && !raw.contains("example.com"));
        assert_eq!(restored.artifacts.saved.len(), 1);
        assert_eq!(restored.artifacts.saved, rt.state.artifacts.saved);
    }

    #[test]
    fn slide_navigation_stays_in_the_current_revision() {
        let state = fixture(
            json!({"kind":"table","columns":["Slide","Content"],"rows":[["Overview","One"],["Details","Two"]]}),
        );
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((720.0, 530.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.click("artifact-preview-guide");
        let tree = rt.accessibility_tree();
        for title in ["Previous slide", "Next slide"] {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some(title))
            );
            assert!(
                rt.elements()
                    .iter()
                    .any(|element| element.help.as_deref() == Some(title))
            );
        }
        rt.click("Previous");
        assert_eq!(rt.state.artifacts.current().unwrap().slide, 0);
        rt.click("Next");
        assert_eq!(rt.state.artifacts.current().unwrap().slide, 1);
        rt.click("Previous");
        assert_eq!(rt.state.artifacts.current().unwrap().slide, 0);
        rt.state.snapshot.surfaces[0]["revision"] = json!(2);
        rt.invalidate();
        rt.frame(0.2);
        assert!(rt.find("Next").is_none());
        rt.click("artifact-close");
        rt.click("artifact-preview-guide");
        assert!(rt.find("Next").is_some());
    }

    #[test]
    fn file_preview_has_workspace_actions_and_an_editable_follow_up() {
        let state = fixture(
            json!({"kind":"artifact","title":"Trip notes","path":"notes/itinerary.md","excerpt":"Plan for Saturday"}),
        );
        let mut rt = crate::app()
            .init(move || state)
            .headless_runtime((720.0, 600.0), Env::default());
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.click("artifact-preview-guide");
        for (key, name) in [
            ("Open", "Open file"),
            ("Reveal", "Show in Finder"),
            ("Copy path", "Copy path"),
        ] {
            assert!(rt.find(key).is_some());
            assert!(
                rt.accessibility_tree()
                    .nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some(name))
            );
            let ([_, _, width, height], _) = rt.presented(key).unwrap();
            assert!(width >= 32.0 && height >= 32.0, "{key} lost its target");
        }
        assert!(rt.find("Download").is_none());
        assert_ne!(
            rt.presented("Open").unwrap().0,
            rt.presented("Reveal").unwrap().0
        );
        rt.click("artifact-ask");
        assert_eq!(rt.state.draft.text, "Keep my notes\nAbout Trip notes:");
    }

    #[test]
    fn worst_case_artifact_is_reachable_at_narrow_width_and_stales_safely() {
        for width in [320.0, 1440.0] {
            let mut rt = crate::app()
                .init(|| fixture(json!({
                    "kind":"table","columns":["Product","Price","Category","Material","URL","Image"],
                    "rows":[
                        ["Atelier Aleksandra Wiśniewska-Kowalczyk Brushed Sterling Silver Architectural Drop Earrings",
                         "$12,345,678.90","Benachrichtigungseinstellungen für Geschenkoptionen","Sterling silver","","photos/missing.jpg"],
                        ["王秀英","$0","","","https://example.test/options",""],
                        ["نور الهدى عبد الرحمن","$1","Limited batch","Glass","",""]
                    ]
                })))
                .headless_runtime((width, 760.0), Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            rt.click("artifact-preview-guide");
            for key in [
                "artifact-close",
                "category-1",
                "compare-products",
                "product-0",
            ] {
                let ([x, _, w, _], _) =
                    rt.presented(key).unwrap_or_else(|| panic!("missing {key}"));
                assert!(
                    x >= 0.0 && x + w <= width + 1.0,
                    "{key}: x={x}, w={w}, window={width}"
                );
            }
            rt.update(|s, _| s.snapshot.surfaces[0]["revision"] = json!(2));
            rt.frame(0.0);
            assert!(rt.find("product-0").is_none());
            assert!(rt.elements().iter().any(|element| {
                element
                    .text
                    .as_deref()
                    .is_some_and(|text| text.contains("This result changed"))
            }));
            rt.click("artifact-close");
            assert!(!is_open(&rt.state));
            assert_eq!(rt.state.draft.text, "Keep my notes");
        }
    }

    fn fixture_proof(rt: &mut rune::Runtime<State>, width: f32, height: f32, name: &str) {
        let Some(dir) = std::env::var_os("BUD_ARTIFACT_QA_DIR") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        rt.set_renderer_kind(rune::RendererKind::Cpu);
        rune::render::cpu_boot::attach_text(rt.paint_buffers_mut().atlas);
        rt.settle_all();
        rt.frame(0.0);
        let pixels = crate::paint_cpu_frame(rt, (width as u32, height as u32)).unwrap();
        std::fs::write(dir.join(format!("{name}-{}.rgba", width as u32)), pixels).unwrap();
    }

    #[test]
    fn hundred_categories_do_not_push_artifact_results_or_compare_out_of_view() {
        for (width, height) in [(720.0, 510.0), (1120.0, 780.0)] {
            let mut rt = crate::app()
                .init(|| {
                    let rows: Vec<_> = (0..100)
                        .map(|n| vec![format!("Product {n}"), "$19".into(),
                            format!("Category {n} · Aleksandra Wiśniewska-Kowalczyk"), "Silver".into()])
                        .collect();
                    fixture(json!({"kind":"table","columns":["Product","Price","Category","Material"],"rows":rows}))
                })
                .headless_runtime((width, height), Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            rt.click("artifact-preview-guide");
            rt.frame(0.0);
            let ([_, _, _, h], _) = rt.presented("artifact-filters").unwrap();
            assert!(h <= 35.0, "category strip must remain one row");
            for key in ["compare-products", "product-0", "save-0"] {
                let ([x, y, w, h], _) = rt.presented(key).expect(key);
                assert!(
                    x >= 0.0 && x + w <= width && y >= 0.0 && y + h <= height,
                    "{key} clipped"
                );
            }
            fixture_proof(&mut rt, width, height, "artifact-hundred-categories");
            rt.update(|_, tx| tx.scroll_into_view("category-100"));
            rt.frame(0.0);
            rt.click("category-100");
            assert_eq!(
                rt.state.artifacts.current().unwrap().category.as_deref(),
                Some("Category 99 · Aleksandra Wiśniewska-Kowalczyk")
            );
            assert!(rt.find("product-99").is_some());
            fixture_proof(&mut rt, width, height, "artifact-category-100");
            rt.click("compare-products");
            assert!(rt.state.artifacts.current().unwrap().comparing);
            rt.update(|s, tx| {
                assert!(back(s));
                tx.instant();
            });
            rt.settle_all();
            rt.frame(0.0);
            let ([left, _, w, _], _) = rt.presented("category-100").unwrap();
            let ([viewport_left, _, viewport_w, _], _) =
                rt.presented("artifact-category-scroll").unwrap();
            assert!(
                left >= viewport_left - 1.0 && left + w <= viewport_left + viewport_w + 1.0,
                "selected category hidden on returning from comparison"
            );
            assert!(rt.duplicate_keys().is_empty());
        }
    }

    #[test]
    fn long_file_excerpt_keeps_real_actions_reachable_and_title_once() {
        for (width, height) in [(720.0, 510.0), (1120.0, 780.0)] {
            let mut rt = crate::app()
                .init(|| {
                    let title = "Quarterly operational readiness report";
                    let mut state = fixture(json!({
                        "kind":"artifact", "title":title,
                        "path":format!("reports/{}/{}.md", "northwind".repeat(10), "readiness".repeat(17)),
                        "kind_label":"Markdown",
                        "excerpt":"Review and verify the operational readiness of every workstream. ".repeat(32),
                    }));
                    state.snapshot.surfaces[0]["title"] = json!(title);
                    state
                })
                .headless_runtime((width, height), Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            rt.click("artifact-preview-guide");
            rt.frame(0.0);
            assert!(
                is_open(&rt.state),
                "inline file preview could not be opened"
            );
            let title_count = rt
                .elements()
                .iter()
                .filter(|e| e.text.as_deref() == Some("Quarterly operational readiness report"))
                .count();
            assert_eq!(title_count, 1, "duplicated file title under Reduce Motion");
            for key in ["Open", "Reveal", "Copy path"] {
                let ([x, y, w, h], _) = rt.presented(key).expect(key);
                assert!(
                    x >= 0.0 && x + w <= width && y >= 0.0 && y + h <= height,
                    "{key} clipped by contents"
                );
            }
            let first_y = rt.presented("Open").unwrap().0[1];
            for key in ["Reveal", "Copy path"] {
                assert!(
                    (rt.presented(key).unwrap().0[1] - first_y).abs() <= 1.0,
                    "file action toolbar wraps"
                );
            }
            assert!(rt.find("Download").is_none());
            fixture_proof(&mut rt, width, height, "artifact-long-file");
            assert!(rt.duplicate_keys().is_empty());
        }
    }

    #[test]
    fn product_rows_and_comparison_keep_media_titles_prices_and_controls_aligned() {
        for size in [(720.0, 510.0), (1120.0, 780.0)] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview_shopping_guide(&mut s);
                    s
                })
                .headless_runtime(size, Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            let y = |rt: &rune::Runtime<State>, key: &str| {
                rt.presented(key)
                    .unwrap_or_else(|| panic!("missing {key}"))
                    .0[1]
            };
            for key in ["product-photo", "product-heading", "product-controls"] {
                let first = y(&rt, &format!("{key}-0"));
                for i in 1..3 {
                    assert!(
                        (first - y(&rt, &format!("{key}-{i}"))).abs() <= 1.0,
                        "{key} row misalignment"
                    );
                }
            }
            fixture_proof(&mut rt, size.0, size.1, "artifact-aligned-grid");
            rt.click("compare-products");
            rt.frame(0.0);
            let selected = rt.state.artifacts.current().unwrap().selected.clone();
            for key in ["comparison-image", "comparison-title", "comparison-price"] {
                let first = y(&rt, &format!("{key}-{}", selected[0]));
                for i in selected.iter().skip(1) {
                    assert!(
                        (first - y(&rt, &format!("{key}-{i}"))).abs() <= 1.0,
                        "{key} row misalignment"
                    );
                }
            }
            let first = y(&rt, &format!("replace-{}", selected[0]));
            for i in selected.iter().skip(1) {
                assert!(
                    (first - y(&rt, &format!("replace-{i}"))).abs() <= 1.0,
                    "replace controls misaligned"
                );
            }
            let ([view_x, _, view_w, _], _) = rt.presented("artifact-comparison-scroll").unwrap();
            for i in &selected {
                let ([x, _, w, _], _) = rt.presented(&format!("replace-{i}")).unwrap();
                assert!(
                    x >= view_x && x + w <= view_x + view_w + 1.0,
                    "comparison action {i} unexpectedly outside nominal viewport"
                );
            }
            let last = *selected.last().unwrap();
            let ([x, _, w, _], _) = rt.presented(&format!("replace-{last}")).unwrap();
            assert!(
                x + w >= view_x + view_w - 20.0,
                "comparison leaves an unused right lane"
            );
            fixture_proof(&mut rt, size.0, size.1, "artifact-aligned-comparison");
            assert!(rt.duplicate_keys().is_empty());
        }
    }

    #[test]
    fn actual_long_comparison_keeps_all_three_columns_at_supported_sizes() {
        for size in [(320.0, 510.0), (720.0, 510.0), (1120.0, 780.0)] {
            let mut rt = crate::app()
                .init(|| {
                    let mut s = State::default();
                    preview_product_comparison(&mut s);
                    s
                })
                .headless_runtime(size, Env::default());
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            let ([left, _, width, _], _) = rt.presented("artifact-comparison-scroll").unwrap();
            let first_price = rt.presented("comparison-price-0").unwrap().0[1];
            let first_image = rt.presented("comparison-image-0").unwrap().0[1];
            for i in 0..3 {
                let ([x, _, w, _], _) = rt.presented(&format!("remove-{i}")).unwrap();
                if size.0 >= 720.0 {
                    assert!(
                        x >= left && x + w <= left + width + 1.0,
                        "comparison column {i} clipped at {}",
                        size.0
                    );
                }
                assert!(
                    (rt.presented(&format!("comparison-price-{i}")).unwrap().0[1] - first_price)
                        .abs()
                        <= 1.0
                );
                assert!(
                    (rt.presented(&format!("comparison-image-{i}")).unwrap().0[1] - first_image)
                        .abs()
                        <= 1.0
                );
            }
            if size.0 < 720.0 {
                rt.update(|_, tx| tx.scroll_into_view("remove-2"));
                rt.frame(0.0);
                let ([x, _, w, _], _) = rt.presented("remove-2").unwrap();
                assert!(
                    x >= left && x + w <= left + width + 1.0,
                    "last column cannot be scrolled into view"
                );
            }
            fixture_proof(&mut rt, size.0, size.1, "artifact-exact-comparison");
        }
    }

    #[test]
    fn unsafe_links_and_non_workspace_images_do_not_get_actions() {
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://user:pass@example.com",
            "https://127.0.0.1",
            "http://example.com",
            "https://bud.local",
        ] {
            assert!(product_url(url).is_none());
        }
        assert!(product_url("https://example.com/item").is_some());
        for path in [
            "../private.png",
            "https://example.com/image.png",
            "/tmp/photo.jpg",
            "notes.svg",
            ".env",
        ] {
            assert!(!image_path(path));
        }
        assert!(image_path("photos/item.jpg"));
        let ordinary =
            fixture(json!({"kind":"table","columns":["Month","Price"],"rows":[["April","$10"]]}));
        let spec = validate_surface(&ordinary.snapshot.surfaces[0]).unwrap();
        assert!(Table::parse(&spec.root).is_none());
    }
}
