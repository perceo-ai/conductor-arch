//! The picture beside each repository in the sidebar: the avatar of the
//! GitHub account that owns it, as Electron drew it.
//!
//! The account comes from the repository's remote, as the daemon reports
//! it, so it is known for a repository on another machine too. Without one,
//! a repository on this computer is asked with `git`. The picture is
//! fetched once for each repository and remote, off the UI thread, and
//! decoded off it too. Until it is here, and for a repository that is not
//! on GitHub or cannot be reached, the heading shows the repository's first
//! letter.
//!
//! Pictures are kept for the session only. A fetch that fails is not tried
//! again until the app starts again or the remote changes: the inventory is
//! read often, and a computer that is offline would be asked every time.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use rune::{Image, ImageCache};

use crate::os::{self, github};
use crate::state::AppState;

/// Where one repository's picture stands.
enum Avatar {
    /// Asked for.
    Fetching,
    /// There is none to show.
    Missing,
    /// Here, though it may still be decoding.
    Loaded(Image),
}

struct Entry {
    /// The remote the picture was asked for, so a repository whose remote
    /// changes is asked again.
    remote: Option<String>,
    avatar: Avatar,
}

/// The pictures of the repositories in the sidebar. Lives at
/// `app.shell.avatars`.
pub struct Avatars {
    by_repository: BTreeMap<String, Entry>,
    /// Decodes off the UI thread. It needs no waker: [`decoding`] is asked
    /// once per tick.
    decoder: ImageCache,
}

impl Default for Avatars {
    fn default() -> Self {
        Self {
            by_repository: BTreeMap::new(),
            decoder: ImageCache::new(Arc::new(|| {})),
        }
    }
}

impl Avatars {
    /// The picture of `repository`, once it can be drawn.
    #[must_use]
    pub fn ready(&self, repository: &str) -> Option<&Image> {
        match &self.by_repository.get(repository)?.avatar {
            Avatar::Loaded(image) if image.is_ready() && image.error().is_none() => Some(image),
            Avatar::Loaded(_) | Avatar::Fetching | Avatar::Missing => None,
        }
    }

    /// Whether a picture is being fetched or decoded.
    #[must_use]
    pub fn pending(&self) -> bool {
        self.by_repository
            .values()
            .any(|entry| match &entry.avatar {
                Avatar::Fetching => true,
                Avatar::Loaded(image) => !image.is_ready() && image.error().is_none(),
                Avatar::Missing => false,
            })
    }

    /// Whether a picture is still decoding, so the sidebar must be drawn
    /// again soon.
    fn decoding(&self) -> bool {
        self.by_repository.values().any(|entry| {
            matches!(&entry.avatar, Avatar::Loaded(image) if !image.is_ready() && image.error().is_none())
        })
    }
}

/// A repository whose picture is wanted.
struct Wanted {
    name: String,
    remote_url: Option<String>,
    /// Where it is on this computer; `None` when the daemon is elsewhere.
    root: Option<PathBuf>,
    remote_name: String,
}

/// Ask for the picture of every repository that has not been asked about,
/// and forget the repositories that are gone. Runs after each inventory
/// read.
pub fn load(app: &mut AppState) {
    let local = app.daemon.identity().is_local();
    let known = &mut app.shell.avatars.by_repository;
    let listed = app.inventory.repositories();
    known.retain(|name, _| listed.iter().any(|repository| repository.name == *name));
    let wanted: Vec<Wanted> = listed
        .iter()
        .filter(|repository| {
            known
                .get(&repository.name)
                .is_none_or(|entry| entry.remote != repository.remote_url)
        })
        .map(|repository| Wanted {
            name: repository.name.clone(),
            remote_url: repository.remote_url.clone(),
            root: local.then(|| PathBuf::from(&repository.root_path)),
            remote_name: repository.remote_name.clone(),
        })
        .collect();
    if wanted.is_empty() {
        return;
    }
    for repository in &wanted {
        known.insert(
            repository.name.clone(),
            Entry {
                remote: repository.remote_url.clone(),
                avatar: Avatar::Fetching,
            },
        );
    }
    os::run(
        app,
        move |host| {
            // Repositories of one account share a picture: fetch it once.
            let mut fetched: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
            wanted
                .into_iter()
                .map(|repository| {
                    let url = github::avatar_url(
                        host,
                        repository.remote_url.as_deref(),
                        repository.root.as_deref(),
                        &repository.remote_name,
                    );
                    let bytes = url.and_then(|url| {
                        fetched
                            .entry(url)
                            .or_insert_with_key(|url| github::fetch_avatar(host, url))
                            .clone()
                    });
                    (repository.name, repository.remote_url, bytes)
                })
                .collect::<Vec<_>>()
        },
        |app, fetched| {
            let Avatars {
                by_repository,
                decoder,
            } = &mut app.shell.avatars;
            for (name, remote, bytes) in fetched {
                // Gone, or asked again for another remote, since this left.
                let Some(entry) = by_repository
                    .get_mut(&name)
                    .filter(|entry| entry.remote == remote)
                else {
                    continue;
                };
                entry.avatar = match bytes {
                    Some(bytes) => Avatar::Loaded(decoder.load(bytes)),
                    None => Avatar::Missing,
                };
            }
        },
    );
}

/// Once per tick: true while a picture is decoding.
#[must_use]
pub fn poll(app: &AppState) -> bool {
    app.shell.avatars.decoding()
}

#[cfg(test)]
mod tests;
