//! Image previews in the timeline (design, "Images in the timeline"): the
//! rows a preview reserves from the event's dimensions, one worker thread
//! that decodes, scales and encodes the fetched images, a bounded cache,
//! drawing with ratatui-image's `SlicedImage` (tmux's sixel drawn only
//! whole, and only on a screen that holds no image it has moved or left),
//! and the list of previews to fetch. Each preview is a [`PreviewRef`]: an
//! image's or a sticker's own image, or a link preview's (design, "Several
//! previews per item").

use std::cmp::Reverse;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::mem;
use std::ops::RangeInclusive;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

use image::{DynamicImage, ImageError, RgbaImage, imageops};
use mxt_core::app::App;
use mxt_core::ids::TimelineId;
use mxt_core::msg::Msg;
use mxt_core::timeline::{ItemRef, MediaBytes, PreviewPart, PreviewRef};
use ratatui::buffer::Buffer;
use ratatui::layout::{Rect, Size};
use ratatui::widgets::Widget as _;
use ratatui_image::errors::Errors;
use ratatui_image::protocol::Protocol;
use ratatui_image::protocol::halfblocks::{HalfBlock, Halfblocks};
use ratatui_image::sliced::{SignedPosition, SlicedImage, SlicedProtocol};
use ratatui_image::{FilterType, FontSize, Image, Resize};
use tracing::debug;

use crate::image_view::{PreviewEncoder, decode, tmux_sixel};

/// The worker thread's name, by which the panic hook knows it (see
/// `terminal::install_panic_hook`).
pub(crate) const WORKER: &str = "mxt-previews";

/// What a not yet kept preview is counted as per pixel of its reserved
/// size, for the scaled image and again for its encoding.
const BYTES_PER_PIXEL: usize = 4;

/// A checked `ui.timeline.image_rows`: the most rows a preview in the
/// timeline takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageRows(u16);

impl ImageRows {
    /// The rows `ui.timeline.image_rows` accepts.
    pub const RANGE: RangeInclusive<u16> = 1..=50;

    /// `None` outside `RANGE`, so the configuration loader reports the
    /// value before the UI starts.
    pub fn new(rows: i64) -> Option<ImageRows> {
        u16::try_from(rows)
            .ok()
            .filter(|rows| ImageRows::RANGE.contains(rows))
            .map(ImageRows)
    }

    pub fn get(self) -> u16 {
        self.0
    }
}

/// 16 rows (8 up to mxt 0.1.5).
impl Default for ImageRows {
    fn default() -> ImageRows {
        ImageRows(16)
    }
}

/// The cache's limits (design, "Memory"): how many previews it keeps and
/// their bytes, each one's scaled image and its encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub(crate) count: usize,
    pub(crate) bytes: usize,
}

impl Limits {
    pub(crate) const DEFAULT: Limits = Limits {
        count: 64,
        bytes: 64 * 1024 * 1024,
    };
}

/// What a preview is made for: its reserved size in cells, and whether the
/// event gave the image's dimensions, so that a loaded image is scaled up as
/// well as down to fill the size (a thumbnail is often smaller than the
/// image), and without them only down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) size: Size,
    pub(crate) scale: bool,
}

/// A preview's key as the timeline's layout borrows it from its entry,
/// which holds no [`PreviewRef`]: the item, and which of its images.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PreviewKey<'a> {
    pub(crate) item: &'a ItemRef,
    part: PartKey<'a>,
}

/// [`PreviewPart`], borrowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PartKey<'a> {
    Media,
    Link { index: usize, image: &'a str },
}

impl<'a> PreviewKey<'a> {
    /// The key of an image's or a sticker's own image.
    pub(crate) fn media(item: &'a ItemRef) -> PreviewKey<'a> {
        PreviewKey {
            item,
            part: PartKey::Media,
        }
    }

    /// The key of the image `image` (its `mxc://` URI) of the item's link
    /// preview at `index`.
    pub(crate) fn link(item: &'a ItemRef, index: usize, image: &'a str) -> PreviewKey<'a> {
        PreviewKey {
            item,
            part: PartKey::Link { index, image },
        }
    }

    fn of(preview: &'a PreviewRef) -> PreviewKey<'a> {
        PreviewKey {
            item: &preview.item,
            part: PartKey::of(&preview.part),
        }
    }

    /// Whether it is the key of `preview`.
    fn is(self, preview: &PreviewRef) -> bool {
        PreviewKey::of(preview) == self
    }

    /// The key as the cache, the jobs and the reports keep it.
    fn owned(self) -> PreviewRef {
        let part = match self.part {
            PartKey::Media => PreviewPart::Media,
            PartKey::Link { index, image } => PreviewPart::Link {
                index,
                image: image.to_owned(),
            },
        };
        PreviewRef {
            item: self.item.clone(),
            part,
        }
    }
}

impl<'a> PartKey<'a> {
    fn of(part: &'a PreviewPart) -> PartKey<'a> {
        match part {
            PreviewPart::Media => PartKey::Media,
            PreviewPart::Link { index, image } => PartKey::Link {
                index: *index,
                image,
            },
        }
    }
}

/// The previews that could not be fetched, decoded or encoded, by item: the
/// layout looks up each slot's item and compares the item's one to a few
/// marks, never the whole set.
#[derive(Default)]
struct Failed(HashMap<ItemRef, Vec<PreviewPart>>);

impl Failed {
    fn insert(&mut self, preview: PreviewRef) {
        let parts = self.0.entry(preview.item).or_default();
        if !parts.contains(&preview.part) {
            parts.push(preview.part);
        }
    }

    fn contains(&self, preview: PreviewKey<'_>) -> bool {
        self.0
            .get(preview.item)
            .is_some_and(|parts| parts.iter().any(|part| PartKey::of(part) == preview.part))
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}

impl Extend<PreviewRef> for Failed {
    fn extend<I: IntoIterator<Item = PreviewRef>>(&mut self, previews: I) {
        for preview in previews {
            self.insert(preview);
        }
    }
}

/// The rows previews take, for laying out the timeline's entries.
#[derive(Clone, Copy)]
pub(crate) struct PreviewLayout<'p> {
    rows: ImageRows,
    cell: FontSize,
    failed: &'p Failed,
}

impl PreviewLayout<'_> {
    /// The target of `preview`, any of an item's previews, an image of
    /// `dimensions` under a line `width` columns wide; `None` once it
    /// failed.
    pub(crate) fn target(
        &self,
        preview: PreviewKey<'_>,
        dimensions: Option<(u32, u32)>,
        width: u16,
    ) -> Option<Target> {
        if self.failed.contains(preview) {
            return None;
        }
        let dimensions = dimensions.filter(|&(width, height)| width > 0 && height > 0);
        Some(Target {
            size: reserve(dimensions, width, self.rows, self.cell),
            scale: dimensions.is_some(),
        })
    }
}

/// Where the timeline places a preview this frame.
pub(crate) struct Placed<'a> {
    pub(crate) preview: PreviewKey<'a>,
    /// The pane row of the preview's first row, negative above the pane.
    pub(crate) top: isize,
    pub(crate) target: Target,
}

/// A tmux sixel preview on the screen: the preview and its area.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Placement {
    preview: PreviewRef,
    area: Rect,
}

/// The previews of the shown timeline.
pub(crate) struct Previews {
    rows: ImageRows,
    encoder: Arc<PreviewEncoder>,
    limits: Limits,
    jobs: Sender<(Job, Arc<PreviewEncoder>)>,
    done: Receiver<Done>,
    /// The previews kept, the least recently drawn or finished first.
    kept: Vec<(PreviewRef, Preview)>,
    /// The jobs waiting for the worker, oldest first. They wait here, each
    /// with its fetched file or scaled image, so that those whose preview
    /// is no target any more are dropped before they are decoded (see
    /// [`Previews::set_targets`]); the worker gets one job at a time.
    pending: VecDeque<Job>,
    /// The preview whose job is with the worker.
    working: Option<PreviewRef>,
    /// The previews that could not be fetched, decoded or encoded, until
    /// the shown timeline changes, by item.
    failed: Failed,
    /// The timeline the last frame showed (see [`Previews::begin_frame`]).
    shown: Option<TimelineId>,
    /// The targets of the last frame that laid them out, in order (see
    /// [`Previews::choose_targets`]).
    targets: Vec<(PreviewRef, Target)>,
    /// The last wanted list reported.
    reported: Option<(TimelineId, Vec<PreviewRef>)>,
    /// The wanted list to report after this frame.
    report: Option<Msg>,
    /// The tmux sixel previews on the screen.
    on_screen: Vec<Placement>,
    /// The tmux sixel previews this frame places.
    placed: Vec<Placement>,
}

impl Previews {
    /// Starts the worker thread, which calls `wake` after each preview it
    /// finishes, so that the next frame takes it. Fails when the thread
    /// cannot start.
    pub(crate) fn new(
        rows: ImageRows,
        encoder: PreviewEncoder,
        limits: Limits,
        wake: Box<dyn Fn() + Send>,
    ) -> io::Result<Previews> {
        let (jobs, job_receiver) = mpsc::channel::<(Job, Arc<PreviewEncoder>)>();
        let (done_sender, done) = mpsc::channel();
        // Ends once `Previews`, and with it the job sender, is dropped.
        thread::Builder::new()
            .name(WORKER.to_owned())
            .spawn(move || {
                for (job, encoder) in job_receiver {
                    if done_sender.send(prepare(job, &encoder)).is_err() {
                        break;
                    }
                    wake();
                }
            })?;
        Ok(Previews {
            rows,
            encoder: Arc::new(encoder),
            limits,
            jobs,
            done,
            kept: Vec::new(),
            pending: VecDeque::new(),
            working: None,
            failed: Failed::default(),
            shown: None,
            targets: Vec::new(),
            reported: None,
            report: None,
            on_screen: Vec::new(),
            placed: Vec::new(),
        })
    }

    /// The encoder after the terminal resized: tmux may count cells in
    /// another size now. Kept previews made in another cell size are encoded
    /// again once they are targets.
    pub(crate) fn set_encoder(&mut self, encoder: PreviewEncoder) {
        self.encoder = Arc::new(encoder);
    }

    pub(crate) fn layout(&self) -> PreviewLayout<'_> {
        PreviewLayout {
            rows: self.rows,
            cell: self.encoder.cell(),
            failed: &self.failed,
        }
    }

    /// `UiEffect::ShowPreview`: the bytes wait for the worker for a target
    /// of the last frame; those of another preview are dropped.
    pub(crate) fn show(&mut self, preview: PreviewRef, bytes: MediaBytes) {
        let Some(&(_, target)) = self.targets.iter().find(|(target, _)| *target == preview) else {
            return;
        };
        if self.is_queued(&preview)
            || self.failed.contains(PreviewKey::of(&preview))
            || self.is_kept(&preview)
        {
            return;
        }
        self.queue(preview, Source::Bytes(bytes), target);
    }

    /// `UiEffect::PreviewFailed`.
    pub(crate) fn fail(&mut self, preview: PreviewRef) {
        self.failed.insert(preview);
    }

    /// Takes the worker's finished previews into the cache and its failures.
    pub(crate) fn take_done(&mut self) {
        let mut changed = false;
        loop {
            match self.done.try_recv() {
                Ok(done) => {
                    self.accept(done);
                    changed = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.fail_queued();
                    break;
                }
            }
        }
        if changed {
            self.settle_cache();
        }
    }

    /// Before each draw: forgets what the last draw placed, and when the
    /// shown timeline changed, also through none (no room open, a frame
    /// that draws no timeline pane), the failed marks, whose previews may
    /// be wanted again, the jobs waiting for the worker, which are no
    /// targets of the timeline shown now (a frame without the pane lays out
    /// no targets, which would drop them), and the last report: the core
    /// drops its queue with the open room, so a room opened again reports
    /// its wanted list even when it is the one reported last.
    pub(crate) fn begin_frame(&mut self, app: &App) {
        self.placed.clear();
        let same = match &self.shown {
            Some(shown) => app.shows(shown),
            None => app.open_room().is_none(),
        };
        if !same {
            self.shown = app.shown_timeline();
            self.failed.clear();
            self.pending.clear();
            self.reported = None;
        }
    }

    /// The targets (design, "Fetching"): `on_pane`, the previews of the
    /// remote items that have not failed among the entries with a row on
    /// the pane, all of them, then those of `margin`, the entries around
    /// them by distance from the pane, until the next one would take the
    /// targets past the cache's limits, counting a kept preview's bytes, at
    /// most its estimate (see [`Preview::counted`]), and the estimate of one
    /// not kept yet.
    pub(crate) fn choose_targets<'a>(
        &self,
        on_pane: impl IntoIterator<Item = (PreviewKey<'a>, Target)>,
        margin: impl IntoIterator<Item = (PreviewKey<'a>, Target)>,
    ) -> Vec<(PreviewRef, Target)> {
        let cell = self.encoder.cell();
        let cost = |preview: PreviewKey, target: Target| match self.preview_of(preview) {
            Some(kept) => kept.counted(),
            None => estimate(target.size, cell),
        };
        let mut targets = Vec::new();
        let mut bytes = 0;
        for (preview, target) in on_pane {
            bytes += cost(preview, target);
            targets.push((preview.owned(), target));
        }
        for (preview, target) in margin {
            let more = bytes + cost(preview, target);
            if targets.len() >= self.limits.count || more > self.limits.bytes {
                break;
            }
            bytes = more;
            targets.push((preview.owned(), target));
        }
        targets
    }

    /// Draws the kept previews of `placed` into `area`, the rows of the
    /// timeline's entries from the column of their text, leaving out those
    /// with no row on it, those that meet a rectangle of `covered` (the
    /// overlays) and those made for another size, which are encoded again.
    /// tmux's sixel is drawn only while all its rows are on the pane, and in
    /// a frame that leaves no tmux sixel preview of the screen out or moves
    /// it (see [`Previews::finish_frame`]).
    pub(crate) fn draw<'a>(
        &mut self,
        buffer: &mut Buffer,
        area: Rect,
        placed: impl IntoIterator<Item = Placed<'a>>,
        covered: &[Rect],
    ) {
        let cell = self.encoder.cell();
        let height = signed(area.height);
        for slot in placed {
            let Some(index) = self.kept.iter().position(|(kept, _)| slot.preview.is(kept)) else {
                continue;
            };
            let preview = &self.kept[index].1;
            if !preview.made_for(slot.target, cell) {
                continue;
            }
            let size = preview.encoded.size();
            let (top, bottom) = (slot.top, slot.top + signed(size.height));
            let (Ok(first), Ok(end)) =
                (u16::try_from(top.max(0)), u16::try_from(bottom.min(height)))
            else {
                continue;
            };
            if first >= end {
                continue;
            }
            let visible = Rect {
                x: area.x,
                y: area.y + first,
                width: size.width.min(area.width),
                height: end - first,
            };
            if covered.iter().any(|covered| covered.intersects(visible)) {
                continue;
            }
            match &preview.encoded {
                Encoded::Sliced(sliced) => {
                    let Ok(y) = i16::try_from(top) else {
                        continue;
                    };
                    SlicedImage::new(sliced, SignedPosition { x: 0, y }).render(area, buffer);
                }
                // The sixel is the whole image: past the pane's bottom it
                // would cover the composer, and it cannot start above the
                // pane.
                Encoded::TmuxSixel(_) if top < 0 || bottom > height => continue,
                Encoded::TmuxSixel(_) => self.placed.push(Placement {
                    preview: slot.preview.owned(),
                    area: visible,
                }),
            }
            let drawn = self.kept.remove(index);
            self.kept.push(drawn);
        }
        if self.placement_gone() {
            return;
        }
        for placement in &self.placed {
            if let Some(Preview {
                encoded: Encoded::TmuxSixel(sixel),
                ..
            }) = self.preview_of(PreviewKey::of(&placement.preview))
            {
                Image::new(sixel).render(placement.area, buffer);
            }
        }
    }

    /// After the frame's layout: `targets` from [`Previews::choose_targets`]
    /// for the timeline `app` shows. The jobs waiting for the worker whose
    /// preview is no target are dropped, the cache drops what is past its
    /// limits and no target, kept targets made for another size or cell
    /// size are encoded again, and the wanted list, the targets the cache
    /// neither keeps nor is decoding (the failed ones are no targets), is
    /// reported when it differs from the last report.
    pub(crate) fn set_targets(&mut self, app: &App, targets: Vec<(PreviewRef, Target)>) {
        self.targets = targets;
        self.drop_pending();
        self.settle_cache();
        let wanted = |(preview, _): &&(PreviewRef, Target)| {
            !self.is_queued(preview) && !self.is_kept(preview)
        };
        let same = self.reported.as_ref().is_some_and(|(timeline, previews)| {
            app.shows(timeline)
                && previews.iter().eq(self
                    .targets
                    .iter()
                    .filter(wanted)
                    .map(|(preview, _)| preview))
        });
        if same {
            return;
        }
        let Some(timeline) = app.shown_timeline() else {
            return;
        };
        let previews: Vec<PreviewRef> = self
            .targets
            .iter()
            .filter(wanted)
            .map(|(preview, _)| preview.clone())
            .collect();
        self.reported = Some((timeline.clone(), previews.clone()));
        self.report = Some(Msg::PreviewsWanted { timeline, previews });
    }

    /// After each draw: whether a tmux sixel preview on the screen is left
    /// out or moved, so that the frame, drawn without tmux's sixel, must be
    /// drawn again on a cleared screen (tmux keeps an image under text that
    /// is not ASCII). Otherwise the frame's placements are on the screen.
    pub(crate) fn finish_frame(&mut self) -> bool {
        if self.placement_gone() {
            return true;
        }
        mem::swap(&mut self.on_screen, &mut self.placed);
        false
    }

    /// The screen was cleared, which drops every image.
    pub(crate) fn screen_cleared(&mut self) {
        self.on_screen.clear();
    }

    /// `Msg::PreviewsWanted` once after a frame whose wanted list changed.
    pub(crate) fn take_report(&mut self) -> Option<Msg> {
        self.report.take()
    }

    fn placement_gone(&self) -> bool {
        self.on_screen
            .iter()
            .any(|placement| !self.placed.contains(placement))
    }

    fn preview_of(&self, preview: PreviewKey<'_>) -> Option<&Preview> {
        self.kept
            .iter()
            .find_map(|(kept, kept_preview)| preview.is(kept).then_some(kept_preview))
    }

    fn is_kept(&self, preview: &PreviewRef) -> bool {
        self.kept.iter().any(|(kept, _)| kept == preview)
    }

    /// Whether the preview's job waits for the worker or is with it.
    fn is_queued(&self, preview: &PreviewRef) -> bool {
        self.working.as_ref() == Some(preview)
            || self.pending.iter().any(|job| job.preview == *preview)
    }

    fn queue(&mut self, preview: PreviewRef, source: Source, target: Target) {
        self.pending.push_back(Job {
            preview,
            source,
            target,
        });
        self.dispatch();
    }

    /// Hands the oldest waiting job to the worker unless it has one, in
    /// the current encoder.
    fn dispatch(&mut self) {
        if self.working.is_some() {
            return;
        }
        let Some(job) = self.pending.pop_front() else {
            return;
        };
        let preview = job.preview.clone();
        if self.jobs.send((job, Arc::clone(&self.encoder))).is_ok() {
            self.working = Some(preview);
        } else {
            self.failed.insert(preview);
            self.fail_queued();
        }
    }

    /// The worker is gone, after a panic outside a job: no queued preview
    /// can be made.
    fn fail_queued(&mut self) {
        self.failed.extend(self.working.take());
        self.failed
            .extend(self.pending.drain(..).map(|job| job.preview));
    }

    /// Drops the waiting jobs whose preview is no target, which are wanted
    /// again once they are targets; the others are made for their target's
    /// current size.
    fn drop_pending(&mut self) {
        let targets = &self.targets;
        self.pending.retain_mut(|job| {
            match targets.iter().find(|(preview, _)| *preview == job.preview) {
                Some(&(_, target)) => {
                    job.target = target;
                    true
                }
                None => false,
            }
        });
    }

    /// The worker's answer, after which it takes the next waiting job.
    fn accept(&mut self, done: Done) {
        self.working = None;
        match done {
            Done::Ready(preview, made) => {
                self.kept.retain(|(kept, _)| *kept != preview);
                self.kept.push((preview, made));
            }
            Done::Failed(preview) => {
                self.failed.insert(preview);
            }
        }
        self.dispatch();
    }

    /// Drops the least recently drawn previews past the limits, counting
    /// what each one holds (see [`Preview::bytes`]), never a target, so that
    /// a window holding more previews than the limits keeps them instead of
    /// fetching and dropping them in turn; and sends the targets made for
    /// another size or cell size to the worker, which scales and encodes
    /// them again from their scaled image.
    fn settle_cache(&mut self) {
        loop {
            let bytes: usize = self.kept.iter().map(|(_, preview)| preview.bytes).sum();
            if self.kept.len() <= self.limits.count && bytes <= self.limits.bytes {
                break;
            }
            let targets = &self.targets;
            let Some(oldest) = self
                .kept
                .iter()
                .position(|(kept, _)| !targets.iter().any(|(target, _)| target == kept))
            else {
                break;
            };
            self.kept.remove(oldest);
        }
        let cell = self.encoder.cell();
        let mut stale: Vec<(usize, Target)> = self
            .targets
            .iter()
            .filter_map(|(preview, target)| {
                let index = self.kept.iter().position(|(kept, _)| kept == preview)?;
                let kept = &self.kept[index].1;
                (!kept.made_for(*target, cell)).then_some((index, *target))
            })
            .collect();
        // From the last index, so that the others stay where they are.
        stale.sort_unstable_by_key(|&(index, _)| Reverse(index));
        for (index, target) in stale {
            let (preview, kept) = self.kept.remove(index);
            self.queue(preview, Source::Scaled(kept.scaled), target);
        }
    }
}

/// The reserved size of a preview in cells (design, "Layout"): a box of
/// `rows` rows by `width` columns of `cell` pixels; with the image's
/// `dimensions`, ratatui-image's `Resize::Fit` of the image into the box,
/// in proportion, never larger than the image, rounded up to whole cells
/// (ratatui-image `src/lib.rs:440-447, 526-545`); without them the box.
pub(crate) fn reserve(
    dimensions: Option<(u32, u32)>,
    width: u16,
    rows: ImageRows,
    cell: FontSize,
) -> Size {
    let area = Size::new(width, rows.get());
    let Some((image_width, image_height)) =
        dimensions.filter(|&(width, height)| width > 0 && height > 0)
    else {
        return area;
    };
    let box_width = u32::from(width) * u32::from(cell.width);
    let box_height = u32::from(rows.get()) * u32::from(cell.height);
    let (fit_width, fit_height) = fit(
        image_width,
        image_height,
        box_width.min(image_width),
        box_height.min(image_height),
    );
    let size = cells(fit_width, fit_height, cell);
    Size::new(size.width.min(area.width), size.height.min(area.height))
}

/// `width` by `height` pixels scaled in proportion to fit `max_width` by
/// `max_height`, at least one pixel each way: ratatui-image's private
/// `fit_area_proportionally` (`src/lib.rs:556-574`), without its branch for
/// sides past `u16::MAX` pixels, which [`reserve`] cuts to the box anyway.
fn fit(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    let ratio = f64::min(
        f64::from(max_width) / f64::from(width),
        f64::from(max_height) / f64::from(height),
    );
    // At most the side itself: `ratio` is at most 1 here.
    let scale = |side: u32| ((f64::from(side) * ratio).round() as u32).max(1);
    (scale(width), scale(height))
}

/// Pixels in whole cells, rounded up: ratatui-image's private
/// `round_pixel_size_to_cells` (`src/lib.rs:540-545`).
fn cells(width: u32, height: u32, cell: FontSize) -> Size {
    let count = |pixels: u32, side: u16| {
        u16::try_from(pixels.div_ceil(u32::from(side.max(1)))).unwrap_or(u16::MAX)
    };
    Size::new(count(width, cell.width), count(height, cell.height))
}

/// The bytes a preview not kept yet is counted as: its reserved size's
/// pixels at 4 bytes each for the scaled image and the same again for its
/// encoding.
pub(crate) fn estimate(size: Size, cell: FontSize) -> usize {
    pixels(size, cell) * 2 * BYTES_PER_PIXEL
}

fn pixels(size: Size, cell: FontSize) -> usize {
    usize::from(size.width)
        * usize::from(cell.width)
        * usize::from(size.height)
        * usize::from(cell.height)
}

fn signed(rows: u16) -> isize {
    isize::try_from(rows).unwrap_or(isize::MAX)
}

/// A preview for the worker to make.
struct Job {
    preview: PreviewRef,
    source: Source,
    target: Target,
}

enum Source {
    /// The fetched file.
    Bytes(MediaBytes),
    /// A kept preview's scaled image, for another size or cell size.
    Scaled(DynamicImage),
}

/// What the worker answers a job with.
enum Done {
    Ready(PreviewRef, Preview),
    Failed(PreviewRef),
}

/// A preview as the cache keeps it.
struct Preview {
    /// The image scaled to the target, unpadded, in RGBA: what it is
    /// encoded from again for another size.
    scaled: DynamicImage,
    encoded: Encoded,
    /// What it was made for.
    target: Target,
    cell: FontSize,
    /// What it holds: its scaled image and its encoding (see
    /// [`encoding_bytes`]).
    bytes: usize,
}

impl Preview {
    fn new(scaled: DynamicImage, encoded: Encoded, target: Target, cell: FontSize) -> Preview {
        let bytes = scaled.as_bytes().len() + encoding_bytes(&encoded, cell);
        Preview {
            scaled,
            encoded,
            target,
            cell,
            bytes,
        }
    }

    /// What the targets count it as: its bytes, at most its estimate (a
    /// kitty preview holds more), so that keeping a target never pushes
    /// another out of the targets, which would fetch, decode and drop
    /// previews in turn.
    fn counted(&self) -> usize {
        self.bytes.min(estimate(self.target.size, self.cell))
    }

    /// Whether it was made for `target` in cells of `cell` pixels.
    fn made_for(&self, target: Target, cell: FontSize) -> bool {
        self.target == target && (self.cell.width, self.cell.height) == (cell.width, cell.height)
    }
}

enum Encoded {
    /// ratatui-image's sliced image, drawn with `SlicedImage`.
    Sliced(SlicedProtocol),
    /// tmux's sixel, drawn whole with `Image`.
    TmuxSixel(Protocol),
}

impl Encoded {
    fn size(&self) -> Size {
        match self {
            Encoded::Sliced(sliced) => sliced.size(),
            Encoded::TmuxSixel(sixel) => sixel.size(),
        }
    }
}

/// The bytes an encoding in cells of `cell` pixels holds while it is kept,
/// as far as ratatui-image shows them: the escape sequences of sixel, cut
/// into bands at draw time, and of each iTerm2 row (their public `data`);
/// kitty's transmission computed from its pixels, base64 of RGBA, which
/// ratatui-image keeps after sending it (`KittyProtoState`,
/// `src/protocol/kitty.rs:25-41`; `transmit_virtual`, `kitty.rs:226-276`);
/// half blocks' cells, one `HalfBlock` each.
fn encoding_bytes(encoded: &Encoded, cell: FontSize) -> usize {
    match encoded {
        Encoded::Sliced(SlicedProtocol::Sliced(rows)) => {
            rows.iter().map(|row| protocol_bytes(row, cell)).sum()
        }
        Encoded::Sliced(SlicedProtocol::Sixel(sixel)) => sixel.borrow_owner().data.len(),
        Encoded::Sliced(SlicedProtocol::Kitty(_)) => kitty_bytes(encoded.size(), cell),
        Encoded::Sliced(SlicedProtocol::Halfblocks(_)) => half_block_bytes(encoded.size()),
        Encoded::TmuxSixel(protocol) => protocol_bytes(protocol, cell),
    }
}

fn protocol_bytes(protocol: &Protocol, cell: FontSize) -> usize {
    match protocol {
        Protocol::Sixel(sixel) => sixel.data.len(),
        Protocol::ITerm2(iterm2) => iterm2.data.len(),
        Protocol::Kitty(_) => kitty_bytes(protocol.size(), cell),
        Protocol::Halfblocks(_) => half_block_bytes(protocol.size()),
    }
}

/// Base64 of the RGBA pixels of `size` in cells of `cell` pixels.
fn kitty_bytes(size: Size, cell: FontSize) -> usize {
    (pixels(size, cell) * BYTES_PER_PIXEL).div_ceil(3) * 4
}

fn half_block_bytes(size: Size) -> usize {
    usize::from(size.width) * usize::from(size.height) * size_of::<HalfBlock>()
}

/// Why the worker could not make a preview.
#[derive(Debug)]
enum Failure {
    Decode(ImageError),
    Encode(Errors),
}

/// The worker's work on one job (see [`make`]).
fn prepare(job: Job, encoder: &PreviewEncoder) -> Done {
    let Job {
        preview,
        source,
        target,
    } = job;
    answer(preview, || make(source, target, encoder))
}

/// The worker's answer for `preview`: the preview `make` makes, or a
/// failed preview, logged at `debug` with its item alone, never a link
/// preview's image (design, "Logging"). A panic while making it, a
/// decoder's or an encoder's on an image anyone in the room sent, fails
/// this preview alone: the panic hook logs the panic at `warn` for this
/// thread and leaves the terminal alone (see
/// `terminal::install_panic_hook`), this logs its item at `debug`, and the
/// worker goes on with the next job.
fn answer(preview: PreviewRef, make: impl FnOnce() -> Result<Preview, Failure>) -> Done {
    // Nothing `make` touches is used after a panic: the job's file or
    // image is its own, and the encoder is only read.
    let item = &preview.item;
    match panic::catch_unwind(AssertUnwindSafe(make)) {
        Ok(Ok(made)) => Done::Ready(preview, made),
        Ok(Err(Failure::Decode(error))) => {
            debug!(?item, "a timeline preview could not be decoded: {error}");
            Done::Failed(preview)
        }
        Ok(Err(Failure::Encode(error))) => {
            debug!(?item, "a timeline preview could not be encoded: {error}");
            Done::Failed(preview)
        }
        Err(_) => {
            debug!(?item, "a timeline preview's worker panicked");
            Done::Failed(preview)
        }
    }
}

/// The fetched file decoded with the message view's `decode` within the
/// target's pixels (the format sniffed, the memory limit, the Exif
/// orientation), or the kept scaled image, scaled to fit the target with a
/// triangle filter (`Resize::Scale` with the image's dimensions,
/// `Resize::Fit` without), padded to whole cells as `Resize::resize` does
/// (ratatui-image `src/lib.rs:413-437`) and encoded for the protocol (see
/// [`encode`]).
fn make(source: Source, target: Target, encoder: &PreviewEncoder) -> Result<Preview, Failure> {
    let cell = encoder.cell();
    let image = match source {
        Source::Bytes(bytes) => {
            let width = u32::from(target.size.width) * u32::from(cell.width);
            let height = u32::from(target.size.height) * u32::from(cell.height);
            decode(bytes.as_bytes(), width, height).map_err(Failure::Decode)?
        }
        Source::Scaled(image) => image,
    };
    let resize = if target.scale {
        Resize::Scale(Some(FilterType::Triangle))
    } else {
        Resize::Fit(Some(FilterType::Triangle))
    };
    let size = resize.size_for(&image, cell, target.size);
    let width = u32::from(size.width) * u32::from(cell.width);
    let height = u32::from(size.height) * u32::from(cell.height);
    // `Resize::resize` before its padding, which the scaled image is kept
    // without, so that scaling it again scales the image alone.
    let scaled = image
        .resize(width, height, FilterType::Triangle)
        .into_rgba8();
    let mut padded = RgbaImage::new(width, height);
    imageops::replace(&mut padded, &scaled, 0, 0);
    let encoded =
        encode(DynamicImage::ImageRgba8(padded), size, encoder).map_err(Failure::Encode)?;
    Ok(Preview::new(
        DynamicImage::ImageRgba8(scaled),
        encoded,
        target,
        cell,
    ))
}

/// `padded`, an image of `size` in whole cells, encoded for the protocol.
/// Half blocks take exactly `size`, whatever cell size the pixels are in
/// (`Halfblocks::new` scales them to 1 by 2 per cell,
/// `src/protocol/halfblocks/primitive.rs:13-18`); ratatui-image's picker
/// would fit them again in the cell size it measured, a row or columns
/// short of the reserved size (`Picker::new_protocol`,
/// `src/picker.rs:270-287`).
fn encode(padded: DynamicImage, size: Size, encoder: &PreviewEncoder) -> Result<Encoded, Errors> {
    Ok(match encoder {
        PreviewEncoder::Picker(picker) => Encoded::Sliced(SlicedProtocol::new_with_resize(
            picker,
            padded,
            size,
            Resize::Fit(None),
        )?),
        PreviewEncoder::Halfblocks => {
            Encoded::Sliced(SlicedProtocol::Halfblocks(Halfblocks::new(padded, size)?))
        }
        PreviewEncoder::TmuxSixel(cell) => {
            Encoded::TmuxSixel(tmux_sixel(&padded, *cell, &Resize::Fit(None), size)?)
        }
    })
}

#[cfg(test)]
mod tests;
