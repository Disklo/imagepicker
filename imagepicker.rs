use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::num::NonZeroU32;
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::SystemTime;

use winit::{
    event::{Event, WindowEvent, KeyEvent},
    event_loop::{ControlFlow, EventLoop},
    window::Window,
    keyboard::{KeyCode, PhysicalKey},
    platform::wayland::WindowAttributesExtWayland,
};
use softbuffer::{AlphaMode, Context, Pixel, Surface};
use image::GenericImageView;
use image::imageops::FilterType;


const PADDING: u32 = 10;

#[derive(Debug, Clone, Copy)]
enum UserEvent {
    ThumbnailLoaded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Action {
    Quit,
    Select,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Top,
    Bottom,
}

#[derive(Debug, Clone)]
struct Config {
    bg_color: u32,
    img_border_color: u32,
    unselected_img_border_color: u32,
    thumb_width: u32,
    thumb_height: u32,
    max_crop_width: u32,
    max_crop_height: u32,
    window_width: u32,
    window_height: u32,
    filter_type: FilterType,
    border_width: u32,
    scrollbar_width: u32,
    scrollbar_thumb_color: u32,
    cache_thumbnails: bool,
    recursive: bool,
    crop_thumbnails: bool,
    lazy_loading: bool,
    max_resident_thumbnails: usize,
    use_embedded_thumbnails: bool,
    sort_order: String,
    sort_direction: String,
    key_map: std::collections::HashMap<KeyCode, Action>,
}

impl Default for Config {
    fn default() -> Self {
        const THUMB_SIZE: u32 = 150;
        const THUMB_HEIGHT: u32 = 112;
        const MAX_CROP_WIDTH: u32 = 1650;
        const MAX_CROP_HEIGHT: u32 = 1232;

        let mut key_map = std::collections::HashMap::new();
        key_map.insert(KeyCode::Escape, Action::Quit);
        key_map.insert(KeyCode::Enter, Action::Select);
        key_map.insert(KeyCode::ArrowLeft, Action::Left);
        key_map.insert(KeyCode::KeyH, Action::Left);
        key_map.insert(KeyCode::ArrowRight, Action::Right);
        key_map.insert(KeyCode::KeyL, Action::Right);
        key_map.insert(KeyCode::ArrowUp, Action::Up);
        key_map.insert(KeyCode::KeyK, Action::Up);
        key_map.insert(KeyCode::ArrowDown, Action::Down);
        key_map.insert(KeyCode::KeyJ, Action::Down);
        key_map.insert(KeyCode::PageDown, Action::PageDown);
        key_map.insert(KeyCode::PageUp, Action::PageUp);
        key_map.insert(KeyCode::Home, Action::Top);
        key_map.insert(KeyCode::KeyG, Action::Bottom);
        key_map.insert(KeyCode::End, Action::Bottom);

        Self {
            bg_color: 0xE63C3836,
            img_border_color: 0xFFFFC300,
            unselected_img_border_color: 0x00000000,
            thumb_width: THUMB_SIZE,
            thumb_height: THUMB_HEIGHT,
            max_crop_width: MAX_CROP_WIDTH,
            max_crop_height: MAX_CROP_HEIGHT,
            window_width: 1740,
            window_height: 1000,
            filter_type: FilterType::Lanczos3,
            border_width: 2,
            scrollbar_width: 10,
            scrollbar_thumb_color: 0xFFBDAE93,
            cache_thumbnails: true,
            recursive: false,
            crop_thumbnails: true,
            lazy_loading: true,
            max_resident_thumbnails: 1024,
            use_embedded_thumbnails: true,
            sort_order: "modified".to_string(),
            sort_direction: "asc".to_string(),
            key_map,
        }
    }
}

fn parse_hex_color(hex: &str) -> Option<u32> {
    if hex.len() != 8 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok().map(|c| {

        let rr = (c >> 24) & 0xFF;
        let gg = (c >> 16) & 0xFF;
        let bb = (c >> 8) & 0xFF;
        let aa = c & 0xFF;
        (aa << 24) | (rr << 16) | (gg << 8) | bb
    })
}

fn parse_key_code(s: &str) -> Option<KeyCode> {
    match s.to_lowercase().as_str() {
        "esc" | "escape" => Some(KeyCode::Escape),
        "enter" | "return" => Some(KeyCode::Enter),
        "left" | "arrowleft" => Some(KeyCode::ArrowLeft),
        "right" | "arrowright" => Some(KeyCode::ArrowRight),
        "up" | "arrowup" => Some(KeyCode::ArrowUp),
        "down" | "arrowdown" => Some(KeyCode::ArrowDown),
        "home" => Some(KeyCode::Home),
        "pageup" | "pgup" => Some(KeyCode::PageUp),
        "pagedown" | "pgdn" => Some(KeyCode::PageDown),
        "end" => Some(KeyCode::End),
        "space" => Some(KeyCode::Space),
        "backspace" => Some(KeyCode::Backspace),
        "tab" => Some(KeyCode::Tab),

        s if s.len() == 1 => {
             let c = s.chars().next().unwrap();
             match c {
                 'a' => Some(KeyCode::KeyA),
                 'b' => Some(KeyCode::KeyB),
                 'c' => Some(KeyCode::KeyC),
                 'd' => Some(KeyCode::KeyD),
                 'e' => Some(KeyCode::KeyE),
                 'f' => Some(KeyCode::KeyF),
                 'g' => Some(KeyCode::KeyG),
                 'h' => Some(KeyCode::KeyH),
                 'i' => Some(KeyCode::KeyI),
                 'j' => Some(KeyCode::KeyJ),
                 'k' => Some(KeyCode::KeyK),
                 'l' => Some(KeyCode::KeyL),
                 'm' => Some(KeyCode::KeyM),
                 'n' => Some(KeyCode::KeyN),
                 'o' => Some(KeyCode::KeyO),
                 'p' => Some(KeyCode::KeyP),
                 'q' => Some(KeyCode::KeyQ),
                 'r' => Some(KeyCode::KeyR),
                 's' => Some(KeyCode::KeyS),
                 't' => Some(KeyCode::KeyT),
                 'u' => Some(KeyCode::KeyU),
                 'v' => Some(KeyCode::KeyV),
                 'w' => Some(KeyCode::KeyW),
                 'x' => Some(KeyCode::KeyX),
                 'y' => Some(KeyCode::KeyY),
                 'z' => Some(KeyCode::KeyZ),
                 '0' => Some(KeyCode::Digit0),
                 '1' => Some(KeyCode::Digit1),
                 '2' => Some(KeyCode::Digit2),
                 '3' => Some(KeyCode::Digit3),
                 '4' => Some(KeyCode::Digit4),
                 '5' => Some(KeyCode::Digit5),
                 '6' => Some(KeyCode::Digit6),
                 '7' => Some(KeyCode::Digit7),
                 '8' => Some(KeyCode::Digit8),
                 '9' => Some(KeyCode::Digit9),
                 _ => None,
             }
        }
        _ => None,
    }
}

fn get_config_path() -> Option<PathBuf> {
    if let Some(home) = env::var_os("HOME") {
        Some(Path::new(&home).join(".config/imagepicker/imagepicker.conf"))
    } else {
        None
    }
}

fn write_default_config() {
    if let Some(config_path) = get_config_path() {
        if let Some(parent) = config_path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let default_conf = r#"# ImagePicker Configuration
# Colors in RRGGBBAA format

# Background color
bg_color = 3C3836E6

# Border color for selected image
img_border_color = FFC300FF

# Border color for unselected images (transparent by default)
unselected_img_border_color = 00000000

# Thumbnail dimensions
thumb_width = 150
thumb_height = 112

# Maximum size to scale image down to before cropping for thumbnail
# Larger values = better quality but slower loading
max_crop_width = 1650
max_crop_height = 1232

# Window dimensions
window_width = 1740
window_height = 1000

# Scaling filter: nearest, triangle, catmullrom, gaussian, lanczos3
filter_type = lanczos3

# UI dimensions
border_width = 2
scrollbar_width = 10
scrollbar_thumb_color = BDAE93FF

# Caching
cache_thumbnails = true

# Lazy loading: only decode thumbnails near the visible area
lazy_loading = true
# Maximum number of thumbnails held in memory (visible area is never evicted)
max_resident_thumbnails = 1024

# Features
recursive = false
crop_thumbnails = true
# Use embedded EXIF thumbnails in JPEGs when available (faster; may be stale after editing the image)
use_embedded_thumbnails = true
# Sort order: name, modified, created
sort_order = modified
# Sort direction: asc, desc
sort_direction = asc

# Keybindings
# Format: key_action = key1, key2, ...
key_quit = Escape, q
key_select = Enter
key_left = ArrowLeft, h
key_right = ArrowRight, l
key_up = ArrowUp, k
key_down = ArrowDown, j
key_top = Home
key_bottom = End, g
key_pageup = PageUp
key_pagedown = PageDown
"#;
        if let Err(e) = fs::write(&config_path, default_conf) {
            eprintln!("Failed to write config file to {}: {}", config_path.display(), e);
        } else {
            println!("Created default configuration at {}", config_path.display());
        }
    } else {
        eprintln!("Could not determine config path (HOME not set)");
    }
}

fn load_config() -> Config {
    let mut config = Config::default();
    
    if let Some(config_path) = get_config_path() {
        if !config_path.exists() {
            write_default_config();
        }
        
        if let Ok(content) = fs::read_to_string(config_path) {
            for line in content.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                
                if let Some((key, value)) = line.split_once('=') {
                    let key = key.trim();
                    let value = value.trim();
                    
                    match key {
                        "bg_color" => {
                            if let Some(color) = parse_hex_color(value) {
                                config.bg_color = color;
                            }
                        }
                        "img_border_color" => {
                            if let Some(color) = parse_hex_color(value) {
                                config.img_border_color = color;
                            }
                        }
                        "unselected_img_border_color" => {
                            if let Some(color) = parse_hex_color(value) {
                                config.unselected_img_border_color = color;
                            }
                        }
                        "thumb_width" => {
                            if let Ok(width) = value.parse() {
                                config.thumb_width = width;
                            }
                        }
                        "thumb_height" => {
                            if let Ok(height) = value.parse() {
                                config.thumb_height = height;
                            }
                        }
                        "max_crop_width" => {
                            if let Ok(width) = value.parse() {
                                config.max_crop_width = width;
                            }
                        }
                        "max_crop_height" => {
                            if let Ok(height) = value.parse() {
                                config.max_crop_height = height;
                            }
                        }
                        "window_width" => {
                            if let Ok(width) = value.parse() {
                                config.window_width = width;
                            }
                        }
                        "window_height" => {
                            if let Ok(height) = value.parse() {
                                config.window_height = height;
                            }
                        }
                        "filter_type" => {
                            config.filter_type = match value.to_lowercase().as_str() {
                                "nearest" => FilterType::Nearest,
                                "triangle" => FilterType::Triangle,
                                "catmullrom" => FilterType::CatmullRom,
                                "gaussian" => FilterType::Gaussian,
                                "lanczos3" => FilterType::Lanczos3,
                                _ => config.filter_type,
                            };
                        }
                        "border_width" => {
                            if let Ok(width) = value.parse() {
                                config.border_width = width;
                            }
                        }
                        "scrollbar_width" => {
                            if let Ok(width) = value.parse() {
                                config.scrollbar_width = width;
                            }
                        }
                        "scrollbar_thumb_color" => {
                            if let Some(color) = parse_hex_color(value) {
                                config.scrollbar_thumb_color = color;
                            }
                        }
                        "cache_thumbnails" => {
                            config.cache_thumbnails = value.parse().unwrap_or(false);
                        }
                        "recursive" => {
                            config.recursive = value.parse().unwrap_or(false);
                        }
                        "crop_thumbnails" => {
                            config.crop_thumbnails = value.parse().unwrap_or(true);
                        }
                        "lazy_loading" => {
                            config.lazy_loading = value.parse().unwrap_or(true);
                        }
                        "max_resident_thumbnails" => {
                            if let Ok(n) = value.parse() {
                                config.max_resident_thumbnails = n;
                            }
                        }
                        "use_embedded_thumbnails" => {
                            config.use_embedded_thumbnails = value.parse().unwrap_or(true);
                        }
                        "sort_order" => {
                            config.sort_order = value.to_string();
                        }
                        "sort_direction" => {
                            config.sort_direction = value.to_lowercase();
                        }
                        k if k.starts_with("key_") => {
                            let action = match k {
                                "key_quit" => Some(Action::Quit),
                                "key_select" => Some(Action::Select),
                                "key_left" => Some(Action::Left),
                                "key_right" => Some(Action::Right),
                                "key_up" => Some(Action::Up),
                                "key_down" => Some(Action::Down),
                                "key_top" => Some(Action::Top),
                                "key_bottom" => Some(Action::Bottom),
                                "key_pageup" => Some(Action::PageUp),
                                "key_pagedown" => Some(Action::PageDown),
                                _ => None,
                            };
                            
                            if let Some(act) = action {

                                config.key_map.retain(|_, v| *v != act);
                                
                                for part in value.split(',') {
                                    let part = part.trim();
                                    if let Some(code) = parse_key_code(part) {
                                        config.key_map.insert(code, act);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    
    config
}

struct ImageEntry {
    path: PathBuf,
    thumbnail: Option<Arc<Vec<u32>>>,
}

struct LoadScheduler {
    state: Mutex<LoadState>,
    work_available: Condvar,
}

struct LoadState {
    queue: VecDeque<usize>,
    needed: HashSet<usize>,
    in_flight: HashSet<usize>,
}

impl LoadScheduler {
    fn new() -> Self {
        Self {
            state: Mutex::new(LoadState {
                queue: VecDeque::new(),
                needed: HashSet::new(),
                in_flight: HashSet::new(),
            }),
            work_available: Condvar::new(),
        }
    }

    fn set_needed(&self, needed: &[usize], loaded: &HashSet<usize>) {
        let mut state = self.state.lock().unwrap();
        state.needed = needed.iter().copied().collect();
        state.queue = needed
            .iter()
            .copied()
            .filter(|i| !state.in_flight.contains(i) && !loaded.contains(i))
            .collect();
        self.work_available.notify_all();
    }

    fn take_work(&self) -> usize {
        let mut state = self.state.lock().unwrap();
        loop {
            while let Some(i) = state.queue.pop_front() {
                if state.needed.contains(&i) && !state.in_flight.contains(&i) {
                    state.in_flight.insert(i);
                    return i;
                }
            }
            state = self.work_available.wait(state).unwrap();
        }
    }

    fn finish(&self, i: usize) {
        self.state.lock().unwrap().in_flight.remove(&i);
    }
}

fn needed_range(total: usize, cols: usize, window_height: u32, scroll_offset_y: i32, config: &Config) -> (usize, usize) {
    let rows = ((total + cols - 1) / cols) as i32;
    let item_h = (config.thumb_height + PADDING) as i32;
    let first_row = ((scroll_offset_y + PADDING as i32 - config.thumb_height as i32).div_euclid(item_h) + 1).clamp(0, rows - 1);
    let last_row = ((scroll_offset_y + window_height as i32 - PADDING as i32 - 1).div_euclid(item_h)).clamp(0, rows - 1);
    let margin = 3;
    let start_row = (first_row - margin).max(0);
    let end_row = (last_row + margin).min(rows - 1);
    (start_row as usize * cols, (((end_row + 1) as usize) * cols).min(total))
}

fn page_move(selected: usize, len: usize, page_size: usize, down: bool) -> usize {
    if down {
        (selected + page_size).min(len - 1)
    } else {
        selected.saturating_sub(page_size)
    }
}

fn update_needed(scheduler: &LoadScheduler, images: &Mutex<Vec<ImageEntry>>, config: &Config, cols: usize, window_height: u32, scroll_offset_y: i32) {
    if !config.lazy_loading {
        return;
    }
    let total = images.lock().unwrap().len();
    if total == 0 {
        return;
    }

    let (start_idx, end_idx) = needed_range(total, cols, window_height, scroll_offset_y, config);
    let needed: Vec<usize> = (start_idx..end_idx).collect();
    let needed_set: HashSet<usize> = needed.iter().copied().collect();

    let loaded: HashSet<usize> = {
        let imgs = images.lock().unwrap();
        imgs.iter().enumerate().filter(|(_, e)| e.thumbnail.is_some()).map(|(i, _)| i).collect()
    };

    if loaded.len() > config.max_resident_thumbnails {
        let mut candidates: Vec<usize> = loaded.iter().copied().filter(|i| !needed_set.contains(i)).collect();
        let distance = |i: usize| if i < start_idx { start_idx - i } else if i >= end_idx { i - end_idx + 1 } else { 0 };
        candidates.sort_by_key(|&i| std::cmp::Reverse(distance(i)));
        let mut count = loaded.len();
        let mut imgs = images.lock().unwrap();
        for idx in candidates {
            if count <= config.max_resident_thumbnails {
                break;
            }
            imgs[idx].thumbnail = None;
            count -= 1;
        }
    }

    scheduler.set_needed(&needed, &loaded);
}

fn fnv1a(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in data {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn filter_type_str(filter_type: FilterType) -> &'static str {
    match filter_type {
        FilterType::Nearest => "nearest",
        FilterType::Triangle => "triangle",
        FilterType::CatmullRom => "catmullrom",
        FilterType::Gaussian => "gaussian",
        FilterType::Lanczos3 => "lanczos3",
    }
}

fn load_thumbnail(path: &Path, config: &Config) -> Option<Vec<u32>> {
    let metadata = fs::metadata(path).ok()?;
    let mtime = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH)
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let size = metadata.len();

    if config.cache_thumbnails {
        let cache_dir = if let Ok(xdg_cache) = env::var("XDG_CACHE_HOME") {
            PathBuf::from(xdg_cache).join("imagepicker")
        } else if let Some(home) = env::var_os("HOME") {
            Path::new(&home).join(".cache/imagepicker")
        } else {
             return generate_thumbnail(path, config);
        };
        
        let _ = fs::create_dir_all(&cache_dir);
        
        let filter_str = filter_type_str(config.filter_type);
        


        let mut hasher_input = Vec::new();
        hasher_input.extend_from_slice(path.to_string_lossy().as_bytes());
        hasher_input.extend_from_slice(&mtime.to_le_bytes());
        hasher_input.extend_from_slice(&size.to_le_bytes());
        
        let config_str = format!("{}_{}_{}_{}_{}_{}_2_{}", config.thumb_width, config.thumb_height, config.max_crop_width, config.max_crop_height, filter_str, config.crop_thumbnails, config.use_embedded_thumbnails);
        hasher_input.extend_from_slice(config_str.as_bytes());
        
        let hash = fnv1a(&hasher_input);
        let cache_filename = format!("{:x}.bin", hash);
        let cache_path = cache_dir.join(cache_filename);
        
        if cache_path.exists() {
             if let Ok(data) = fs::read(&cache_path) {
                if data.len() == (config.thumb_width as usize * config.thumb_height as usize * 4) {
                    let mut pixels = Vec::with_capacity(data.len() / 4);
                    for chunk in data.chunks(4) {
                        if chunk.len() == 4 {
                            let p = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                            pixels.push(p);
                        } else {
                            break;
                        }
                    }
                    if pixels.len() == (config.thumb_width * config.thumb_height) as usize {
                        return Some(pixels);
                    }
                }
            }
        }
            

        if let Some(pixels) = generate_thumbnail(path, config) {
            let mut data = Vec::with_capacity(pixels.len() * 4);
            for &p in &pixels {
                data.extend_from_slice(&p.to_le_bytes());
            }
            let _ = fs::write(&cache_path, data);
            return Some(pixels);
        }
    } else {
        return generate_thumbnail(path, config);
    }
    
    None
}

fn exif_thumbnail_bytes(data: &[u8]) -> Option<&[u8]> {
    fn u16_at(data: &[u8], at: usize, big_endian: bool) -> Option<u16> {
        let b = data.get(at..at + 2)?;
        Some(if big_endian { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) })
    }
    fn u32_at(data: &[u8], at: usize, big_endian: bool) -> Option<u32> {
        let b = data.get(at..at + 4)?;
        Some(if big_endian { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) })
    }

    if data.len() < 4 || &data[0..2] != b"\xFF\xD8" {
        return None;
    }
    let mut pos = 2;
    while pos + 4 <= data.len() {
        if data[pos] != 0xFF {
            return None;
        }
        let marker = data[pos + 1];
        if marker == 0xDA {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD9).contains(&marker) {
            pos += 2;
            continue;
        }
        let len = u16_at(data, pos + 2, true)? as usize;
        if len < 2 {
            return None;
        }
        let seg_end = pos + 2 + len;
        if seg_end > data.len() {
            return None;
        }
        let payload = &data[pos + 4..seg_end];
        if marker == 0xE1 && payload.len() >= 6 && &payload[0..6] == b"Exif\0\0" {
            let tiff = &payload[6..];
            if tiff.len() < 8 {
                return None;
            }
            let big_endian = match &tiff[0..2] {
                b"MM" => true,
                b"II" => false,
                _ => return None,
            };
            if u16_at(tiff, 2, big_endian)? != 42 {
                return None;
            }
            let mut ifd_off = u32_at(tiff, 4, big_endian)? as usize;
            for _ in 0..2 {
                let count = u16_at(tiff, ifd_off, big_endian)? as usize;
                let entries = ifd_off + 2;
                let (mut thumb_off, mut thumb_len) = (None, None);
                for i in 0..count {
                    let e = entries + i * 12;
                    let tag = u16_at(tiff, e, big_endian)?;
                    let value = match u16_at(tiff, e + 2, big_endian)? {
                        3 => u16_at(tiff, e + 8, big_endian)? as u32,
                        4 => u32_at(tiff, e + 8, big_endian)?,
                        _ => continue,
                    };
                    if tag == 0x0201 {
                        thumb_off = Some(value as usize);
                    } else if tag == 0x0202 {
                        thumb_len = Some(value as usize);
                    }
                }
                if thumb_off.is_some() || thumb_len.is_some() {
                    return match (thumb_off, thumb_len) {
                        (Some(off), Some(len)) => tiff.get(off..off + len),
                        _ => None,
                    };
                }
                ifd_off = u32_at(tiff, entries + count * 12, big_endian)? as usize;
                if ifd_off == 0 {
                    return None;
                }
            }
            return None;
        }
        pos = seg_end;
    }
    None
}

fn embedded_jpeg_thumbnail(path: &Path, config: &Config) -> Option<image::DynamicImage> {
    use std::io::Read;

    let is_jpeg = path.extension().map_or(false, |e| matches!(e.to_string_lossy().to_lowercase().as_str(), "jpg" | "jpeg"));
    if !is_jpeg {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut data = vec![0u8; 262144];
    let n = file.read(&mut data).ok()?;
    data.truncate(n);
    let thumb = exif_thumbnail_bytes(&data)?;
    let img = image::load_from_memory_with_format(thumb, image::ImageFormat::Jpeg).ok()?;
    let (w, h) = img.dimensions();
    if w < config.thumb_width || h < config.thumb_height {
        return None;
    }
    Some(img)
}

fn generate_thumbnail(path: &Path, config: &Config) -> Option<Vec<u32>> {

    let decode_full = |path: &Path| -> Option<image::DynamicImage> {
        let file = std::fs::File::open(path).ok()?;
        let reader = std::io::BufReader::new(file);
        image::load(reader, image::ImageFormat::from_path(path).ok()?).ok()
    };
    let img = if config.use_embedded_thumbnails {
        embedded_jpeg_thumbnail(path, config).or_else(|| decode_full(path))?
    } else {
        decode_full(path)?
    };
    let (img_width, img_height) = img.dimensions();
    
    let thumb = if config.crop_thumbnails {
        let target_ratio = config.thumb_width as f32 / config.thumb_height as f32;
        let img_ratio = img_width as f32 / img_height as f32;
        

        let (crop_width, crop_height) = if img_ratio > target_ratio {

            let crop_height = img_height.min(config.max_crop_height);
            let crop_width = (crop_height as f32 * target_ratio).round() as u32;
            (crop_width.min(img_width), crop_height)
        } else {

            let crop_width = img_width.min(config.max_crop_width);
            let crop_height = (crop_width as f32 / target_ratio).round() as u32;
            (crop_width, crop_height.min(img_height))
        };
        

        let x = (img_width.saturating_sub(crop_width)) / 2;
        let y = (img_height.saturating_sub(crop_height)) / 2;
        
        let cropped = image::imageops::crop_imm(&img, x, y, crop_width, crop_height).to_image();

        let smooth = matches!(config.filter_type, FilterType::Lanczos3 | FilterType::CatmullRom | FilterType::Gaussian);
        if smooth && (crop_width > config.thumb_width * 2 || crop_height > config.thumb_height * 2) {
            let prescaled = image::imageops::resize(
                &cropped,
                config.thumb_width * 2,
                config.thumb_height * 2,
                FilterType::Triangle
            );
            image::imageops::resize(
                &prescaled,
                config.thumb_width,
                config.thumb_height,
                config.filter_type
            )
        } else {
            image::imageops::resize(
                &cropped,
                config.thumb_width,
                config.thumb_height,
                config.filter_type
            )
        }
    } else {

        let smooth = matches!(config.filter_type, FilterType::Lanczos3 | FilterType::CatmullRom | FilterType::Gaussian);
        let thumb = if smooth && (img_width > config.thumb_width * 4 || img_height > config.thumb_height * 4) {
            let prescaled = image::imageops::resize(
                &img,
                config.thumb_width * 4,
                config.thumb_height * 4,
                FilterType::Triangle
            );
            image::imageops::resize(
                &prescaled,
                config.thumb_width,
                config.thumb_height,
                config.filter_type
            )
        } else {
            image::imageops::resize(
                &img,
                config.thumb_width,
                config.thumb_height,
                config.filter_type
            )
        };
        
        let (tw, th) = thumb.dimensions();
        if tw != config.thumb_width || th != config.thumb_height {
             let mut bg = image::ImageBuffer::from_pixel(config.thumb_width, config.thumb_height, image::Rgba([0, 0, 0, 0]));
             let x = (config.thumb_width - tw) / 2;
             let y = (config.thumb_height - th) / 2;
             image::imageops::overlay(&mut bg, &thumb, x as i64, y as i64);
             bg
        } else {
            thumb
        }
    };
    

    let pixels: Vec<u32> = thumb.pixels()
        .map(|pixel| {
            ((pixel[3] as u32) << 24)
                | ((pixel[0] as u32) << 16)
                | ((pixel[1] as u32) << 8)
                | (pixel[2] as u32)
        })
        .collect();
    
    Some(pixels)
}

fn collect_image_paths(folder: &Path, config: &Config) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut dirs_to_visit = vec![folder.to_path_buf()];

    while let Some(current_dir) = dirs_to_visit.pop() {
        if let Ok(entries) = fs::read_dir(&current_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    if let Some(ext) = path.extension() {
                        let ext = ext.to_string_lossy().to_lowercase();
                        if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp") {
                            paths.push(path);
                        }
                    }
                } else if config.recursive && path.is_dir() {
                    dirs_to_visit.push(path);
                }
            }
        }
    }

    let asc = config.sort_direction != "desc";

    match config.sort_order.as_str() {
        "modified" => {
            paths.sort_by(|a, b| {
                let time_a = fs::metadata(a).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                let time_b = fs::metadata(b).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                if asc { time_a.cmp(&time_b) } else { time_b.cmp(&time_a) }
            });
        }
        "created" => {
            paths.sort_by(|a, b| {
                let time_a = fs::metadata(a).and_then(|m| m.created()).unwrap_or(SystemTime::UNIX_EPOCH);
                let time_b = fs::metadata(b).and_then(|m| m.created()).unwrap_or(SystemTime::UNIX_EPOCH);
                if asc { time_a.cmp(&time_b) } else { time_b.cmp(&time_a) }
            });
        }
        _ => {

            paths.sort();
            if !asc {
                paths.reverse();
            }
        }
    }
    
    paths
}

fn premultiply(argb: u32) -> u32 {
    let a = (argb >> 24) & 0xFF;
    if a == 0xFF {
        return argb;
    }
    let r = ((argb >> 16) & 0xFF) * a / 255;
    let g = ((argb >> 8) & 0xFF) * a / 255;
    let b = (argb & 0xFF) * a / 255;
    (a << 24) | (r << 16) | (g << 8) | b
}

fn alpha_blend(over: u32, under: u32) -> u32 {
    let over_a = (over >> 24) & 0xFF;
    if over_a == 255 {
        return over;
    }
    if over_a == 0 {
        return under;
    }

    let inv_over_a = 255 - over_a;
    let under_a = (under >> 24) & 0xFF;
    let out_a = over_a + (under_a * inv_over_a) / 255;
    let out_r = ((over >> 16) & 0xFF) + (((under >> 16) & 0xFF) * inv_over_a) / 255;
    let out_g = ((over >> 8) & 0xFF) + (((under >> 8) & 0xFF) * inv_over_a) / 255;
    let out_b = (over & 0xFF) + ((under & 0xFF) * inv_over_a) / 255;

    (out_a << 24) | (out_r << 16) | (out_g << 8) | out_b
}

fn to_pixel(argb: u32) -> Pixel {
    Pixel::new_rgba(
        ((argb >> 16) & 0xFF) as u8,
        ((argb >> 8) & 0xFF) as u8,
        (argb & 0xFF) as u8,
        ((argb >> 24) & 0xFF) as u8,
    )
}

fn from_pixel(pixel: Pixel) -> u32 {
    ((pixel.a as u32) << 24) | ((pixel.r as u32) << 16) | ((pixel.g as u32) << 8) | (pixel.b as u32)
}

fn draw_frame(buffer: &mut [Pixel], stride: u32, width: u32, height: u32, thumbnails: &[Option<Arc<Vec<u32>>>], selected: usize, config: &Config, scroll_offset_y: i32, cols: usize) {

    buffer.fill(to_pixel(premultiply(config.bg_color)));
    
    let rows = (thumbnails.len() + cols - 1) / cols;

    let item_full_height = config.thumb_height + PADDING;
    let total_content_height = (rows as u32) * item_full_height + PADDING;

    let effective_window_height_for_content = height.saturating_sub(2 * PADDING);
    let max_scroll = (total_content_height as i32).saturating_sub(effective_window_height_for_content as i32).max(0);

    let available_width = if max_scroll > 0 { width.saturating_sub(config.scrollbar_width) } else { width };

    let horizontal_gap = (available_width - (cols as u32 * config.thumb_width)) / ((cols + 1) as u32);
    let inter_horizontal_gap = horizontal_gap;

    let total_grid_width = (cols as u32) * config.thumb_width + ((cols as u32).saturating_sub(1)) * inter_horizontal_gap;

    let content_left = ((available_width.saturating_sub(total_grid_width)) / 2) as i32;
    let content_top = PADDING as i32;
    let content_right = content_left + total_grid_width as i32;
    let content_bottom = height as i32 - PADDING as i32;

    let selected_border = premultiply(config.img_border_color);
    let unselected_border = premultiply(config.unselected_img_border_color);

    for (idx, thumbnail_entry) in thumbnails.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;

        let img_relative_x = col as i32 * (config.thumb_width as i32 + inter_horizontal_gap as i32);
        let img_relative_y = row as i32 * (config.thumb_height as i32 + PADDING as i32) - scroll_offset_y;

        let img_drawing_x = content_left + img_relative_x;
        let img_drawing_y = content_top + img_relative_y;


        if img_drawing_x + config.thumb_width as i32 <= content_left || img_drawing_x >= content_right ||
           img_drawing_y + config.thumb_height as i32 <= content_top || img_drawing_y >= content_bottom {
            continue;
        }



        let clip_thumb_x1 = 0.max(content_left - img_drawing_x);
        let clip_thumb_y1 = 0.max(content_top - img_drawing_y);
        let clip_thumb_x2 = (config.thumb_width as i32).min(content_right - img_drawing_x);
        let clip_thumb_y2 = (config.thumb_height as i32).min(content_bottom - img_drawing_y);


        let screen_draw_start_x = img_drawing_x.max(content_left) as u32;
        let screen_draw_start_y = img_drawing_y.max(content_top) as u32;


        let border_color = if idx == selected {
            selected_border
        } else {
            unselected_border
        };


        if (border_color >> 24) & 0xFF > 0 {
            let border_full_pixel_width = config.thumb_width + 2 * config.border_width;
            let border_full_pixel_height = config.thumb_height + 2 * config.border_width;

            let border_draw_top_left_x = img_drawing_x - config.border_width as i32;
            let border_draw_top_left_y = img_drawing_y - config.border_width as i32;


            let border_clip_x1 = border_draw_top_left_x.max(0);
            let border_clip_y1 = border_draw_top_left_y.max(0);
            let border_clip_x2 = (border_draw_top_left_x + border_full_pixel_width as i32).min(width as i32);
            let border_clip_y2 = (border_draw_top_left_y + border_full_pixel_height as i32).min(height as i32);

            for by_screen in border_clip_y1..border_clip_y2 {
                for bx_screen in border_clip_x1..border_clip_x2 {
                    let is_horizontal_border = bx_screen < img_drawing_x || bx_screen >= img_drawing_x + config.thumb_width as i32;
                    let is_vertical_border = by_screen < img_drawing_y || by_screen >= img_drawing_y + config.thumb_height as i32;

                    if is_horizontal_border || is_vertical_border {
                        let idx_buffer = (by_screen as u32 * stride + bx_screen as u32) as usize;
                        let current = from_pixel(buffer[idx_buffer]);
                        buffer[idx_buffer] = to_pixel(alpha_blend(border_color, current));
                    }
                }
            }
        }


        if let Some(thumbnail) = thumbnail_entry {
            if clip_thumb_x1 < clip_thumb_x2 && clip_thumb_y1 < clip_thumb_y2 {
                for ty_src in clip_thumb_y1..clip_thumb_y2 {
                    for tx_src in clip_thumb_x1..clip_thumb_x2 {
                        let screen_x = screen_draw_start_x + (tx_src - clip_thumb_x1) as u32;
                        let screen_y = screen_draw_start_y + (ty_src - clip_thumb_y1) as u32;

                        let pixel = thumbnail[((ty_src as u32) * config.thumb_width + (tx_src as u32)) as usize];
                        let idx_buffer = (screen_y * stride + screen_x) as usize;
                        let current = from_pixel(buffer[idx_buffer]);
                        buffer[idx_buffer] = to_pixel(alpha_blend(pixel, current));
                    }
                }
            }
        } else {

            if clip_thumb_x1 < clip_thumb_x2 && clip_thumb_y1 < clip_thumb_y2 {
                let placeholder_color = 0xFF333333;
                for ty_src in clip_thumb_y1..clip_thumb_y2 {
                    for tx_src in clip_thumb_x1..clip_thumb_x2 {
                        let screen_x = screen_draw_start_x + (tx_src - clip_thumb_x1) as u32;
                        let screen_y = screen_draw_start_y + (ty_src - clip_thumb_y1) as u32;

                        let idx_buffer = (screen_y * stride + screen_x) as usize;
                        let current = from_pixel(buffer[idx_buffer]);
                        buffer[idx_buffer] = to_pixel(alpha_blend(placeholder_color, current));
                    }
                }
            }
        }
    }


    if max_scroll > 0 {
        let track_y = PADDING;
        let track_height = effective_window_height_for_content;
        let track_x = width - config.scrollbar_width;

        let mut thumb_height = ((effective_window_height_for_content as f64 / total_content_height as f64) * track_height as f64) as u32;
        thumb_height = thumb_height.max(10);

        let thumb_y = track_y + ((scroll_offset_y as f64 / max_scroll as f64) * (track_height - thumb_height) as f64) as u32;
        let scrollbar_color = premultiply(config.scrollbar_thumb_color);

        for y in thumb_y..(thumb_y + thumb_height).min(height) {
            for x in track_x..width {
                let idx = (y * stride + x) as usize;
                let current = from_pixel(buffer[idx]);
                buffer[idx] = to_pixel(alpha_blend(scrollbar_color, current));
            }
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    
    if args.contains(&"--mkconfig".to_string()) {
        write_default_config();
        std::process::exit(0);
    }

    if args.len() != 2 {
        eprintln!("Usage: {} <folder_path>", args[0]);
        eprintln!("       {} --mkconfig", args[0]);
        std::process::exit(1);
    }
    
    let folder = Path::new(&args[1]);
    if !folder.is_dir() {
        eprintln!("Error: {} is not a directory", folder.display());
        std::process::exit(1);
    }
    
    let config = load_config();
    let config_clone = config.clone();
    

    let image_paths = collect_image_paths(folder, &config);
    if image_paths.is_empty() {
        eprintln!("No images found in {}", folder.display());
        std::process::exit(1);
    }
    

    let images = Arc::new(Mutex::new(
        image_paths.iter().map(|path| ImageEntry {
            path: path.clone(),
            thumbnail: None,
        }).collect::<Vec<_>>()
    ));
    
    let event_loop = EventLoop::<UserEvent>::with_user_event().build().unwrap();
    let event_loop_proxy = event_loop.create_proxy();
    
    #[allow(deprecated)]
    let window = std::rc::Rc::new(
        event_loop
            .create_window(
                Window::default_attributes()
                    .with_title("Image Picker")
                    .with_inner_size(winit::dpi::PhysicalSize::new(config.window_width, config.window_height))
                    .with_decorations(false)
                    .with_transparent((config.bg_color >> 24) & 0xFF != 0xFF)
                    .with_resizable(false)
                    .with_name("image_picker", "image_picker"),
            )
            .unwrap(),
    );
    

    if let Some(monitor) = window.current_monitor() {
        let screen_size = monitor.size();
        let window_size = window.outer_size();
        let x = (screen_size.width.saturating_sub(window_size.width)) / 2;
        let y = (screen_size.height.saturating_sub(window_size.height)) / 2;
        window.set_outer_position(winit::dpi::PhysicalPosition::new(x as i32, y as i32));
    }
    

    let window_width = window.inner_size().width;
    let window_height = window.inner_size().height;
    let min_gap = PADDING;
    let col_increment = config.thumb_width + min_gap;
    let cols_no_sb = ((window_width.saturating_sub(min_gap) / col_increment) as usize).max(1);
    let rows_no_sb = (image_paths.len() + cols_no_sb - 1) / cols_no_sb;
    let item_full_height = config.thumb_height + PADDING;
    let total_content_height_no_sb = (rows_no_sb as u32) * item_full_height + PADDING;
    let effective_height = window_height.saturating_sub(2 * PADDING);
    let sb_needed = total_content_height_no_sb > effective_height;
    let avail_width = if sb_needed { window_width.saturating_sub(config.scrollbar_width) } else { window_width };
    let cols = ((avail_width.saturating_sub(min_gap) / col_increment) as usize).max(1);
    

    let scheduler = Arc::new(LoadScheduler::new());
    let paths = Arc::new(image_paths);
    let num_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    for _ in 0..num_threads {
        let config_clone = config_clone.clone();
        let images_clone = images.clone();
        let event_loop_proxy = event_loop_proxy.clone();
        let paths = paths.clone();
        let scheduler_clone = scheduler.clone();

        thread::spawn(move || {
            loop {
                let i = scheduler_clone.take_work();
                let already_loaded = {
                    let imgs = images_clone.lock().unwrap();
                    imgs[i].thumbnail.is_some()
                };
                if !already_loaded {
                    if let Some(mut thumbnail) = load_thumbnail(&paths[i], &config_clone) {
                        for pixel in &mut thumbnail {
                            *pixel = premultiply(*pixel);
                        }
                        {
                            let mut imgs = images_clone.lock().unwrap();
                            imgs[i].thumbnail = Some(Arc::new(thumbnail));
                        }
                        let _ = event_loop_proxy.send_event(UserEvent::ThumbnailLoaded);
                    }
                }
                scheduler_clone.finish(i);
            }
        });
    }
    if config.lazy_loading {
        update_needed(&scheduler, &images, &config, cols, window_height, 0);
    } else {
        scheduler.set_needed(&(0..paths.len()).collect::<Vec<_>>(), &HashSet::new());
    }
    
    let context = Context::new(window.as_ref()).unwrap();
    let mut surface = Surface::new(&context, window.as_ref()).unwrap();

    let alpha_mode = if (config.bg_color >> 24) & 0xFF != 0xFF
        && surface.supports_alpha_mode(AlphaMode::Premultiplied)
    {
        AlphaMode::Premultiplied
    } else if surface.supports_alpha_mode(AlphaMode::Ignored) {
        AlphaMode::Ignored
    } else {
        AlphaMode::Opaque
    };
    surface
        .configure(
            NonZeroU32::new(window_width).unwrap(),
            NonZeroU32::new(window_height).unwrap(),
            alpha_mode,
        )
        .unwrap();
    
    let mut selected = 0;
    let mut scroll_offset_y: i32 = 0;
    let selected_path = std::rc::Rc::new(std::cell::RefCell::new(None));
    let selected_path_clone = selected_path.clone();
    
    let window_clone = window.clone();
    let scheduler_clone = scheduler.clone();
    let frame_budget = std::time::Duration::from_millis(16);
    let mut redraw_dirty = false;
    let mut redraw_requested = false;
    let mut last_frame_at: Option<std::time::Instant> = None;
    #[allow(deprecated)]
    event_loop.run(move |event, elwt| {
        match event {
            Event::UserEvent(UserEvent::ThumbnailLoaded) => {
                redraw_dirty = true;
                let frame_due = last_frame_at.map_or(true, |t| t.elapsed() >= frame_budget);
                if frame_due && !redraw_requested {
                    redraw_requested = true;
                    window_clone.request_redraw();
                }
            }
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => {
                    elwt.exit();
                }
                WindowEvent::KeyboardInput { event: KeyEvent { physical_key, state, .. }, .. } => {
                    if state.is_pressed() {
                        let images_len = images.lock().unwrap().len();
                        let size = window_clone.inner_size();
                        let (_width, height) = (size.width, size.height);

                        let rows = (images_len + cols - 1) / cols;
                        let item_full_height = config.thumb_height + PADDING;
                        let total_content_height = (rows as u32) * item_full_height + PADDING;
                        
                        let effective_window_height_for_content = height.saturating_sub(2 * PADDING);

                        let max_scroll_y = (total_content_height as i32).saturating_sub(effective_window_height_for_content as i32).max(0);

                        if let PhysicalKey::Code(code) = physical_key {
                            if let Some(action) = config.key_map.get(&code) {
                                let visible_rows = (effective_window_height_for_content / item_full_height).max(1) as usize;
                                let page_size = visible_rows * cols;
                                match action {
                                    Action::Quit => {
                                        elwt.exit();
                                    }
                                    Action::Select => {
                                        let imgs = images.lock().unwrap();
                                        *selected_path_clone.borrow_mut() = Some(imgs[selected].path.clone());
                                        elwt.exit();
                                    }
                                    Action::Left => {
                                        if selected > 0 {
                                            selected -= 1;
                                        } else {
                                            selected = images_len - 1;
                                        }
                                    }
                                    Action::Right => {
                                        if selected < images_len - 1 {
                                            selected += 1;
                                        } else {
                                            selected = 0;
                                        }
                                    }
                                    Action::Up => {
                                        if selected >= cols {
                                            selected -= cols;
                                        } else {

                                            let col_idx = selected % cols;
                                            let rows = (images_len + cols - 1) / cols;
                                            let mut last_row_idx = (rows - 1) * cols + col_idx;
                                            

                                            if last_row_idx >= images_len {
                                                last_row_idx -= cols;
                                            }
                                            selected = last_row_idx;
                                        }
                                    }
                                    Action::Down => {
                                        if selected + cols < images_len {
                                            selected += cols;
                                        } else {

                                            selected = selected % cols;
                                        }
                                    }
                                    Action::PageDown => {
                                        selected = page_move(selected, images_len, page_size, true);
                                    }
                                    Action::PageUp => {
                                        selected = page_move(selected, images_len, page_size, false);
                                    }
                                    Action::Top => {
                                        selected = 0;
                                    }
                                    Action::Bottom => {
                                        if images_len > 0 {
                                           selected = images_len - 1;
                                        }
                                    }
                                }
                            }
                        }
                        

                        let current_selected_row = (selected / cols) as u32;
                        let item_full_height = config.thumb_height + PADDING;
                        
                        let selected_item_top = (current_selected_row * item_full_height) as i32;
                        let selected_item_bottom = ((current_selected_row + 1) * item_full_height) as i32;
                        
                        let effective_height = height.saturating_sub(2 * PADDING) as i32;
                        
                        if selected_item_top < scroll_offset_y {
                            scroll_offset_y = selected_item_top;
                        } else if selected_item_bottom > scroll_offset_y + effective_height {
                             scroll_offset_y = selected_item_bottom - effective_height;
                        }

                         scroll_offset_y = scroll_offset_y.max(0).min(max_scroll_y);
                         update_needed(&scheduler_clone, &images, &config, cols, height, scroll_offset_y);
                         
                         redraw_requested = true;
                         window_clone.request_redraw();
                    }
                }
                WindowEvent::RedrawRequested => {
                    redraw_dirty = false;
                    redraw_requested = false;
                    let size = window_clone.inner_size();
                    let (width, height) = (size.width, size.height);
                    
                    surface.resize(
                        NonZeroU32::new(width).unwrap(),
                        NonZeroU32::new(height).unwrap(),
                    ).unwrap();
                    
                    let thumbnails: Vec<Option<Arc<Vec<u32>>>> = {
                        let imgs = images.lock().unwrap();
                        imgs.iter().map(|e| e.thumbnail.clone()).collect()
                    };
                    let mut buffer = surface.next_buffer().unwrap();
                    let stride = buffer.byte_stride().get() / 4;
                    let alpha_mode = buffer.alpha_mode();
                    draw_frame(buffer.pixels(), stride, width, height, &thumbnails, selected, &config, scroll_offset_y, cols);

                    if alpha_mode == AlphaMode::Opaque {
                        for row in buffer.pixel_rows() {
                            for pixel in row.iter_mut().take(width as usize) {
                                if pixel.a == 0 {
                                    *pixel = Pixel::new_rgb(0, 0, 0);
                                } else if pixel.a != 0xFF {
                                    let a = pixel.a as u16;
                                    pixel.r = ((pixel.r as u16 * 0xFF) / a).min(0xFF) as u8;
                                    pixel.g = ((pixel.g as u16 * 0xFF) / a).min(0xFF) as u8;
                                    pixel.b = ((pixel.b as u16 * 0xFF) / a).min(0xFF) as u8;
                                    pixel.a = 0xFF;
                                }
                            }
                        }
                    }
                    buffer.present().unwrap();
                    last_frame_at = Some(std::time::Instant::now());
                }
                _ => {}
            },
            _ => {
                if redraw_dirty && !redraw_requested
                    && last_frame_at.map_or(true, |t| t.elapsed() >= frame_budget)
                {
                    redraw_requested = true;
                    window_clone.request_redraw();
                }
                if redraw_dirty && !redraw_requested {
                    if let Some(t) = last_frame_at {
                        elwt.set_control_flow(ControlFlow::WaitUntil(t + frame_budget));
                    }
                } else {
                    elwt.set_control_flow(ControlFlow::Wait);
                }
            }
        }
    }).unwrap();
    
    let final_path = selected_path.borrow().clone();
    if let Some(path) = final_path {
        println!("{}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needed_range_at_top() {
        let config = Config::default();
        assert_eq!(needed_range(2000, 10, 1000, 0, &config), (0, 120));
    }

    #[test]
    fn needed_range_scrolled() {
        let config = Config::default();
        assert_eq!(needed_range(2000, 10, 1000, 1220, &config), (70, 220));
    }

    #[test]
    fn needed_range_clamps_to_total() {
        let config = Config::default();
        assert_eq!(needed_range(95, 10, 1000, 250, &config), (0, 95));
    }

    #[test]
    fn needed_range_tiny_window() {
        let config = Config::default();
        assert_eq!(needed_range(2000, 10, 50, 0, &config), (0, 40));
    }

    #[test]
    fn exif_thumbnail_extracted() {
        let thumb: &[u8] = b"\xFF\xD8fake-thumb-data\xFF\xD9";
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II");
        tiff.extend_from_slice(&42u16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes());
        tiff.extend_from_slice(&0u16.to_le_bytes());
        tiff.extend_from_slice(&14u32.to_le_bytes());
        tiff.extend_from_slice(&2u16.to_le_bytes());
        for (tag, value) in [(0x0201u16, 44u32), (0x0202u16, thumb.len() as u32)] {
            tiff.extend_from_slice(&tag.to_le_bytes());
            tiff.extend_from_slice(&4u16.to_le_bytes());
            tiff.extend_from_slice(&1u32.to_le_bytes());
            tiff.extend_from_slice(&value.to_le_bytes());
        }
        tiff.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(tiff.len(), 44);
        tiff.extend_from_slice(thumb);

        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        let seg_len = (2 + 6 + tiff.len()) as u16;
        jpeg.extend_from_slice(&seg_len.to_be_bytes());
        jpeg.extend_from_slice(b"Exif\0\0");
        jpeg.extend_from_slice(&tiff);
        jpeg.extend_from_slice(&[0xFF, 0xDA]);

        assert_eq!(exif_thumbnail_bytes(&jpeg), Some(thumb));
    }

    #[test]
    fn page_move_clamps() {
        assert_eq!(page_move(0, 100, 30, true), 30);
        assert_eq!(page_move(90, 100, 30, true), 99);
        assert_eq!(page_move(99, 100, 30, true), 99);
        assert_eq!(page_move(50, 100, 30, false), 20);
        assert_eq!(page_move(10, 100, 30, false), 0);
        assert_eq!(page_move(0, 1, 30, true), 0);
    }

    #[test]
    fn parse_page_keys() {
        assert_eq!(parse_key_code("PageDown"), Some(KeyCode::PageDown));
        assert_eq!(parse_key_code("pgdn"), Some(KeyCode::PageDown));
        assert_eq!(parse_key_code("PageUp"), Some(KeyCode::PageUp));
        assert_eq!(parse_key_code("pgup"), Some(KeyCode::PageUp));
    }

    #[test]
    fn exif_thumbnail_absent() {
        assert_eq!(exif_thumbnail_bytes(b"\xFF\xD8\xFF\xDA"), None);
        assert_eq!(exif_thumbnail_bytes(b"not a jpeg"), None);
        assert_eq!(exif_thumbnail_bytes(&[]), None);
    }
}
