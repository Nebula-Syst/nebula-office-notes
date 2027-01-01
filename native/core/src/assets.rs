//! Pictures and files of the notes, kept beside them as the original does.

use std::fs;
use std::io::{self, BufRead, BufReader, Cursor, Seek};
use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};

use crate::crypto::{self, Key};
use crate::notes::new_id;

/// Wider pictures are shown this wide at first.
const WIDEST: u32 = 600;
/// Files the system opens without running anything.
const SAFE: [&str; 40] = [
    "aac", "avi", "avif", "bmp", "csv", "doc", "docx", "epub", "flac", "gif", "heic", "ico", "jpeg", "jpg", "json", "log", "m4a", "m4v", "md", "mkv", "mov", "mp3", "mp4", "odp", "ods", "odt", "ogg",
    "opus", "pdf", "png", "ppt", "pptx", "rtf", "svg", "tiff", "txt", "wav", "webm", "webp", "xlsx",
];

fn extension(name: &str) -> Option<String> {
    let ext = name.rsplit_once('.')?.1;
    ((1..=8).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| ext.to_ascii_lowercase())
}

pub(crate) fn kind(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "heic" => "image/heic",
        "svg" => "image/svg+xml",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "m4a" => "audio/mp4",
        "flac" => "audio/flac",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "json" => "application/json",
        "zip" => "application/zip",
        "doc" => "application/msword",
        "xls" => "application/vnd.ms-excel",
        "ppt" => "application/vnd.ms-powerpoint",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

/// Where an asset is, if its name is one and not a way out of the folder.
pub fn path(root: &Path, asset: &str) -> Option<PathBuf> {
    let plain = !asset.starts_with('.') && asset.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    plain.then(|| root.join("assets").join(asset))
}

/// The type of an asset, by its name. Those of protected sections are
/// `section.id.type.sealed`.
pub fn extension_of(asset: &str) -> String {
    asset.strip_suffix(".sealed").unwrap_or(asset).rsplit('.').next().unwrap_or("bin").to_owned()
}

/// What is in an asset, or none if it isn't there or can't be opened. `old` is
/// a key its section had before.
pub(crate) fn bytes_with(root: &Path, asset: &str, old: Option<Key>) -> io::Result<Option<Vec<u8>>> {
    let Some(path) = path(root, asset) else { return Ok(None) };
    let bytes = match fs::read(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if !asset.ends_with(".sealed") {
        return Ok(Some(bytes));
    }
    let own = crypto::key(asset.split('.').next().unwrap_or_default());
    Ok(old.into_iter().chain(own).find_map(|key| crypto::open(&key, &bytes)))
}

pub fn bytes(root: &Path, asset: &str) -> io::Result<Vec<u8>> {
    bytes_with(root, asset, None)?.ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// Keeps an asset, encrypted if it is for a protected section. Its name.
pub(crate) fn write(root: &Path, ext: &str, section: Option<&str>, bytes: &[u8]) -> io::Result<String> {
    let folder = root.join("assets");
    fs::create_dir_all(&folder)?;
    let (asset, sealed) = match section {
        Some(section) => {
            let key = crypto::key(section).ok_or(io::ErrorKind::PermissionDenied)?;
            (format!("{section}.{}.{ext}.sealed", new_id('a')), Some(crypto::seal(&key, bytes)?))
        }
        None => (format!("{}.{ext}", new_id('a')), None),
    };
    let path = folder.join(&asset);
    fs::write(&path, sealed.as_deref().unwrap_or(bytes)).inspect_err(|_| {
        // Half a file is of no use to anyone.
        let _ = fs::remove_file(&path);
    })?;
    Ok(asset)
}

/// Copies a file into the notes. Returns the element that shows it: a picture
/// is seen, unless it is attached as a file.
pub fn import(root: &Path, section: Option<&str>, from: &Path, attach: bool) -> io::Result<String> {
    let name = from.file_name().map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned());
    keep(root, section, &name, attach, &fs::read(from)?)
}

/// Keeps something without a file, such as a picture of the clipboard.
pub fn add(root: &Path, section: Option<&str>, name: &str, bytes: &[u8]) -> io::Result<String> {
    keep(root, section, name, false, bytes)
}

fn keep(root: &Path, section: Option<&str>, name: &str, attach: bool, bytes: &[u8]) -> io::Result<String> {
    let ext = extension(name).unwrap_or_else(|| "bin".into());
    let asset = write(root, &ext, section, bytes)?;
    let size = bytes.len();
    let name = name.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;");
    // A picture that can't be shown goes in as a file.
    if let Some((width, _)) = measure(root, &asset).filter(|_| !attach) {
        let style = if width > WIDEST { format!(" style=\"width: {WIDEST}px\"") } else { String::new() };
        return Ok(format!("<img data-asset=\"{asset}\" alt=\"{name}\"{style}>"));
    }
    let kind = kind(&ext);
    let group = kind.split('/').next().filter(|g| matches!(*g, "audio" | "video")).unwrap_or("file");
    Ok(format!("<span class=\"nt-file\" data-asset=\"{asset}\" data-name=\"{name}\" data-size=\"{size}\" data-type=\"{kind}\" data-kind=\"{group}\" contenteditable=\"false\">"))
}

/// Plain files are read as they are needed.
trait Source: BufRead + Seek {}
impl<T: BufRead + Seek> Source for T {}

fn source(root: &Path, asset: &str) -> Option<Box<dyn Source>> {
    Some(if asset.ends_with(".sealed") { Box::new(Cursor::new(bytes(root, asset).ok()?)) } else { Box::new(BufReader::new(fs::File::open(path(root, asset)?).ok()?)) })
}

fn turned(root: &Path, asset: &str) -> Option<(impl ImageDecoder, image::metadata::Orientation)> {
    let mut decoder = ImageReader::new(source(root, asset)?).with_guessed_format().ok()?.into_decoder().ok()?;
    // Phones keep photos lying down and say which way is up.
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    Some((decoder, orientation))
}

/// The size of a picture, without reading it all.
pub fn measure(root: &Path, asset: &str) -> Option<(u32, u32)> {
    use image::metadata::Orientation::{Rotate270, Rotate270FlipH, Rotate90, Rotate90FlipH};
    let (decoder, orientation) = turned(root, asset)?;
    let (w, h) = decoder.dimensions();
    (w > 0 && h > 0).then_some(if matches!(orientation, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) { (h, w) } else { (w, h) })
}

/// A picture, no wider than it will be shown.
pub fn read(root: &Path, asset: &str, width: u32) -> Option<RgbaImage> {
    let (decoder, orientation) = turned(root, asset)?;
    let mut full = DynamicImage::from_decoder(decoder).ok()?;
    full.apply_orientation(orientation);
    let small = if full.width() > width { full.thumbnail(width.max(1), u32::MAX) } else { full };
    Some(small.into_rgba8())
}

/// Copies a file out under its own name, to open it with the system. The
/// second value is false for what could run: that is only to be shown.
pub fn export(root: &Path, asset: &str, name: &str) -> io::Result<(PathBuf, bool)> {
    let bytes = bytes(root, asset)?;
    let folder = std::env::temp_dir().join("nebula-notes").join(asset);
    fs::create_dir_all(&folder)?;
    let name: String = name.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let name = name.trim_matches(['.', ' ']);
    let to = folder.join(if name.is_empty() { asset } else { name });
    fs::write(&to, bytes)?;
    let safe = to.extension().and_then(|e| e.to_str()).is_some_and(|e| SAFE.contains(&e.to_ascii_lowercase().as_str()));
    Ok((to, safe))
}

/// As the original says it.
pub fn size(bytes: u64) -> String {
    let n = bytes as f64;
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..10_240 => format!("{:.1} KB", n / 1024.0),
        10_240..1_048_576 => format!("{:.0} KB", n / 1024.0),
        1_048_576..1_073_741_824 => format!("{:.1} MB", n / 1_048_576.0),
        _ => format!("{:.1} GB", n / 1_073_741_824.0),
    }
}

/// The icon of a file, by its type or its name.
pub fn icon(kind: &str, name: &str) -> &'static str {
    let ext = extension(name).unwrap_or_default();
    match kind.split('/').next() {
        Some("audio") => "audio",
        Some("video") => "video",
        Some("image") => "picture",
        _ if ["pdf", "text", "document", "msword", "sheet", "presentation"].iter().any(|k| kind.contains(k)) => "fileText",
        _ if matches!(&*ext, "pdf" | "doc" | "docx" | "txt" | "md" | "xls" | "xlsx" | "ppt" | "pptx") => "fileText",
        _ => "fileGeneric",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich::{Object, Rich};

    #[test]
    fn keeps_pictures_and_files() {
        let root = std::env::temp_dir().join(format!("notas-{}", new_id('t')));
        let mut png = Vec::new();
        RgbaImage::new(700, 350).write_to(&mut io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let object = |html: &str| {
            let mut r = Rich::parse("<p></p>").unwrap();
            r.insert_object(html, 0);
            // What is written is read back.
            Rich::parse(&r.html()).unwrap().object_at(0).unwrap()
        };
        let Object::Picture { asset, width } = object(&add(&root, None, "Foto \"1\".PNG", &png).unwrap()) else { panic!("a picture") };
        assert_eq!((width, asset.ends_with(".png")), (Some(600.0), true));
        let at = path(&root, &asset).unwrap();
        assert_eq!(measure(&root, &asset), Some((700, 350)));
        assert_eq!(read(&root, &asset, 70).unwrap().dimensions(), (70, 35));

        fs::write(root.join("a & b.pdf"), "x").unwrap();
        let Object::File { asset, name, size, kind } = object(&import(&root, None, &root.join("a & b.pdf"), false).unwrap()) else { panic!("a file") };
        assert_eq!((name.as_str(), size, kind.as_str()), ("a & b.pdf", 1, "application/pdf"));
        let (out, safe) = export(&root, &asset, "../a:b.pdf").unwrap();
        assert!(safe && out.ends_with("_a_b.pdf") && fs::read(&out).unwrap() == b"x");
        assert!(!export(&root, &asset, "a.pdf.exe").unwrap().1);
        fs::remove_dir_all(out.parent().unwrap()).unwrap();

        assert!(matches!(object(&import(&root, None, &at, true).unwrap()), Object::File { .. }));
        // A broken picture is a file, and a file that isn't there is nothing.
        assert!(matches!(object(&add(&root, None, "rota.png", b"no").unwrap()), Object::File { .. }));
        let count = || fs::read_dir(root.join("assets")).unwrap().count();
        let before = count();
        assert!(import(&root, None, &root.join("nada"), false).is_err());
        assert_eq!(count(), before);
        assert!(path(&root, "../library.json").is_none() && path(&root, "a/b").is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn says_sizes_like_the_original() {
        assert_eq!([12, 1536, 20_480, 5_242_880].map(size), ["12 B", "1.5 KB", "20 KB", "5.0 MB"]);
        assert_eq!([icon("video/mp4", ""), icon("", "a.docx"), icon("", "a.zip")], ["video", "fileText", "fileGeneric"]);
    }
}
