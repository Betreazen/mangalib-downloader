//! Параллельное скачивание страниц по абсолютным URL. Пишет через
//! `OutputStorage` канонические JPEG q95 прямо в папку главы (`NNN.jpg`);
//! не декодировалось — оригинал как есть (fallback, warn).

use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::Semaphore;

use crate::{
    config,
    convert::{detect_ext, to_jpeg},
    error::SourceError,
    http::{self, RetryPolicy},
    package::safe_name,
    source::{ChapterInfo, PageInfo},
    storage::OutputStorage,
};

/// (done, total, message) — как ProgressCb в Python.
pub type ProgressFn<'a> = dyn Fn(usize, usize, &str) + Send + Sync + 'a;

/// ZIP по сигнатуре (comx отдаёт главу архивом, а не списком URL картинок).
pub(crate) fn is_zip(b: &[u8]) -> bool {
    b.starts_with(b"PK\x03\x04")
}

/// Сколько раз перекачать страницу/архив при обрыве тела/усечении.
const BODY_RETRIES: usize = 3;
/// Потолок тела ответа (страница или comx-архив главы): больше гигабайта —
/// не контент, а неадекват сервера; не буферизуем такое в память.
const MAX_BODY_BYTES: u64 = 1024 * 1024 * 1024;
/// Потолок одной распакованной записи архива — защита от zip-бомбы:
/// «страница» манги в сотни МиБ — не страница.
const MAX_ZIP_ENTRY_BYTES: u64 = 64 * 1024 * 1024;

/// Скачать полное тело (страница ИЛИ comx-архив) с проверкой полноты по
/// Content-Length и повторами при обрыве. CDN comx троттлит большие архивы и
/// рвёт соединение до конца («error decoding response body» / короткое тело) —
/// пара повторов иногда прогоняет; если сервер стабильно недодаёт, даём внятную
/// ошибку с советом сменить источник вместо сырого reqwest-текста.
async fn fetch_full_bytes(
    client: &reqwest::Client,
    url: &str,
    headers: Option<&std::collections::HashMap<String, String>>,
    limiter: &http::Limiter,
    policy: &RetryPolicy,
) -> Result<Vec<u8>, SourceError> {
    let mut last = String::new();
    for attempt in 0..BODY_RETRIES {
        let resp = http::request_with_retries(
            client,
            reqwest::Method::GET,
            url,
            None,
            headers,
            Some(limiter),
            policy,
        )
        .await?;
        let expected = resp.content_length();
        // ponytail: лимит по Content-Length; стриминговый счётчик — если
        // встретится сервер, врущий заголовком.
        if expected.is_some_and(|e| e > MAX_BODY_BYTES) {
            return Err(SourceError::Http(
                url.into(),
                format!("тело больше лимита {MAX_BODY_BYTES} байт"),
            ));
        }
        match resp.bytes().await {
            Ok(data) if expected.is_none_or(|exp| data.len() as u64 >= exp) => {
                return Ok(data.to_vec())
            }
            Ok(data) => {
                // Content-Length больше полученного — сервер оборвал раздачу.
                let exp = expected.unwrap_or(0);
                last = format!("получено {} из {exp} байт", data.len());
                tracing::warn!(
                    url,
                    got = data.len(),
                    expected = exp,
                    attempt,
                    "усечённое тело, повтор"
                );
            }
            Err(e) => {
                last = e.to_string();
                tracing::warn!(url, attempt, error = %e, "обрыв тела, повтор");
            }
        }
    }
    Err(SourceError::Http(
        url.into(),
        format!("сервер оборвал загрузку ({last}) — глава слишком большая для CDN, возьмите другой источник"),
    ))
}

fn is_image_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    [".jpg", ".jpeg", ".png", ".webp", ".gif", ".avif"]
        .iter()
        .any(|e| l.ends_with(e))
}

/// Картинки из ZIP-архива по возрастанию имён (страницы главы внутри архива).
/// `.cbr`/RAR не поддержан — такой архив пишется как есть (fallback выше).
pub(crate) fn unzip_images(data: &[u8]) -> Result<Vec<Vec<u8>>, SourceError> {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data))
        .map_err(|e| SourceError::Io(std::io::Error::other(e.to_string())))?;
    let mut names: Vec<String> = (0..zip.len())
        .filter_map(|i| Some(zip.by_index(i).ok()?.name().ok()?.into_owned()))
        .filter(|n| is_image_name(n))
        .collect();
    names.sort();
    let mut out = Vec::with_capacity(names.len());
    for n in &names {
        let mut f = zip
            .by_name(n)
            .map_err(|e| SourceError::Io(std::io::Error::other(e.to_string())))?;
        if f.size() > MAX_ZIP_ENTRY_BYTES {
            return Err(SourceError::Io(std::io::Error::other(format!(
                "запись архива «{n}» больше лимита {MAX_ZIP_ENTRY_BYTES} байт (zip-бомба?)"
            ))));
        }
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        out.push(buf);
    }
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct DownloadOpts {
    pub concurrency: usize,
    pub rate_rps: f64,
    pub retry: RetryPolicy,
}

impl Default for DownloadOpts {
    fn default() -> Self {
        Self {
            concurrency: config::MAX_CONCURRENT_DOWNLOADS,
            rate_rps: config::IMAGE_RATE_RPS,
            retry: RetryPolicy::default(),
        }
    }
}

/// Канонизация страницы: не-JPEG декодируется и кодируется в JPEG q95
/// (оригинал на диск не попадает вовсе — сильнее, чем «удалить после
/// проверки» из ТЗ, гарантия та же). Исходный JPEG остаётся как есть
/// (перекодирование q95 поверх сжатого только портит). Не декодировалось
/// (битые данные / AVIF без фичи `avif`) — оригинал с родным расширением,
/// warn: webview-читалка его всё равно покажет.
async fn canonical_page(index: u32, img: Vec<u8>) -> Result<(String, Vec<u8>), SourceError> {
    let ext = detect_ext(&img);
    if ext == "jpg" {
        return Ok((format!("{index:03}.jpg"), img));
    }
    // Буфер уходит в замыкание и возвращается обратно — без клона мегабайтов
    // на каждую не-JPEG страницу.
    let (jpeg, img) = tokio::task::spawn_blocking(move || {
        let jpeg = to_jpeg(&img, config::CONVERT_QUALITY);
        (jpeg, img)
    })
    .await
    .map_err(|e| SourceError::Io(std::io::Error::other(e.to_string())))?;
    match jpeg {
        // Проверка канона перед записью: непустой буфер с JPEG-заголовком.
        Ok(jpg) if !jpg.is_empty() && detect_ext(&jpg) == "jpg" => {
            Ok((format!("{index:03}.jpg"), jpg))
        }
        // «bin» = не картинка вообще (обфусцированные/шифрованные байты CDN):
        // сохранить такое — значит соврать «глава готова», а читалка потом
        // покажет пустой тайтл. Считаем страницу битой; если такие все —
        // download_chapter_pages провалит главу (saved == 0).
        _ if ext == "bin" => Err(SourceError::Parse(
            format!("страница {index}"),
            "не картинка (сайт отдал нераспознанные байты)".into(),
        )),
        _ => {
            tracing::warn!(index, ext, "страница не декодировалась — сохраняю оригинал");
            Ok((format!("{index:03}.{ext}"), img))
        }
    }
}

/// Качает страницы главы в `chapter_dir` каноническими JPEG (NNN.jpg).
/// Возвращает число обработанных. Лимитер приходит снаружи — один на весь
/// джоб, иначе burst-запас сбрасывался бы на границе каждой главы.
#[allow(clippy::too_many_arguments)]
pub async fn download_chapter_pages(
    client: &reqwest::Client,
    pages: &[PageInfo],
    storage: &dyn OutputStorage,
    chapter_dir: &str,
    opts: &DownloadOpts,
    limiter: &http::Limiter,
    progress: Option<&ProgressFn<'_>>,
) -> Result<usize, SourceError> {
    let sem = Semaphore::new(opts.concurrency.max(1));
    let total = pages.len();
    let done = AtomicUsize::new(0);
    tracing::info!(
        chapter_dir,
        pages = total,
        concurrency = opts.concurrency,
        "скачиваю главу"
    );

    let results = futures::future::join_all(pages.iter().map(|p| {
        let (sem, done) = (&sem, &done);
        async move {
            let _permit = sem.acquire().await.expect("семафор не закрывается");
            let headers = (!p.headers.is_empty()).then_some(&p.headers);
            let data = match fetch_full_bytes(client, &p.url, headers, limiter, &opts.retry).await {
                Ok(d) => d,
                // Запасной адрес страницы (mangadex: узел MD@Home → uploads, D65).
                Err(e) => match &p.fallback {
                    Some(alt) => {
                        tracing::debug!(index = p.index, error = %e, alt, "страница — с запасного адреса");
                        fetch_full_bytes(client, alt, headers, limiter, &opts.retry).await?
                    }
                    None => return Err(e),
                },
            };
            tracing::debug!(index = p.index, bytes = data.len(), url = %p.url, "страница получена");
            if data.is_empty() {
                tracing::warn!(index = p.index, url = %p.url, "пустой ответ, страница пропущена");
            }
            if !data.is_empty() {
                // Обычно одна картинка на страницу; но если пришёл ZIP-архив
                // (comx отдаёт главу архивом) — распаковываем картинки по порядку
                // и раскладываем как отдельные страницы 001..N.
                let images: Vec<(u32, Vec<u8>)> = if is_zip(&data) {
                    let d = data.to_vec();
                    let imgs = tokio::task::spawn_blocking(move || unzip_images(&d))
                        .await
                        .map_err(|e| SourceError::Io(std::io::Error::other(e.to_string())))??;
                    imgs.into_iter()
                        .enumerate()
                        .map(|(k, b)| (k as u32 + 1, b))
                        .collect()
                } else {
                    vec![(p.index, data.to_vec())]
                };
                for (index, img) in images {
                    let (name, body) = canonical_page(index, img).await?;
                    storage.write_page(chapter_dir, &name, &body).await?;
                }
            }
            let n = done.fetch_add(1, Ordering::Relaxed) + 1;
            if let Some(cb) = progress {
                cb(n, total, &format!("Страница {n}/{total}"));
            }
            Ok::<(), SourceError>(())
        }
    }))
    .await;

    // Терпим сбойные страницы: одна битая страница (mangadex иногда отдаёт 404 на
    // отдельной странице — CDN-нода неполная) НЕ должна выбрасывать уже скачанные.
    // Пропускаем битую, сохраняем остальные; главу проваливаем только если не
    // скачалось НИЧЕГО (для comx-архива это всё-или-ничего: 0 картинок).
    let mut failed = 0usize;
    let mut first_err: Option<SourceError> = None;
    for r in results {
        if let Err(e) = r {
            failed += 1;
            tracing::warn!(chapter_dir, error = %e, "страница не скачалась, пропускаю");
            if first_err.is_none() {
                first_err = Some(e);
            }
        }
    }
    let saved = done.load(Ordering::Relaxed);
    if saved == 0 {
        let e = first_err.unwrap_or_else(|| {
            SourceError::Http(
                chapter_dir.to_string(),
                "не скачано ни одной страницы".into(),
            )
        });
        tracing::warn!(chapter_dir, error = %e, "глава не скачалась");
        return Err(e);
    }
    if failed > 0 {
        tracing::warn!(
            chapter_dir,
            saved,
            failed,
            total,
            "глава скачана частично — часть страниц недоступна на CDN"
        );
    }
    tracing::info!(chapter_dir, saved, total, "глава скачана");
    Ok(saved)
}

/// Имя папки главы — порт `chapter_dirname`.
pub fn chapter_dirname(ch: &ChapterInfo) -> String {
    safe_name(&ch.label())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[tokio::test]
    async fn non_image_bytes_fail_instead_of_being_saved() {
        // Обфусцированные байты CDN (inkstory) не должны оседать как .bin —
        // иначе отчёт врёт «готово», а в библиотеке 0 глав.
        let err = canonical_page(1, b"\xaa\xa1\xac\x8b\x70\x20\x08\x3c".to_vec())
            .await
            .expect_err("не картинка — ошибка");
        assert!(err.to_string().contains("не картинка"));
        // Настоящий JPEG проходит как есть.
        let (name, _) = canonical_page(2, b"\xff\xd8\xff\xe0\x00\x10JFIF".to_vec())
            .await
            .expect("jpeg сохраняется");
        assert_eq!(name, "002.jpg");
    }

    fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zw = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts = zip::write::SimpleFileOptions::default();
            for (name, data) in entries {
                zw.start_file(*name, opts).unwrap();
                zw.write_all(data).unwrap();
            }
            zw.finish().unwrap();
        }
        buf
    }

    #[test]
    fn is_zip_detects_signature() {
        assert!(is_zip(b"PK\x03\x04rest"));
        assert!(!is_zip(&[0xff, 0xd8, 0xff])); // JPEG
        assert!(!is_zip(b""));
    }

    #[test]
    fn unzip_extracts_images_sorted_skips_nonimages() {
        // Архив главы: картинки не по порядку + посторонний файл.
        let z = make_zip(&[
            ("002.png", b"two"),
            ("001.jpg", b"one"),
            ("readme.txt", b"skip"),
        ]);
        assert!(is_zip(&z));
        let imgs = unzip_images(&z).unwrap();
        // по возрастанию имён, txt отброшен.
        assert_eq!(imgs, vec![b"one".to_vec(), b"two".to_vec()]);
    }
}
