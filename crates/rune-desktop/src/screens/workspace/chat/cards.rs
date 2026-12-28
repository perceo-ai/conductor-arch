//! What a reader has done to a chat's cards: which are open, how far back a
//! subagent's rows are shown, and the pictures that have been fetched.
//!
//! It is kept per chat, by row id, so a card scrolled out of view and back
//! is as it was left. Electron kept this in the mounted component and lost
//! it.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use base64::Engine;
use rune::{Image, ImageCache};

use super::keys;
use super::rows::transcript::Transcript;
use super::update::chats;
use crate::daemon::DaemonError;
use crate::domain::chat::Row;
use crate::domain::chat::card::Card;
use crate::domain::chat::tunables::{IMAGE_AUTO_LOAD_BYTES, NESTED_WINDOW};
use crate::expect_response;
use crate::state::AppState;
use crate::ui::overlay;

/// One picture of one row: `(row id, index)`.
pub type PictureId = (String, usize);

/// Where a picture stands.
#[derive(Debug, Clone)]
pub enum Picture {
    /// Asked of the daemon.
    Fetching,
    /// Its bytes are here; it may still be decoding.
    Loaded {
        image: Image,
        /// The file as it came, for saving.
        bytes: Arc<[u8]>,
    },
    /// It could not be fetched or decoded, with the reason for people.
    Failed(String),
}

/// A change to a chat's cards.
#[derive(Debug, Clone)]
pub enum Msg {
    /// Open or close a card. The reader's choice is kept.
    SetOpen { thread_id: i64, row: String, open: bool },
    /// Show one more window of a subagent's older rows.
    ShowEarlierActions { thread_id: i64, row: String },
    /// Fetch a picture: one too large to load unasked, or one that failed.
    LoadImage { thread_id: i64, picture: PictureId },
    ImageLoaded {
        thread_id: i64,
        picture: PictureId,
        result: Result<Vec<u8>, DaemonError>,
    },
    /// Show a picture large, in a dialog.
    ViewImage { thread_id: i64, picture: PictureId },
    /// Show the one `step` pictures on from it, around both ends.
    StepImage { thread_id: i64, step: isize },
}

/// Decodes pictures off the UI thread. It needs no waker: `frame` looks at
/// pictures still decoding once per tick.
struct Decoder(ImageCache);

impl std::fmt::Debug for Decoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Decoder")
    }
}

impl Default for Decoder {
    fn default() -> Self {
        Self(ImageCache::new(Arc::new(|| {})))
    }
}

/// A picture that can be looked at, and the row it is in.
#[derive(Debug, Clone, Copy)]
pub struct Shown<'a> {
    pub row: &'a Row,
    /// Which of the row's pictures it is.
    pub index: usize,
    pub image: &'a Image,
    pub bytes: &'a Arc<[u8]>,
}

#[derive(Debug, Default)]
pub struct Cards {
    open: HashMap<String, bool>,
    /// Cards open because they hide the match find in chat is on, whatever
    /// the reader chose. They close again when find moves on.
    revealed: HashSet<String>,
    /// The rows that lead to that match, itself included. A card's older
    /// rows are shown as far back as these.
    leading: HashSet<String>,
    /// How many of a subagent's rows an open card shows, when more than one
    /// window.
    nested: HashMap<String, usize>,
    pictures: HashMap<PictureId, Picture>,
    /// The picture last shown large.
    viewed: Option<PictureId>,
    /// The top-level rows on screen.
    visible: Range<usize>,
    /// Rows came on screen or changed since pictures were last looked for.
    unseen: bool,
    /// Each row's text, for a copy that spans too many rows to draw.
    transcript: Option<Transcript>,
    decoder: Decoder,
}

impl Cards {
    /// Whether the card of `row` is open: the reader's choice, or else open
    /// for a card that delegates and closed for any other.
    #[must_use]
    pub fn is_open(&self, row: &Row, card: &Card) -> bool {
        self.revealed.contains(&row.id)
            || self.open.get(&row.id).copied().unwrap_or(card.delegation)
    }

    /// How many of `row`'s nested rows to draw, counted from the newest.
    #[must_use]
    pub fn nested_shown(&self, row: &Row) -> usize {
        let wanted = self.nested.get(&row.id).copied().unwrap_or(NESTED_WINDOW);
        // Far enough back to hold the row that has to be seen.
        let needed = row
            .children
            .iter()
            .position(|child| self.leading.contains(&child.id))
            .map_or(0, |at| row.children.len() - at);
        wanted.max(needed).min(row.children.len())
    }

    /// Open the cards of `hiding` and show the rows of `path`, in place of
    /// the last ones asked for.
    pub(super) fn reveal(&mut self, hiding: &[String], path: &[String]) {
        self.revealed = hiding.iter().cloned().collect();
        self.leading = path.iter().cloned().collect();
        self.unseen = true;
    }

    /// Find in chat is done: what it opened last is now the reader's.
    pub(super) fn keep_revealed(&mut self) {
        for row in self.revealed.drain() {
            self.open.insert(row, true);
        }
    }

    #[must_use]
    pub fn picture(&self, row: &str, index: usize) -> Option<&Picture> {
        self.pictures.get(&(row.to_owned(), index))
    }

    /// The pictures there are to look at in `rows`, in the order they are
    /// shown.
    #[must_use]
    pub fn album<'a>(&'a self, rows: &'a [Row]) -> Vec<Shown<'a>> {
        let mut album = Vec::new();
        self.add_to_album(rows, &mut album);
        album
    }

    fn add_to_album<'a>(&'a self, rows: &'a [Row], album: &mut Vec<Shown<'a>>) {
        for row in rows {
            for index in 0..row.images.len() {
                if let Some(Picture::Loaded { image, bytes }) = self.picture(&row.id, index)
                    && image.is_ready()
                    && image.error().is_none()
                {
                    album.push(Shown { row, index, image, bytes });
                }
            }
            self.add_to_album(&row.children, album);
        }
    }

    /// Where in `album` the picture shown large is.
    #[must_use]
    pub fn viewed(&self, album: &[Shown<'_>]) -> Option<usize> {
        let (row, index) = self.viewed.as_ref()?;
        album
            .iter()
            .position(|shown| shown.row.id == *row && shown.index == *index)
    }

    /// The rows on screen changed. True when they are different rows.
    pub fn set_visible(&mut self, rows: &Range<usize>) {
        if self.visible != *rows {
            self.visible = rows.clone();
            self.unseen = true;
        }
    }

    /// The chat's rows were read again; `transcript` is their text.
    pub fn rows_changed(&mut self, transcript: Transcript) {
        self.unseen = true;
        self.transcript = Some(transcript);
    }

    /// Each row's text, in list order.
    #[must_use]
    pub fn transcript(&self) -> Option<Transcript> {
        self.transcript.clone()
    }

    /// Whether any picture is still decoding, so the view must be looked at
    /// again soon.
    #[must_use]
    pub fn decoding(&self) -> bool {
        self.pictures.values().any(|picture| {
            matches!(picture, Picture::Loaded { image, .. } if !image.is_ready() && image.error().is_none())
        })
    }

    /// Pictures of the rows on screen that are small enough to load unasked
    /// and have not been asked for. Marks them as being fetched.
    fn take_unasked(&mut self, rows: &[Row]) -> Vec<PictureId> {
        if !std::mem::take(&mut self.unseen) {
            return Vec::new();
        }
        let mut wanted = Vec::new();
        for row in rows.iter().skip(self.visible.start).take(self.visible.len()) {
            self.collect(row, &mut wanted);
        }
        for picture in &wanted {
            self.pictures.insert(picture.clone(), Picture::Fetching);
        }
        wanted
    }

    fn collect(&self, row: &Row, wanted: &mut Vec<PictureId>) {
        for (index, image) in row.images.iter().enumerate() {
            let id = (row.id.clone(), index);
            if image.bytes <= IMAGE_AUTO_LOAD_BYTES && !self.pictures.contains_key(&id) {
                wanted.push(id);
            }
        }
        for child in &row.children {
            self.collect(child, wanted);
        }
    }
}

/// Apply `msg`.
pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::SetOpen { thread_id, row, open } => {
            if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
                chat.cards.revealed.remove(&row);
                chat.cards.open.insert(row, open);
                chat.cards.unseen = true;
            }
        }
        Msg::ShowEarlierActions { thread_id, row } => {
            if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
                let shown = chat.cards.nested.entry(row).or_insert(NESTED_WINDOW);
                *shown += NESTED_WINDOW;
            }
        }
        Msg::LoadImage { thread_id, picture } => fetch(app, thread_id, picture),
        Msg::ImageLoaded { thread_id, picture, result } => {
            let Some(chat) = chats(app).chats.get_mut(&thread_id) else {
                return;
            };
            let loaded = match result {
                Ok(bytes) => Picture::Loaded {
                    bytes: Arc::from(bytes.as_slice()),
                    image: chat.cards.decoder.0.load(bytes),
                },
                Err(DaemonError::Superseded) => return,
                Err(error) => Picture::Failed(error.to_string()),
            };
            chat.cards.pictures.insert(picture, loaded);
        }
        Msg::ViewImage { thread_id, picture } => {
            if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
                chat.cards.viewed = Some(picture);
                overlay::update(app, overlay::Msg::OpenDialog(keys::viewer(thread_id)));
            }
        }
        Msg::StepImage { thread_id, step } => {
            let Some(chat) = chats(app).chats.get_mut(&thread_id) else {
                return;
            };
            let album = chat.cards.album(&chat.rows);
            let Some(at) = chat.cards.viewed(&album) else {
                return;
            };
            let next = album.get(stepped(at, step, album.len()));
            chat.cards.viewed = next.map(|shown| (shown.row.id.clone(), shown.index));
        }
    }
}

/// The place `step` on from `at` among `count`, around both ends.
fn stepped(at: usize, step: isize, count: usize) -> usize {
    let forward = step.unsigned_abs() % count.max(1);
    let on = if step < 0 { count - forward } else { forward };
    (at + on) % count.max(1)
}

/// Once per frame: fetch the pictures of rows that came on screen. True
/// while a picture is still decoding.
pub fn on_tick(app: &mut AppState, thread_id: i64) -> bool {
    let Some(chat) = chats(app).chats.get_mut(&thread_id) else {
        return false;
    };
    let wanted = chat.cards.take_unasked(&chat.rows);
    let decoding = chat.cards.decoding();
    for picture in wanted {
        fetch(app, thread_id, picture);
    }
    decoding
}

fn fetch(app: &mut AppState, thread_id: i64, picture: PictureId) {
    if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
        chat.cards.pictures.insert(picture.clone(), Picture::Fetching);
    }
    let (item_id, index) = picture.clone();
    app.daemon.clone().run(
        move |transport| {
            let data = expect_response!(
                transport.send(ArchcarRequest::GetChatImage { thread_id, item_id, index })?,
                ArchcarResponse::ChatImage { data, .. } => data
            )?;
            // The bytes are the provider's; text that is not base64 is a
            // reply this app cannot use.
            base64::engine::general_purpose::STANDARD
                .decode(data.trim())
                .map_err(|_| DaemonError::UnexpectedResponse)
        },
        move |app, result| update(app, Msg::ImageLoaded { thread_id, picture, result }),
    );
}
