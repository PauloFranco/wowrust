//! Disk-cached concurrent image fetcher for addon icons and CurseForge screenshots.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use tokio::sync::Semaphore;

const IMAGE_CONCURRENCY_LIMIT: usize = 8;

#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn cache_filename(url: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in url.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}.img")
}

fn decode_and_resize_rgba(bytes: &[u8], max_dimension: u32) -> Option<(u32, u32, Vec<u8>)> {
    let mut img = image::load_from_memory(bytes).ok()?;
    if max_dimension > 0 && (img.width() > max_dimension || img.height() > max_dimension) {
        img = img.resize(
            max_dimension,
            max_dimension,
            image::imageops::FilterType::Triangle,
        );
    }
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    Some((width, height, rgba.into_raw()))
}

pub async fn fetch_images(
    cache_dir: PathBuf,
    urls: Vec<String>,
    max_dimension: u32,
) -> Vec<DecodedImage> {
    let mut seen = HashSet::new();
    let unique_urls: Vec<String> = urls
        .into_iter()
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty() && (u.starts_with("https://") || u.starts_with("http://")))
        .filter(|u| seen.insert(u.clone()))
        .collect();

    if unique_urls.is_empty() {
        return Vec::new();
    }

    let Ok(client) = Client::builder().timeout(Duration::from_secs(15)).build() else {
        return Vec::new();
    };

    let _ = tokio::fs::create_dir_all(&cache_dir).await;
    let semaphore = Arc::new(Semaphore::new(IMAGE_CONCURRENCY_LIMIT));
    let mut handles = Vec::with_capacity(unique_urls.len());

    for url in unique_urls {
        let sem = Arc::clone(&semaphore);
        let client = client.clone();
        let cache_file = cache_dir.join(cache_filename(&url));

        handles.push(tokio::spawn(async move {
            let Ok(_permit) = sem.acquire_owned().await else {
                return None;
            };

            if let Ok(cached_bytes) = tokio::fs::read(&cache_file).await
                && !cached_bytes.is_empty()
            {
                let decoded = tokio::task::spawn_blocking(move || {
                    decode_and_resize_rgba(&cached_bytes, max_dimension)
                })
                .await
                .ok()
                .flatten();
                if let Some((width, height, rgba)) = decoded {
                    return Some(DecodedImage {
                        url,
                        width,
                        height,
                        rgba,
                    });
                }
            }

            let resp = client.get(&url).send().await.ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let bytes = resp.bytes().await.ok()?.to_vec();
            if bytes.is_empty() {
                return None;
            }

            let bytes_for_decode = bytes.clone();
            let decoded = tokio::task::spawn_blocking(move || {
                decode_and_resize_rgba(&bytes_for_decode, max_dimension)
            })
            .await
            .ok()
            .flatten()?;

            write_cache_atomic(&cache_file, &bytes).await;
            Some(DecodedImage {
                url,
                width: decoded.0,
                height: decoded.1,
                rgba: decoded.2,
            })
        }));
    }

    let mut results = Vec::new();
    for handle in handles {
        if let Ok(Some(item)) = handle.await {
            results.push(item);
        }
    }
    results
}

async fn write_cache_atomic(path: &Path, bytes: &[u8]) {
    let tmp = path.with_extension("tmp");
    if tokio::fs::write(&tmp, bytes).await.is_ok() && tokio::fs::rename(&tmp, path).await.is_err() {
        let _ = tokio::fs::write(path, bytes).await;
        let _ = tokio::fs::remove_file(&tmp).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_filenames_are_deterministic_and_unique() {
        let a = cache_filename("https://media.forgecdn.net/avatars/1.png");
        let b = cache_filename("https://media.forgecdn.net/avatars/2.png");
        assert_ne!(a, b);
        assert_eq!(
            a,
            cache_filename("https://media.forgecdn.net/avatars/1.png")
        );
        assert!(a.ends_with(".img"));
    }
}
