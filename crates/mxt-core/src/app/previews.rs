//! The timeline previews' queue (design, "Images in the timeline"): the
//! previews the tui adapter wants for the shown timeline, fetched at most
//! [`IN_FLIGHT`] at a time across every room, and the answers passed back
//! to it. Each preview is a [`PreviewRef`]: an image's or a sticker's own
//! image, or the image of one of an item's link previews (design, "Several
//! previews per item").

use std::collections::{HashMap, HashSet, VecDeque};

use super::App;
use crate::effect::{Effect, MatrixEffect, UiEffect};
use crate::ids::{RoomId, TimelineId};
use crate::timeline::{
    ItemRef, MediaBytes, MessageContent, PreviewPart, PreviewRef, TimelineEntry, TimelineItem,
};

/// The most `MatrixEffect::FetchPreview`s in flight at a time, whatever
/// room they are for.
const IN_FLIGHT: usize = 4;

/// The previews being fetched. Showing another timeline drops the wanted
/// list; the fetches in flight stay counted until their answers arrive, so
/// switching rooms quickly never has more than [`IN_FLIGHT`] in flight.
#[derive(Default)]
pub(super) struct PreviewQueue {
    /// The latest wanted list of the shown timeline, with its room, without
    /// the previews in flight, in its order: the next fetch takes the
    /// first.
    wanted: Option<(RoomId, VecDeque<PreviewRef>)>,
    /// The previews whose `FetchPreview` is not answered yet, with their
    /// rooms: the open room's and those of rooms open before.
    in_flight: Vec<(RoomId, PreviewRef)>,
}

impl PreviewQueue {
    /// Fetches the first wanted previews while fewer than [`IN_FLIGHT`] are
    /// in flight.
    fn start(&mut self, effects: &mut Vec<Effect>) {
        let Some((room, wanted)) = &mut self.wanted else {
            return;
        };
        while self.in_flight.len() < IN_FLIGHT
            && let Some(preview) = wanted.pop_front()
        {
            effects.push(Effect::Matrix(MatrixEffect::FetchPreview {
                room: room.clone(),
                preview: preview.clone(),
            }));
            self.in_flight.push((room.clone(), preview));
        }
    }
}

impl App {
    /// `Msg::PreviewsWanted`: for the shown timeline, `previews` replace the
    /// wanted list, without those in flight, which are never fetched twice
    /// (the tui adapter does not know what is in flight), and without those
    /// that no remote item of the shown timeline offers (see
    /// [`offered_among`]): a local echo's, which the matrix adapter cannot
    /// fetch by its event, and any other. Fetches start up to
    /// [`IN_FLIGHT`]. A list for a timeline that is not shown is dropped.
    pub(super) fn previews_wanted(
        &mut self,
        timeline: &TimelineId,
        previews: Vec<PreviewRef>,
        effects: &mut Vec<Effect>,
    ) {
        if !self.shows(timeline) {
            return;
        }
        let mut wanted = offered_among(self.timeline.entries(), previews);
        let queue = &mut self.previews;
        wanted.retain(|preview| {
            !queue
                .in_flight
                .iter()
                .any(|(room, flying)| *room == timeline.room && flying == preview)
        });
        queue.wanted = Some((timeline.room.clone(), wanted.into()));
        queue.start(effects);
    }

    /// `Msg::PreviewFetched` (`bytes`) and `Msg::PreviewFailed` (`None`):
    /// the answer for a preview in flight frees its slot, and the next
    /// wanted preview is fetched. While its room is the open room it goes
    /// to the tui adapter as `UiEffect::ShowPreview` or
    /// `UiEffect::PreviewFailed`, which drops the bytes of a preview it no
    /// longer wants; an answer for a room that is not open is dropped, and
    /// so is one for nothing in flight.
    pub(super) fn preview_answered(
        &mut self,
        room: &RoomId,
        preview: PreviewRef,
        bytes: Option<MediaBytes>,
        effects: &mut Vec<Effect>,
    ) {
        let queue = &mut self.previews;
        let Some(index) = queue
            .in_flight
            .iter()
            .position(|(flying_room, flying)| flying_room == room && *flying == preview)
        else {
            return;
        };
        queue.in_flight.swap_remove(index);
        if self.open_room.as_ref() == Some(room) {
            effects.push(Effect::Ui(match bytes {
                Some(bytes) => UiEffect::ShowPreview { preview, bytes },
                None => UiEffect::PreviewFailed(preview),
            }));
        }
        self.previews.start(effects);
    }

    /// The pane shows another timeline: a thread opened or closed, another
    /// room or none. Nothing of the last one's wanted list is fetched before
    /// the tui adapter reports the new timeline's. The previews in flight
    /// keep their slots until they are answered.
    pub(super) fn drop_wanted_previews(&mut self) {
        self.previews.wanted = None;
    }
}

/// The previews of `previews`, in their order, that the remote items of
/// `entries` offer (design, "Several previews per item"): `Media` of an
/// image or a sticker, and `Link { index, image }` of an item whose link
/// preview at `index` has the image `image`, so the old image of a preview
/// that an edit changed or removed is not fetched.
fn offered_among(entries: &[TimelineEntry], mut previews: Vec<PreviewRef>) -> Vec<PreviewRef> {
    let items: HashMap<&ItemRef, &TimelineItem> = {
        let named: HashSet<&ItemRef> = previews.iter().map(|preview| &preview.item).collect();
        entries
            .iter()
            .filter_map(|entry| match entry {
                TimelineEntry::Item(item)
                    if matches!(item.id, ItemRef::Remote(_)) && named.contains(&item.id) =>
                {
                    Some((&item.id, item))
                }
                _ => None,
            })
            .collect()
    };
    previews.retain(|preview| {
        items
            .get(&preview.item)
            .is_some_and(|item| offers(item, &preview.part))
    });
    previews
}

/// Whether `item` has the image `part` names.
fn offers(item: &TimelineItem, part: &PreviewPart) -> bool {
    match part {
        PreviewPart::Media => matches!(
            item.content,
            MessageContent::Image { .. } | MessageContent::Sticker { .. }
        ),
        PreviewPart::Link { index, image } => item
            .link_previews
            .get(*index)
            .and_then(|preview| preview.image.as_ref())
            .is_some_and(|offered| offered.url == *image),
    }
}
