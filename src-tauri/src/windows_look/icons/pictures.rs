//! The pictures for the page: every icon as it was without NOVA, and as a tile in the look the
//! user is trying out. Drawn by the same code as the real tiles.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::glass::Look;
use super::picture::Picture;
use super::tile::{draw, Logo};

/// Larger than any icon in the preview.
const MOST: usize = 128;
/// Read icons are kept while the user tries things out, then their memory goes back.
const KEPT_FOR: Duration = Duration::from_secs(90);

struct Read {
    plain: Picture,
    logo: Logo,
}

struct Cache {
    read: BTreeMap<String, Option<Arc<Read>>>,
    used: Option<Instant>,
}

static CACHE: Mutex<Cache> = Mutex::new(Cache { read: BTreeMap::new(), used: None });

fn cache() -> MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Forgets what was read; icons may have changed.
pub fn clear() {
    let mut cache = cache();
    cache.read.clear();
    cache.used = None;
}

/// Gives the memory back once nobody has asked for a while.
pub async fn clear_when_idle() {
    loop {
        tokio::time::sleep(KEPT_FOR).await;
        let mut cache = cache();
        if cache.used.is_none_or(|used| used.elapsed() >= KEPT_FOR) {
            cache.read.clear();
            cache.used = None;
            return;
        }
    }
}

/// One icon for the page.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shown {
    pub id: String,
    /// The picture as a data address; none when Windows has nothing to show.
    pub url: Option<String>,
}

pub fn address(picture: &Picture) -> Result<String, String> {
    use base64::Engine;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(picture.png()?)))
}

/// Windows puts icons it only has small into a corner of a large empty picture; on the desktop
/// they are shown in their own size.
fn as_on_the_desktop(picture: &Picture) -> Picture {
    let visible = picture.trimmed();
    let picture = if visible.size * 2 <= picture.size { visible } else { picture.clone() };
    if picture.size > MOST { picture.scaled(MOST) } else { picture }
}

/// The icons as they were without NOVA (`look`: None), or as tiles. `read` gets one picture in
/// full size; it runs on this thread, the drawing on a few.
pub fn show(ids: &[String], look: Option<&Look>, size: usize, read: impl Fn(&str) -> Option<Picture>) -> Result<Vec<Shown>, String> {
    let mut icons = Vec::new();
    for id in ids {
        let known = cache().read.get(id).cloned();
        let icon = known.unwrap_or_else(|| {
            let icon = read(id).map(|picture| Arc::new(Read { plain: as_on_the_desktop(&picture), logo: Logo::new(&picture).light(MOST) }));
            cache().read.insert(id.clone(), icon.clone());
            icon
        });
        icons.push((id, icon));
    }
    cache().used = Some(Instant::now());
    let one = |(id, icon): &(&String, Option<Arc<Read>>)| {
        let picture = icon.as_ref().map(|icon| match look {
            Some(look) => draw(Some(&icon.logo), look, size),
            None => icon.plain.scaled(size),
        });
        Ok(Shown { id: id.to_string(), url: picture.as_ref().map(address).transpose()? })
    };
    // Not on every core: the user may be playing while the page is open.
    let part = icons.len().div_ceil(3).max(1);
    let parts = std::thread::scope(|scope| {
        let drawing: Vec<_> = icons.chunks(part).map(|icons| scope.spawn(move || icons.iter().map(one).collect::<Result<Vec<_>, String>>())).collect();
        drawing.into_iter().map(|part| part.join().unwrap_or_else(|_| Err("Die Vorschau ließ sich nicht zeichnen.".into()))).collect::<Result<Vec<_>, _>>()
    })?;
    Ok(parts.into_iter().flatten().collect())
}

#[cfg(test)]
mod tests {
    use super::super::keep::tests::picture;
    use super::*;
    use std::cell::Cell;

    #[test]
    fn shows_icons_before_and_after_in_their_order() {
        let ids: Vec<String> = (0..7).map(|n| format!("{:016x}", 0xABC_0000 + n)).collect();
        let asked = Cell::new(0);
        let read = |id: &str| {
            asked.set(asked.get() + 1);
            (!id.ends_with('3')).then(picture)
        };
        let before = show(&ids, None, 48, read).unwrap();
        assert_eq!(before.iter().map(|shown| shown.id.clone()).collect::<Vec<_>>(), ids);
        assert_eq!(before.iter().filter(|shown| shown.url.is_none()).count(), 1);
        let after = show(&ids, Some(&Look::default()), 48, read).unwrap();
        assert!(after[0].url != before[0].url && after[0].url.as_ref().unwrap().starts_with("data:image/png;base64,"));
        assert_eq!(asked.get(), 7, "every icon is read once");
    }

    #[test]
    fn a_small_icon_in_a_large_empty_picture_keeps_its_size() {
        let mut large = Picture::new(256);
        for y in 0..48 {
            for x in 0..48 {
                large.over(y * 256 + x, [1.0, 0.0, 0.0], 1.0);
            }
        }
        assert_eq!(as_on_the_desktop(&large).size, 48);
        assert_eq!(as_on_the_desktop(&picture()).size, 32);
    }
}
