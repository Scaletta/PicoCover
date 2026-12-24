use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context, Result};
use color_quant::NeuQuant;
use image::imageops::{replace, resize, FilterType};
use image::{DynamicImage, ImageBuffer, Rgba};
use pico_cover_core::custom_image::{create_cover, create_icon, FitMode};
use pico_cover_core::regions::{region_order, sibling_candidates, CoverCandidate};
use rayon::prelude::*;
use reqwest::blocking::Client;
use walkdir::WalkDir;

use crate::Config;

#[derive(Default, Clone)]
pub struct ProcessStats {
    pub processed: u32,
    pub saved: u32,
    pub skipped: u32,
    pub not_found: u32,
    pub errors: u32,
    pub skipped_games: Vec<String>,
    /// Games without a cover, each with the reason
    pub failed_games: Vec<String>,
}

enum Outcome {
    Saved,
    AlreadyExists,
    NotFound(String),
}

pub fn process_root(config: &Config, log: impl Fn(String) + Send + Sync) -> Result<ProcessStats> {
    let client = Client::builder()
        .user_agent("pico-cover/0.1")
        .timeout(std::time::Duration::from_secs(config.timeout_secs))
        .build()
        .context("Building HTTP client")?;

    let output_dir = config.root.join("_pico/covers/nds");
    std::fs::create_dir_all(&output_dir).context("Creating output directory")?;

    let stats = Arc::new(Mutex::new(ProcessStats::default()));
    let skipped_games = Arc::new(Mutex::new(Vec::new()));
    let failed_games = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::new(log);
    let client = Arc::new(client);
    let config = Arc::new(config.clone());
    let output_dir = Arc::new(output_dir);
    let skipped_games_clone = Arc::clone(&skipped_games);
    let failed_games_clone = Arc::clone(&failed_games);

    // Collect all NDS files first
    let mut nds_files = Vec::new();
    for entry in WalkDir::new(&config.root)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }

        let path = entry.path();
        if !is_nds(path) {
            continue;
        }

        nds_files.push(path.to_path_buf());
    }

    // Process files in parallel with thread pool sized to CPU cores (or custom count)
    let num_threads = config.threads.unwrap_or_else(num_cpus::get);
    rayon::ThreadPoolBuilder::new()
        .num_threads(num_threads)
        .build()
        .context("Building thread pool")?
        .install(|| {
            nds_files.par_iter().for_each(|path| {
                let game_name = path
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Unknown")
                    .to_string();

                {
                    let mut stats = stats.lock().unwrap();
                    stats.processed += 1;
                }

                match handle_file(path, &output_dir, &config, &client, &log) {
                    Ok(Outcome::Saved) => {
                        let mut stats = stats.lock().unwrap();
                        stats.saved += 1;
                    }
                    Ok(Outcome::AlreadyExists) => {
                        let mut stats = stats.lock().unwrap();
                        stats.skipped += 1;
                        let mut skipped = skipped_games_clone.lock().unwrap();
                        skipped.push(game_name);
                    }
                    Ok(Outcome::NotFound(reason)) => {
                        let mut stats = stats.lock().unwrap();
                        stats.not_found += 1;
                        let mut failed = failed_games_clone.lock().unwrap();
                        failed.push(format!("{game_name} - {reason}"));
                        log(format!("❌ Not found {game_name} - {reason}"));
                    }
                    Err(err) => {
                        let mut stats = stats.lock().unwrap();
                        stats.errors += 1;
                        let mut failed = failed_games_clone.lock().unwrap();
                        failed.push(format!("{game_name} - {err:#}"));
                        log(format!("❌ Error {}: {:#}", path.display(), err));
                    }
                }
            });
        });

    let mut final_stats = stats.lock().unwrap().clone();
    final_stats.skipped_games = skipped_games.lock().unwrap().clone();
    final_stats.failed_games = failed_games.lock().unwrap().clone();
    Ok(final_stats)
}

fn is_nds(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| matches_ignore_ascii_case(ext, "nds"))
        .unwrap_or(false)
}

fn matches_ignore_ascii_case(value: &str, needle: &str) -> bool {
    value.len() == needle.len()
        && value
            .chars()
            .zip(needle.chars())
            .all(|(a, b)| a.eq_ignore_ascii_case(&b))
}

fn handle_file(
    path: &Path,
    output_dir: &Path,
    config: &Config,
    client: &Client,
    log: &Arc<impl Fn(String) + Send + Sync + ?Sized>,
) -> Result<Outcome> {
    let game_code = match read_game_code(path)? {
        Some(code) => code,
        None => {
            return Ok(Outcome::NotFound(
                "no valid game code in the ROM".to_string(),
            ))
        }
    };

    let game_name = path
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or("Unknown");

    let target = output_dir.join(format!("{game_code}.bmp"));
    if target.exists() && !config.overwrite {
        log(format!(
            "⏭ Skipped {} [{}] - already exists",
            game_name, game_code
        ));
        return Ok(Outcome::AlreadyExists);
    }

    let image = match fetch_cover(&game_code, game_name, config, client, log)? {
        Some(img) => img,
        None => {
            return Ok(Outcome::NotFound(format!(
                "no cover available for {game_code}"
            )))
        }
    };

    let bmp_bytes = render_cover_bmp(image).context("rendering BMP")?;
    let mut file = File::create(&target).context("creating output file")?;
    file.write_all(&bmp_bytes).context("writing BMP")?;
    log(format!("💾 Stored {} [{}]", game_name, game_code));
    Ok(Outcome::Saved)
}

fn read_game_code(path: &Path) -> Result<Option<String>> {
    let mut file = File::open(path).context("opening NDS file")?;
    let mut header = [0u8; 16];
    if let Err(err) = file.read_exact(&mut header) {
        if err.kind() == std::io::ErrorKind::UnexpectedEof {
            return Ok(None);
        }
        return Err(err).context("reading NDS header");
    }

    let code_bytes = &header[0x0C..0x10];
    if !code_bytes.iter().all(|b| b.is_ascii_alphanumeric()) {
        return Ok(None);
    }

    let code = String::from_utf8_lossy(code_bytes).to_string();
    Ok(Some(code))
}

/// Look for the cover of this exact game first, then for the same game from another region.
/// Returns an error if nothing was found and some requests failed, since a retry may help then.
fn fetch_cover(
    game_code: &str,
    game_name: &str,
    config: &Config,
    client: &Client,
    log: &Arc<impl Fn(String) + Send + Sync + ?Sized>,
) -> Result<Option<DynamicImage>> {
    let regions = region_order(game_code, &config.regions);
    let exact = regions.iter().map(|region| CoverCandidate {
        region: region.clone(),
        code: game_code.to_string(),
    });
    let mut last_error = None;

    for CoverCandidate { region, code } in exact.chain(sibling_candidates(game_code, &regions)) {
        log(format!("🔍 Checking {game_name} [{code}] - {region}"));
        for template in &config.url_templates {
            let url = template.replace("{region}", &region).replace("{id}", &code);
            match download_image(client, &url) {
                Ok(Some(img)) => {
                    log(format!("✅ Found {game_name} [{code}] - {region}"));
                    return Ok(Some(img));
                }
                Ok(None) => {}
                Err(err) => last_error = Some(err),
            }
        }
    }

    match last_error {
        Some(err) => Err(err.context("downloading cover")),
        None => Ok(None),
    }
}

/// Download an image, or return `None` if the server does not have it
fn download_image(client: &Client, url: &str) -> Result<Option<DynamicImage>> {
    let response = client.get(url).send()?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let bytes = response.error_for_status()?.bytes()?;
    let image = image::load_from_memory(&bytes).with_context(|| format!("reading {url}"))?;
    Ok(Some(image))
}

/// Convert the user's own image to a cover for one ROM file, and optionally to its icon.
/// Pico Launcher looks these up by file name, so they work for romhacks and for any system.
pub fn save_custom_cover(
    root: &Path,
    rom: &Path,
    image: &Path,
    mode: FitMode,
    with_icon: bool,
) -> Result<Vec<PathBuf>> {
    let Some(rom_name) = rom.file_name().and_then(|name| name.to_str()) else {
        bail!("The ROM has no valid file name");
    };
    let image_data = std::fs::read(image).context("reading image")?;

    let mut outputs = vec![("covers", create_cover(&image_data, mode)?)];
    if with_icon {
        outputs.push(("icons", create_icon(&image_data)?));
    }

    let mut saved = Vec::new();
    for (kind, bmp) in outputs {
        let dir = root.join("_pico").join(kind).join("user");
        std::fs::create_dir_all(&dir).context("creating output directory")?;
        let target = dir.join(format!("{rom_name}.bmp"));
        std::fs::write(&target, bmp).context("writing BMP")?;
        saved.push(target);
    }
    Ok(saved)
}

fn render_cover_bmp(image: DynamicImage) -> Result<Vec<u8>> {
    let source = image.to_rgba8();
    let resized = resize(&source, 106, 96, FilterType::Lanczos3);

    let mut canvas: ImageBuffer<Rgba<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(128, 96, Rgba([0, 0, 0, 255]));
    replace(&mut canvas, &resized, 0, 0);

    let rgba_data: Vec<u8> = canvas
        .pixels()
        .flat_map(|p| [p[0], p[1], p[2], p[3]])
        .collect();

    let quantizer = NeuQuant::new(10, 256, &rgba_data);
    let palette = quantizer.color_map_rgb();

    let mut indices = Vec::with_capacity(128 * 96);
    for chunk in rgba_data.chunks(4) {
        indices.push(quantizer.index_of(chunk) as u8);
    }

    Ok(write_paletted_bmp(128, 96, &palette, &indices))
}

fn write_paletted_bmp(width: u32, height: u32, palette: &[u8], indices: &[u8]) -> Vec<u8> {
    let palette_colors = palette.len() / 3;
    let palette_entries = 256usize;

    let row_padding = (4 - (width as usize % 4)) % 4;
    let row_size = width as usize + row_padding;
    let image_size = row_size * height as usize;
    let header_size = 14 + 40 + palette_entries * 4;
    let file_size = header_size + image_size;

    let mut data = Vec::with_capacity(file_size);

    data.extend_from_slice(b"BM");
    data.extend_from_slice(&(file_size as u32).to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&(header_size as u32).to_le_bytes());

    data.extend_from_slice(&40u32.to_le_bytes());
    data.extend_from_slice(&(width as i32).to_le_bytes());
    data.extend_from_slice(&(height as i32).to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&8u16.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&(image_size as u32).to_le_bytes());
    data.extend_from_slice(&0i32.to_le_bytes());
    data.extend_from_slice(&0i32.to_le_bytes());
    data.extend_from_slice(&(palette_entries as u32).to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());

    for idx in 0..palette_entries {
        if idx < palette_colors {
            let base = idx * 3;
            data.push(palette[base + 2]);
            data.push(palette[base + 1]);
            data.push(palette[base]);
        } else {
            data.extend_from_slice(&[0u8, 0u8, 0u8]);
        }
        data.push(0u8);
    }

    let width_usize = width as usize;
    for row in (0..height as usize).rev() {
        let start = row * width_usize;
        let end = start + width_usize;
        data.extend_from_slice(&indices[start..end]);
        if row_padding > 0 {
            data.extend(std::iter::repeat_n(0u8, row_padding));
        }
    }

    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    /// Serve a PNG for the given paths and answer everything else with `other_status`
    fn serve(available: &'static [&'static str], other_status: &'static str) -> String {
        let mut png = std::io::Cursor::new(Vec::new());
        ImageBuffer::from_pixel(20, 20, Rgba([200u8, 0, 0, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let png = png.into_inner();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let request = lines.next().unwrap().unwrap();
                while lines.next().is_some_and(|l| l.is_ok_and(|l| !l.is_empty())) {}
                let path = request.split(' ').nth(1).unwrap();
                let (status, body) = if available.contains(&path) {
                    ("200 OK", png.as_slice())
                } else {
                    (other_status, &[][..])
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(body).unwrap();
            }
        });
        format!("http://{address}/{{region}}/{{id}}")
    }

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("picocover-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn write_rom(root: &Path, name: &str, code: &[u8; 4]) {
        let mut rom = vec![0u8; 512];
        rom[0x0C..0x10].copy_from_slice(code);
        std::fs::write(root.join(name), rom).unwrap();
    }

    fn run(root: &Path, url: String, regions: &[&str]) -> (ProcessStats, Vec<String>) {
        let config = Config {
            root: root.to_path_buf(),
            regions: regions.iter().map(|r| r.to_string()).collect(),
            url_templates: vec![url],
            overwrite: false,
            timeout_secs: 5,
            threads: Some(1),
        };
        let logs = Mutex::new(Vec::new());
        let stats = process_root(&config, |line| logs.lock().unwrap().push(line)).unwrap();
        (stats, logs.into_inner().unwrap())
    }

    #[test]
    fn uses_the_cover_of_another_region_when_the_own_one_is_missing() {
        let root = temp_root("sibling");
        write_rom(&root, "WALL-E.nds", b"ABCS");

        let (stats, _) = run(&root, serve(&["/EN/ABCP"], "404 Not Found"), &[]);

        assert_eq!((stats.saved, stats.not_found, stats.errors), (1, 0, 0));
        assert!(root.join("_pico/covers/nds/ABCS.bmp").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn preferred_region_is_tried_first() {
        let root = temp_root("preferred");
        write_rom(&root, "Game.nds", b"ABCP");

        let url = serve(&["/EN/ABCP", "/FR/ABCP"], "404 Not Found");
        let (_, logs) = run(&root, url, &["FR"]);

        assert!(logs.contains(&"✅ Found Game [ABCP] - FR".to_string()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn games_without_cover_are_listed_with_the_reason() {
        let root = temp_root("missing");
        write_rom(&root, "Unknown.nds", b"ZZZE");
        write_rom(&root, "Homebrew.nds", &[0; 4]);

        let (mut stats, _) = run(&root, serve(&[], "404 Not Found"), &[]);

        stats.failed_games.sort();
        assert_eq!((stats.skipped, stats.not_found, stats.errors), (0, 2, 0));
        assert_eq!(
            stats.failed_games,
            [
                "Homebrew - no valid game code in the ROM",
                "Unknown - no cover available for ZZZE"
            ]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn server_errors_are_not_reported_as_a_missing_cover() {
        let root = temp_root("error");
        write_rom(&root, "Game.nds", b"ABCE");

        let (stats, _) = run(&root, serve(&[], "500 Internal Server Error"), &[]);

        assert_eq!((stats.not_found, stats.errors), (0, 1));
        assert!(stats.failed_games[0].contains("500"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn custom_cover_is_named_after_the_rom_file() {
        let root = temp_root("custom");
        let image = root.join("art.png");
        ImageBuffer::from_pixel(50, 50, Rgba([0u8, 0, 200, 255]))
            .save(&image)
            .unwrap();

        let rom = Path::new("/roms/My Hack.gbc");
        save_custom_cover(&root, rom, &image, FitMode::Fit, true).unwrap();

        let size = |path: &str| image::image_dimensions(root.join(path)).unwrap();
        assert_eq!(size("_pico/covers/user/My Hack.gbc.bmp"), (128, 96));
        assert_eq!(size("_pico/icons/user/My Hack.gbc.bmp"), (32, 32));
        std::fs::remove_dir_all(root).unwrap();
    }
}
