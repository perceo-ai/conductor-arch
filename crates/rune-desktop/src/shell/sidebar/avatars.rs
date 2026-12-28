//! The picture beside each repository in the sidebar: the avatar of the
//! GitHub account that owns it, as Electron drew it.
//!
//! The daemon says which GitHub repository each one is, following an `ssh`
//! nickname in its remote, so it is known for a repository on another
//! machine too, and nothing is asked of `git` here. Each owner's picture is
//! fetched once, off the UI thread, and decoded off it too, and every
//! repository of that owner shows it, however late it turns up. Until it is here, and for a repository that is not
//! on GitHub or cannot be reached, the heading shows the repository's first
//! letter.
//!
//! Pictures are kept for the session only. A fetch that fails is not tried
//! again until the app starts again: the inventory is read often, and a
//! computer that is offline would be asked every time.

use std::collections::BTreeMap;
use std::sync::Arc;

use archductor_core::github_remote;
use rune::{Image, ImageCache};

use crate::os::{self, github};
use crate::state::AppState;

/// Where one picture stands.
#[derive(Clone)]
enum Avatar {
    /// Asked for.
    Fetching,
    /// There is none to show.
    Missing,
    /// Here, though it may still be decoding.
    Loaded(Image),
}

struct Entry {
    /// The GitHub repository (`owner/name`) the picture was asked for, so
    /// one that moves is asked again.
    github: Option<String>,
    /// Where its owner's picture is, when it is on GitHub.
    picture: Option<String>,
    avatar: Avatar,
}

/// The pictures of the repositories in the sidebar. Lives at
/// `app.shell.avatars`.
pub struct Avatars {
    by_repository: BTreeMap<String, Entry>,
    /// Every picture asked for, by its address, kept when the repositories
    /// that asked are gone: a repository that turns up later shows its
    /// owner's picture without asking again.
    by_picture: BTreeMap<String, Avatar>,
    /// Decodes off the UI thread. It needs no waker: [`decoding`] is asked
    /// once per tick.
    decoder: ImageCache,
}

impl Default for Avatars {
    fn default() -> Self {
        Self {
            by_repository: BTreeMap::new(),
            by_picture: BTreeMap::new(),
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

/// Ask for the picture of every repository that has not been asked about,
/// and forget the repositories that are gone. Runs after each inventory
/// read. The daemon reports each repository's remote, so nothing is asked
/// of git here, and a repository with no GitHub remote keeps its letter
/// without any work. A picture asked for before, by any repository, is not
/// asked for again.
pub fn load(app: &mut AppState) {
    let Avatars {
        by_repository: known,
        by_picture,
        ..
    } = &mut app.shell.avatars;
    let listed = app.inventory.repositories();
    known.retain(|name, _| listed.iter().any(|repository| repository.name == *name));
    let mut wanted = Vec::new();
    for repository in listed {
        // A daemon from before it said so leaves the remote to go by.
        let on_github = repository.github_repository.clone().or_else(|| {
            repository
                .remote_url
                .as_deref()
                .and_then(github_remote::parse)
        });
        if known
            .get(&repository.name)
            .is_some_and(|entry| entry.github == on_github)
        {
            continue;
        }
        let picture = on_github.as_deref().and_then(github::avatar_url);
        let avatar = match (&picture, &on_github) {
            (Some(url), Some(on_github)) => by_picture
                .entry(url.clone())
                .or_insert_with(|| {
                    wanted.push((url.clone(), on_github.clone()));
                    Avatar::Fetching
                })
                .clone(),
            _ => Avatar::Missing,
        };
        known.insert(
            repository.name.clone(),
            Entry {
                github: on_github,
                picture,
                avatar,
            },
        );
    }
    if wanted.is_empty() {
        return;
    }
    os::run(
        app,
        // Each address once: repositories of one account share a picture.
        move |host| {
            wanted
                .into_iter()
                .map(|(url, on_github)| {
                    let bytes = github::fetch_avatar(host, &url, &on_github);
                    (url, bytes)
                })
                .collect::<Vec<_>>()
        },
        |app, fetched| {
            let Avatars {
                by_repository,
                by_picture,
                decoder,
            } = &mut app.shell.avatars;
            for (url, bytes) in fetched {
                let avatar = match bytes {
                    Some(bytes) => Avatar::Loaded(decoder.load(bytes)),
                    None => Avatar::Missing,
                };
                // Every repository still waiting on it, including ones that
                // turned up since it was asked for. One that has moved to
                // another remote since waits on that remote's picture.
                for entry in by_repository.values_mut().filter(|entry| {
                    entry.picture.as_ref() == Some(&url) && matches!(entry.avatar, Avatar::Fetching)
                }) {
                    entry.avatar = avatar.clone();
                }
                by_picture.insert(url, avatar);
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
