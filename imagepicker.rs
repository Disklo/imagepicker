use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::num::NonZeroU32;
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::SystemTime;

use winit::{
    event::{Event, MouseButton, MouseScrollDelta, WindowEvent, KeyEvent},
    event_loop::{ControlFlow, EventLoop},
    window::{CursorIcon, Window},
    keyboard::{KeyCode, PhysicalKey},
    platform::wayland::WindowAttributesExtWayland,
};
use softbuffer::{AlphaMode, Context, Pixel, Surface};
use image::GenericImageView;
use image::imageops::FilterType;


const PADDING: u32 = 10;
const DIVIDER_HEIGHT: i32 = 28;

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
    ToggleFold,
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
    window_decorations: bool,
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
    directory_dividers: bool,
    divider_color: u32,
    divider_text_color: u32,
    font_path: String,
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
        key_map.insert(KeyCode::Tab, Action::ToggleFold);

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
            window_decorations: false,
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
            directory_dividers: true,
            divider_color: 0xFF504945,
            divider_text_color: 0xFFEBDBB2,
            font_path: String::new(),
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
window_decorations = false

# Scaling filter: nearest, triangle, catmullrom, gaussian, lanczos3
filter_type = lanczos3

# UI dimensions
border_width = 2
scrollbar_width = 10
scrollbar_thumb_color = BDAE93FF
divider_color = 504945FF
divider_text_color = EBDBB2FF
# Font file for directory divider labels (empty = auto-detect a system font)
font_path =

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
# Collapsible directory dividers (toggle with key_toggle_fold)
directory_dividers = true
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
key_toggle_fold = Tab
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
                        "window_decorations" => {
                            config.window_decorations = value.parse().unwrap_or(false);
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
                        "directory_dividers" => {
                            config.directory_dividers = value.parse().unwrap_or(true);
                        }
                        "divider_color" => {
                            if let Some(color) = parse_hex_color(value) {
                                config.divider_color = color;
                            }
                        }
                        "divider_text_color" => {
                            if let Some(color) = parse_hex_color(value) {
                                config.divider_text_color = color;
                            }
                        }
                        "font_path" => {
                            config.font_path = value.into();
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
                                "key_toggle_fold" => Some(Action::ToggleFold),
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

#[derive(Debug, Clone)]
struct Group {
    label: String,
    start: usize,
    count: usize,
}

fn dividers_active(config: &Config, groups: &[Group]) -> bool {
    config.directory_dividers && groups.len() > 1
}

fn group_by_directory(paths: Vec<PathBuf>, folder: &Path) -> (Vec<PathBuf>, Vec<Group>) {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut buckets: Vec<Vec<PathBuf>> = Vec::new();
    for p in paths {
        let dir = p.parent().map(|d| d.to_path_buf()).unwrap_or_else(|| folder.to_path_buf());
        match dirs.iter().position(|d| *d == dir) {
            Some(i) => buckets[i].push(p),
            None => {
                dirs.push(dir);
                buckets.push(vec![p]);
            }
        }
    }

    let mut groups = Vec::new();
    let mut ordered = Vec::new();
    for (dir, bucket) in dirs.iter().zip(buckets) {
        let label = match dir.strip_prefix(folder) {
            Ok(rel) if !rel.as_os_str().is_empty() => rel.to_string_lossy().into_owned(),
            _ => folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dir.to_string_lossy().into_owned()),
        };
        groups.push(Group { label, start: ordered.len(), count: bucket.len() });
        ordered.extend(bucket);
    }
    (ordered, groups)
}

#[derive(Debug, Clone, Copy)]
enum CellKind {
    Divider(usize),
    Image(usize, usize),
}

#[derive(Debug, Clone, Copy)]
struct Cell {
    y: i32,
    height: i32,
    kind: CellKind,
}

fn build_layout(groups: &[Group], collapsed: &[bool], cols: usize, config: &Config) -> Vec<Cell> {
    let mut cells = Vec::new();
    let mut y = PADDING as i32;
    for (gi, group) in groups.iter().enumerate() {
        cells.push(Cell { y, height: DIVIDER_HEIGHT, kind: CellKind::Divider(gi) });
        y += DIVIDER_HEIGHT + PADDING as i32;
        if !collapsed[gi] {
            let item_h = (config.thumb_height + PADDING) as i32;
            for i in 0..group.count {
                cells.push(Cell {
                    y: y + (i / cols) as i32 * item_h,
                    height: config.thumb_height as i32,
                    kind: CellKind::Image(group.start + i, i % cols),
                });
            }
            y += ((group.count + cols - 1) / cols) as i32 * item_h;
        }
    }
    cells
}

fn group_of(groups: &[Group], idx: usize) -> usize {
    groups.iter().position(|g| idx >= g.start && idx < g.start + g.count).unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selection {
    Image(usize),
    Divider(usize),
}

fn stops_list(groups: &[Group], collapsed: &[bool]) -> Vec<Selection> {
    let mut stops = Vec::new();
    for (gi, g) in groups.iter().enumerate() {
        stops.push(Selection::Divider(gi));
        if !collapsed[gi] {
            stops.extend((g.start..g.start + g.count).map(Selection::Image));
        }
    }
    stops
}

fn step_stop(selected: Selection, groups: &[Group], collapsed: &[bool], forward: bool) -> Selection {
    let stops = stops_list(groups, collapsed);
    if stops.is_empty() {
        return selected;
    }
    let pos = stops.iter().position(|&s| s == selected).unwrap_or(0);
    let np = if forward { (pos + 1) % stops.len() } else { (pos + stops.len() - 1) % stops.len() };
    stops[np]
}

fn step_stop_row(selected: Selection, groups: &[Group], collapsed: &[bool], cols: usize, down: bool) -> Selection {
    let stops = stops_list(groups, collapsed);
    if stops.is_empty() {
        return selected;
    }
    match selected {
        Selection::Divider(gi) => {
            if down && !collapsed[gi] {
                return Selection::Image(groups[gi].start);
            }
            let pos = stops.iter().position(|&s| s == selected).unwrap_or(0);
            if down {
                stops[(pos + 1) % stops.len()]
            } else {
                stops[(pos + stops.len() - 1) % stops.len()]
            }
        }
        Selection::Image(idx) => {
            let gi = group_of(groups, idx);
            let g = &groups[gi];
            let off = idx - g.start;
            let (col, row) = (off % cols, off / cols);
            let group_rows = (g.count + cols - 1) / cols;
            if down {
                if row + 1 < group_rows {
                    let t = g.start + (row + 1) * cols + col;
                    return Selection::Image(if t < g.start + g.count { t } else { g.start + g.count - 1 });
                }
                Selection::Divider((gi + 1) % groups.len())
            } else if row > 0 {
                Selection::Image(g.start + (row - 1) * cols + col)
            } else {
                Selection::Divider(gi)
            }
        }
    }
}

fn selection_after_toggle(selected: Selection, groups: &[Group], collapsed: &[bool]) -> Selection {
    match selected {
        Selection::Divider(_) => selected,
        Selection::Image(idx) => {
            let gi = group_of(groups, idx);
            if collapsed[gi] { Selection::Divider(gi) } else { selected }
        }
    }
}

fn selected_image_index(selected: Selection, groups: &[Group]) -> usize {
    match selected {
        Selection::Image(i) => i,
        Selection::Divider(g) => groups.get(g).map(|gr| gr.start).unwrap_or(0),
    }
}

fn load_divider_font(config: &Config) -> Option<fontdue::Font> {
    if !config.font_path.is_empty() {
        let path = match config.font_path.strip_prefix("~/") {
            Some(rest) => env::var_os("HOME").map(|h| Path::new(&h).join(rest)).unwrap_or_else(|| PathBuf::from(&config.font_path)),
            None => PathBuf::from(&config.font_path),
        };
        match fs::read(&path).ok().and_then(|b| fontdue::Font::from_bytes(b, fontdue::FontSettings::default()).ok()) {
            Some(font) => return Some(font),
            None => eprintln!("failed to load font {}, falling back to system fonts", path.display()),
        }
    }

    let mut roots = vec![PathBuf::from("/")];
    if let Some(home) = env::var_os("HOME") {
        roots.push(PathBuf::from(home));
    }
    if let Some(xdg) = env::var_os("XDG_DATA_HOME") {
        roots.push(PathBuf::from(xdg));
    }
    let candidates = [
        "usr/share/fonts/TTF/DejaVuSans.ttf",
        "usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "usr/share/fonts/TTF/LiberationSans-Regular.ttf",
        "usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
        "usr/share/fonts/TTF/NotoSans-Regular.ttf",
        "usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "fonts/DejaVuSans.ttf",
        ".fonts/DejaVuSans.ttf",
        ".local/share/fonts/DejaVuSans.ttf",
        "share/fonts/TTF/DejaVuSans.ttf",
    ];
    for root in &roots {
        for cand in candidates {
            if let Ok(bytes) = fs::read(root.join(cand)) {
                if let Ok(font) = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()) {
                    return Some(font);
                }
            }
        }
    }
    None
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

fn grid_geometry(width: u32, height: u32, total_content_height: i32, cols: usize, config: &Config) -> (i32, i32, u32) {
    let effective = height.saturating_sub(2 * PADDING);
    let max_scroll = (total_content_height - effective as i32).max(0);
    let available_width = if max_scroll > 0 { width.saturating_sub(config.scrollbar_width) } else { width };
    let gap = available_width.saturating_sub(cols as u32 * config.thumb_width) / ((cols + 1) as u32);
    let total_grid_width = (cols as u32) * config.thumb_width + ((cols as u32).saturating_sub(1)) * gap;
    let left = (available_width.saturating_sub(total_grid_width) / 2) as i32;
    (left, left + total_grid_width as i32, gap)
}

fn scrollbar_geometry(width: u32, height: u32, total_content_height: i32, scroll_offset_y: i32, config: &Config) -> Option<(u32, u32, u32, u32)> {
    let effective = height.saturating_sub(2 * PADDING);
    let max_scroll = (total_content_height - effective as i32).max(0);
    if max_scroll == 0 {
        return None;
    }
    let track_h = effective;
    let thumb_h = (((effective as f64 / total_content_height as f64) * track_h as f64) as u32).max(10);
    let thumb_y = PADDING + ((scroll_offset_y.max(0) as f64 / max_scroll as f64) * track_h.saturating_sub(thumb_h) as f64) as u32;
    Some((width.saturating_sub(config.scrollbar_width), track_h, thumb_y, thumb_h))
}

fn content_total_height(config: &Config, cols: usize, total: usize, groups: &[Group], collapsed: &[bool]) -> i32 {
    if dividers_active(config, groups) {
        build_layout(groups, collapsed, cols, config).last().map(|c| c.y + c.height + PADDING as i32).unwrap_or(PADDING as i32)
    } else {
        ((((total + cols - 1) / cols) as u32 * (config.thumb_height + PADDING) + PADDING) as i32).max(PADDING as i32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitTest {
    Image(usize),
    Divider(usize),
    Scrollbar,
    None,
}

fn hit_test(x: i32, y: i32, width: u32, height: u32, cols: usize, scroll_offset_y: i32, config: &Config, groups: &[Group], collapsed: &[bool], total: usize) -> HitTest {
    let total_h = content_total_height(config, cols, total, groups, collapsed);
    if scrollbar_geometry(width, height, total_h, scroll_offset_y, config).is_some() {
        let eff = height.saturating_sub(2 * PADDING) as i32;
        if x >= width.saturating_sub(config.scrollbar_width) as i32 && y >= PADDING as i32 && y < PADDING as i32 + eff {
            return HitTest::Scrollbar;
        }
    }

    let (content_left, content_right, gap) = grid_geometry(width, height, total_h, cols, config);

    if dividers_active(config, groups) {
        for cell in build_layout(groups, collapsed, cols, config) {
            let sy = cell.y - scroll_offset_y;
            match cell.kind {
                CellKind::Divider(gi) => {
                    let bar_left = content_left - config.border_width as i32;
                    let bar_right = content_right + config.border_width as i32;
                    if x >= bar_left && x < bar_right && y >= sy && y < sy + cell.height {
                        return HitTest::Divider(gi);
                    }
                }
                CellKind::Image(idx, col) => {
                    let ix = content_left + col as i32 * (config.thumb_width as i32 + gap as i32);
                    if x >= ix && x < ix + config.thumb_width as i32 && y >= sy && y < sy + config.thumb_height as i32 {
                        return HitTest::Image(idx);
                    }
                }
            }
        }
        return HitTest::None;
    }

    if x < content_left || x >= content_right || y < PADDING as i32 || y >= height as i32 - PADDING as i32 {
        return HitTest::None;
    }
    let step_x = (config.thumb_width + gap) as i32;
    let rel_x = x - content_left;
    if rel_x % step_x >= config.thumb_width as i32 {
        return HitTest::None;
    }
    let col = (rel_x / step_x) as usize;
    let item_h = (config.thumb_height + PADDING) as i32;
    let rel_y = y - PADDING as i32 + scroll_offset_y;
    if rel_y < 0 || rel_y % item_h >= config.thumb_height as i32 {
        return HitTest::None;
    }
    let idx = (rel_y / item_h) as usize * cols + col;
    if idx < total { HitTest::Image(idx) } else { HitTest::None }
}

fn scroll_to_selected_divider(selected: Selection, mut scroll_offset_y: i32, height: u32, cols: usize, config: &Config, groups: &[Group], collapsed: &[bool]) -> i32 {
    let cells = build_layout(groups, collapsed, cols, config);
    let total_h = cells.last().map(|c| c.y + c.height + PADDING as i32).unwrap_or(PADDING as i32);
    let eff = height.saturating_sub(2 * PADDING) as i32;
    let max_scroll = (total_h - eff).max(0);
    let cell = cells.iter().find(|c| match (c.kind, selected) {
        (CellKind::Image(i, _), Selection::Image(s)) => i == s,
        (CellKind::Divider(g), Selection::Divider(s)) => g == s,
        _ => false,
    });
    if let Some(cell) = cell {
        let top = cell.y - PADDING as i32;
        let bottom = top + cell.height;
        if top < scroll_offset_y {
            scroll_offset_y = top;
        } else if bottom > scroll_offset_y + eff {
            scroll_offset_y = bottom - eff;
        }
    }
    scroll_offset_y.clamp(0, max_scroll)
}

fn page_move(selected: usize, len: usize, page_size: usize, down: bool) -> usize {
    if down {
        (selected + page_size).min(len - 1)
    } else {
        selected.saturating_sub(page_size)
    }
}

fn update_needed(scheduler: &LoadScheduler, images: &Mutex<Vec<ImageEntry>>, config: &Config, cols: usize, window_height: u32, scroll_offset_y: i32, groups: &[Group], collapsed: &[bool], selected: usize) {
    if !config.lazy_loading {
        return;
    }
    let total = images.lock().unwrap().len();
    if total == 0 {
        return;
    }

    let needed: Vec<usize> = if dividers_active(config, groups) {
        let cells = build_layout(groups, collapsed, cols, config);
        let margin_px = 3 * (config.thumb_height + PADDING) as i32;
        let view_top = scroll_offset_y + PADDING as i32 - margin_px;
        let view_bottom = scroll_offset_y + window_height as i32 - PADDING as i32 + margin_px;
        cells.iter().filter_map(|c| match c.kind {
            CellKind::Image(idx, _) if c.y < view_bottom && c.y + c.height > view_top => Some(idx),
            _ => None,
        }).collect()
    } else {
        let (start_idx, end_idx) = needed_range(total, cols, window_height, scroll_offset_y, config);
        (start_idx..end_idx).collect()
    };
    let needed_set: HashSet<usize> = needed.iter().copied().collect();
    let (lo, hi) = match (needed.first(), needed.last()) {
        (Some(&f), Some(&l)) => (f, l),
        _ => (selected, selected),
    };

    let loaded: HashSet<usize> = {
        let imgs = images.lock().unwrap();
        imgs.iter().enumerate().filter(|(_, e)| e.thumbnail.is_some()).map(|(i, _)| i).collect()
    };

    if loaded.len() > config.max_resident_thumbnails {
        let mut candidates: Vec<usize> = loaded.iter().copied().filter(|i| !needed_set.contains(i)).collect();
        let distance = |i: usize| if i < lo { lo - i } else if i > hi { i - hi } else { 0 };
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

fn draw_frame(buffer: &mut [Pixel], stride: u32, width: u32, height: u32, thumbnails: &[Option<Arc<Vec<u32>>>], selected: Selection, config: &Config, scroll_offset_y: i32, cols: usize, groups: &[Group], collapsed: &[bool], font: Option<&fontdue::Font>) {

    if dividers_active(config, groups) {
        draw_frame_dividers(buffer, stride, width, height, thumbnails, selected, config, scroll_offset_y, cols, groups, collapsed, font);
        return;
    }

    buffer.fill(to_pixel(premultiply(config.bg_color)));
    
    let rows = (thumbnails.len() + cols - 1) / cols;

    let item_full_height = config.thumb_height + PADDING;
    let total_content_height = (rows as u32) * item_full_height + PADDING;

    let (content_left, content_right, inter_horizontal_gap) = grid_geometry(width, height, total_content_height as i32, cols, config);
    let content_top = PADDING as i32;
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


        let border_color = if Selection::Image(idx) == selected {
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


    if let Some((track_x, _track_h, thumb_y, thumb_h)) = scrollbar_geometry(width, height, total_content_height as i32, scroll_offset_y, config) {
        let scrollbar_color = premultiply(config.scrollbar_thumb_color);

        for y in thumb_y..(thumb_y + thumb_h).min(height) {
            for x in track_x..width {
                let idx = (y * stride + x) as usize;
                let current = from_pixel(buffer[idx]);
                buffer[idx] = to_pixel(alpha_blend(scrollbar_color, current));
            }
        }
    }
}

fn draw_frame_dividers(buffer: &mut [Pixel], stride: u32, width: u32, height: u32, thumbnails: &[Option<Arc<Vec<u32>>>], selected: Selection, config: &Config, scroll_offset_y: i32, cols: usize, groups: &[Group], collapsed: &[bool], font: Option<&fontdue::Font>) {
    buffer.fill(to_pixel(premultiply(config.bg_color)));

    let cells = build_layout(groups, collapsed, cols, config);
    let total_content_height = cells.last().map(|c| (c.y + c.height + PADDING as i32) as u32).unwrap_or(PADDING);

    let (content_left, content_right, horizontal_gap) = grid_geometry(width, height, total_content_height as i32, cols, config);
    let content_top = PADDING as i32;
    let content_bottom = height as i32 - PADDING as i32;

    let selected_border = premultiply(config.img_border_color);
    let unselected_border = premultiply(config.unselected_img_border_color);
    let divider_bg = premultiply(config.divider_color);
    let text_pm = premultiply(config.divider_text_color);
    let text_a = (text_pm >> 24) & 0xFF;
    let text_r = (text_pm >> 16) & 0xFF;
    let text_g = (text_pm >> 8) & 0xFF;
    let text_b = text_pm & 0xFF;

    for cell in &cells {
        match cell.kind {
            CellKind::Divider(gi) => {
                let y0 = cell.y - scroll_offset_y;
                let rect_y1 = y0.max(content_top);
                let rect_y2 = (y0 + DIVIDER_HEIGHT).min(content_bottom);
                let rect_x1 = (content_left - config.border_width as i32).max(0);
                let rect_x2 = (content_right + config.border_width as i32).min(width as i32);
                if rect_y1 >= rect_y2 || rect_x1 >= rect_x2 {
                    continue;
                }
                for y in rect_y1..rect_y2 {
                    for x in rect_x1..rect_x2 {
                        let idx = (y as u32 * stride + x as u32) as usize;
                        let current = from_pixel(buffer[idx]);
                        buffer[idx] = to_pixel(alpha_blend(divider_bg, current));
                    }
                }

                let plot = |px: i32, py: i32, buffer: &mut [Pixel]| {
                    if px >= rect_x1 && px < rect_x2 && py >= rect_y1 && py < rect_y2 {
                        let idx = (py as u32 * stride + px as u32) as usize;
                        let current = from_pixel(buffer[idx]);
                        buffer[idx] = to_pixel(alpha_blend(text_pm, current));
                    }
                };
                if collapsed[gi] {
                    // right-pointing triangle
                    for dy in -5i32..=5 {
                        let w = 5 - dy.abs();
                        for dx in 0..=w {
                            plot(rect_x1 + 8 + dx, y0 + DIVIDER_HEIGHT / 2 + dy, buffer);
                        }
                    }
                } else {
                    // down-pointing triangle
                    for dx in -5i32..=5 {
                        let h = 5 - dx.abs();
                        for dy in 0..=h {
                            plot(rect_x1 + 13 + dx, y0 + 9 + dy, buffer);
                        }
                    }
                }

                if let Some(font) = font {
                    let font_size = 16.0f32;
                    let baseline = if let Some(lm) = font.horizontal_line_metrics(font_size) {
                        y0 + ((DIVIDER_HEIGHT as f32 - (lm.ascent - lm.descent)) / 2.0 + lm.ascent) as i32
                    } else {
                        y0 + DIVIDER_HEIGHT / 2 + 5
                    };
                    let mut pen_x = (rect_x1 + 24) as f32;
                    for ch in groups[gi].label.chars() {
                        if pen_x > (rect_x2 - 4) as f32 {
                            break;
                        }
                        let (m, cov) = font.rasterize(ch, font_size);
                        let gx = pen_x as i32 + m.xmin;
                        let gy = baseline - m.ymin - m.height as i32;
                        for row in 0..m.height as i32 {
                            for col in 0..m.width as i32 {
                                let c = cov[row as usize * m.width + col as usize] as u32;
                                if c == 0 {
                                    continue;
                                }
                                let px = gx + col;
                                let py = gy + row;
                                if px < rect_x1 || px >= rect_x2 || py < rect_y1 || py >= rect_y2 {
                                    continue;
                                }
                                let src = ((text_a * c / 255) << 24)
                                    | (((text_r * c / 255)) << 16)
                                    | (((text_g * c / 255)) << 8)
                                    | (text_b * c / 255);
                                let idx = (py as u32 * stride + px as u32) as usize;
                                let current = from_pixel(buffer[idx]);
                                buffer[idx] = to_pixel(alpha_blend(src, current));
                            }
                        }
                        pen_x += m.advance_width;
                    }
                }
                if selected == Selection::Divider(gi) {
                    let t = config.border_width as i32;
                    for y in rect_y1..rect_y2 {
                        for x in rect_x1..rect_x2 {
                            if x < rect_x1 + t || x >= rect_x2 - t || y < rect_y1 + t || y >= rect_y2 - t {
                                let idx = (y as u32 * stride + x as u32) as usize;
                                let current = from_pixel(buffer[idx]);
                                buffer[idx] = to_pixel(alpha_blend(selected_border, current));
                            }
                        }
                    }
                }
            }
            CellKind::Image(idx, col) => {
                let img_drawing_x = content_left + col as i32 * (config.thumb_width as i32 + horizontal_gap as i32);
                let img_drawing_y = cell.y - scroll_offset_y;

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

                let border_color = if Selection::Image(idx) == selected { selected_border } else { unselected_border };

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

                if let Some(thumbnail) = &thumbnails[idx] {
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
                } else if clip_thumb_x1 < clip_thumb_x2 && clip_thumb_y1 < clip_thumb_y2 {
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
    }

    if let Some((track_x, _track_h, thumb_y, thumb_h)) = scrollbar_geometry(width, height, total_content_height as i32, scroll_offset_y, config) {
        let scrollbar_color = premultiply(config.scrollbar_thumb_color);

        for y in thumb_y..(thumb_y + thumb_h).min(height) {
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
    

    let collected_paths = collect_image_paths(folder, &config);
    if collected_paths.is_empty() {
        eprintln!("No images found in {}", folder.display());
        std::process::exit(1);
    }
    let (image_paths, groups) = if config.directory_dividers {
        group_by_directory(collected_paths, folder)
    } else {
        (collected_paths, Vec::new())
    };
    let mut collapsed = vec![false; groups.len()];
    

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
                    .with_decorations(config.window_decorations)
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
        update_needed(&scheduler, &images, &config, cols, window_height, 0, &groups, &collapsed, 0);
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
    
    let dividers_on = dividers_active(&config, &groups);
    let divider_font = if dividers_on { load_divider_font(&config) } else { None };

    let mut selected = Selection::Image(0);
    let mut scroll_offset_y: i32 = 0;
    let selected_path = std::rc::Rc::new(std::cell::RefCell::new(None));
    let selected_path_clone = selected_path.clone();
    
    let window_clone = window.clone();
    let scheduler_clone = scheduler.clone();
    let frame_budget = std::time::Duration::from_millis(16);
    let mut redraw_dirty = false;
    let mut redraw_requested = false;
    let mut last_frame_at: Option<std::time::Instant> = None;
    let mut mouse_pos: Option<(i32, i32)> = None;
    let mut scrollbar_drag: Option<i32> = None;
    let mut wheel_accum: f64 = 0.0;
    let mut cursor_zone: u8 = 0;
    let mut press_pos: Option<(i32, i32)> = None;
    let mut press_handled = false;
    let mut hover_inhibited_at: Option<(i32, i32)> = None;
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
                                        match selected {
                                            Selection::Image(idx) => {
                                                let imgs = images.lock().unwrap();
                                                *selected_path_clone.borrow_mut() = Some(imgs[idx].path.clone());
                                                elwt.exit();
                                            }
                                            Selection::Divider(gi) => {
                                                collapsed[gi] = !collapsed[gi];
                                                selected = selection_after_toggle(selected, &groups, &collapsed);
                                            }
                                        }
                                    }
                                    Action::Left => {
                                        if dividers_on {
                                            selected = step_stop(selected, &groups, &collapsed, false);
                                        } else if let Selection::Image(cur) = selected {
                                            selected = Selection::Image(if cur > 0 { cur - 1 } else { images_len - 1 });
                                        }
                                    }
                                    Action::Right => {
                                        if dividers_on {
                                            selected = step_stop(selected, &groups, &collapsed, true);
                                        } else if let Selection::Image(cur) = selected {
                                            selected = Selection::Image(if cur + 1 < images_len { cur + 1 } else { 0 });
                                        }
                                    }
                                    Action::Up => {
                                        if dividers_on {
                                            selected = step_stop_row(selected, &groups, &collapsed, cols, false);
                                        } else if let Selection::Image(cur) = selected {
                                            if cur >= cols {
                                                selected = Selection::Image(cur - cols);
                                            } else {
                                                let col_idx = cur % cols;
                                                let rows = (images_len + cols - 1) / cols;
                                                let mut last_row_idx = (rows - 1) * cols + col_idx;
                                                if last_row_idx >= images_len {
                                                    last_row_idx -= cols;
                                                }
                                                selected = Selection::Image(last_row_idx);
                                            }
                                        }
                                    }
                                    Action::Down => {
                                        if dividers_on {
                                            selected = step_stop_row(selected, &groups, &collapsed, cols, true);
                                        } else if let Selection::Image(cur) = selected {
                                            if cur + cols < images_len {
                                                selected = Selection::Image(cur + cols);
                                            } else {
                                                selected = Selection::Image(cur % cols);
                                            }
                                        }
                                    }
                                    Action::PageDown => {
                                        if dividers_on {
                                            let stops = stops_list(&groups, &collapsed);
                                            if !stops.is_empty() {
                                                let pos = stops.iter().position(|&s| s == selected).unwrap_or(0);
                                                selected = stops[page_move(pos, stops.len(), page_size, true)];
                                            }
                                        } else if let Selection::Image(cur) = selected {
                                            selected = Selection::Image(page_move(cur, images_len, page_size, true));
                                        }
                                    }
                                    Action::PageUp => {
                                        if dividers_on {
                                            let stops = stops_list(&groups, &collapsed);
                                            if !stops.is_empty() {
                                                let pos = stops.iter().position(|&s| s == selected).unwrap_or(0);
                                                selected = stops[page_move(pos, stops.len(), page_size, false)];
                                            }
                                        } else if let Selection::Image(cur) = selected {
                                            selected = Selection::Image(page_move(cur, images_len, page_size, false));
                                        }
                                    }
                                    Action::Top => {
                                        if dividers_on {
                                            let stops = stops_list(&groups, &collapsed);
                                            if let Some(&first) = stops.first() {
                                                selected = first;
                                            }
                                        } else {
                                            selected = Selection::Image(0);
                                        }
                                    }
                                    Action::Bottom => {
                                        if dividers_on {
                                            let stops = stops_list(&groups, &collapsed);
                                            if let Some(&last) = stops.last() {
                                                selected = last;
                                            }
                                        } else if images_len > 0 {
                                            selected = Selection::Image(images_len - 1);
                                        }
                                    }
                                    Action::ToggleFold => {
                                        if dividers_on {
                                            let gi = match selected {
                                                Selection::Image(i) => group_of(&groups, i),
                                                Selection::Divider(g) => g,
                                            };
                                            collapsed[gi] = !collapsed[gi];
                                            selected = selection_after_toggle(selected, &groups, &collapsed);
                                        }
                                    }
                                }
                                if matches!(*action, Action::Left | Action::Right | Action::Up | Action::Down | Action::PageUp | Action::PageDown | Action::Top | Action::Bottom | Action::ToggleFold) {
                                    hover_inhibited_at = Some(mouse_pos.unwrap_or((-1, -1)));
                                }
                            }
                        }
                        

                        let effective_height = height.saturating_sub(2 * PADDING) as i32;

                        if dividers_on {
                            scroll_offset_y = scroll_to_selected_divider(selected, scroll_offset_y, height, cols, &config, &groups, &collapsed);
                        } else {
                            let selected_idx = selected_image_index(selected, &groups);
                            let current_selected_row = (selected_idx / cols) as u32;
                            let item_full_height = config.thumb_height + PADDING;

                            let selected_item_top = (current_selected_row * item_full_height) as i32;
                            let selected_item_bottom = ((current_selected_row + 1) * item_full_height) as i32;

                            if selected_item_top < scroll_offset_y {
                                scroll_offset_y = selected_item_top;
                            } else if selected_item_bottom > scroll_offset_y + effective_height {
                                 scroll_offset_y = selected_item_bottom - effective_height;
                            }

                             scroll_offset_y = scroll_offset_y.max(0).min(max_scroll_y);
                        }
                         update_needed(&scheduler_clone, &images, &config, cols, height, scroll_offset_y, &groups, &collapsed, selected_image_index(selected, &groups));
                         
                         redraw_requested = true;
                         window_clone.request_redraw();
                    }
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    let dy_px = match delta {
                        MouseScrollDelta::LineDelta(_, y) => -(y as f64) * (config.thumb_height + PADDING) as f64,
                        MouseScrollDelta::PixelDelta(p) => -p.y,
                    };
                    wheel_accum += dy_px;
                    let step = wheel_accum as i32;
                    if step != 0 {
                        wheel_accum -= step as f64;
                        let size = window_clone.inner_size();
                        let images_len = images.lock().unwrap().len();
                        let total_h = content_total_height(&config, cols, images_len, &groups, &collapsed);
                        let eff = size.height.saturating_sub(2 * PADDING) as i32;
                        scroll_offset_y = (scroll_offset_y + step).clamp(0, (total_h - eff).max(0));
                        hover_inhibited_at = Some(mouse_pos.unwrap_or((-1, -1)));
                        update_needed(&scheduler_clone, &images, &config, cols, size.height, scroll_offset_y, &groups, &collapsed, selected_image_index(selected, &groups));
                        redraw_requested = true;
                        window_clone.request_redraw();
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    let (mx, my) = (position.x as i32, position.y as i32);
                    let moved = mouse_pos.is_some_and(|prev| prev != (mx, my));
                    mouse_pos = Some((mx, my));
                    if moved {
                        hover_inhibited_at = None;
                    }
                    let size = window_clone.inner_size();
                    let images_len = images.lock().unwrap().len();
                    if let Some(grab) = scrollbar_drag {
                        let total_h = content_total_height(&config, cols, images_len, &groups, &collapsed);
                        if let Some((_, track_h, _, thumb_h)) = scrollbar_geometry(size.width, size.height, total_h, scroll_offset_y, &config) {
                            let range = track_h.saturating_sub(thumb_h) as f32;
                            if range > 0.0 {
                                let eff = size.height.saturating_sub(2 * PADDING) as i32;
                                let max_scroll = (total_h - eff).max(0) as f32;
                                let ratio = ((my - PADDING as i32 - grab) as f32 / range).clamp(0.0, 1.0);
                                scroll_offset_y = (ratio * max_scroll) as i32;
                            }
                        }
                        update_needed(&scheduler_clone, &images, &config, cols, size.height, scroll_offset_y, &groups, &collapsed, selected_image_index(selected, &groups));
                        redraw_requested = true;
                        window_clone.request_redraw();
                    } else {
                        let hit = hit_test(mx, my, size.width, size.height, cols, scroll_offset_y, &config, &groups, &collapsed, images_len);
                        if moved && hover_inhibited_at.is_none() {
                            let target = match hit {
                                HitTest::Image(idx) => Some(Selection::Image(idx)),
                                HitTest::Divider(gi) => Some(Selection::Divider(gi)),
                                _ => None,
                            };
                            if let Some(target) = target {
                                if target != selected {
                                    selected = target;
                                    update_needed(&scheduler_clone, &images, &config, cols, size.height, scroll_offset_y, &groups, &collapsed, selected_image_index(selected, &groups));
                                    redraw_requested = true;
                                    window_clone.request_redraw();
                                }
                            }
                        }
                        let zone = match hit {
                            HitTest::Image(_) | HitTest::Divider(_) => 1u8,
                            HitTest::Scrollbar => 2u8,
                            HitTest::None => 0u8,
                        };
                        if zone != cursor_zone {
                            cursor_zone = zone;
                            window_clone.set_cursor_icon(match zone {
                                1 => CursorIcon::Pointer,
                                2 => CursorIcon::Grabbing,
                                _ => CursorIcon::Default,
                            });
                        }
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    mouse_pos = None;
                    hover_inhibited_at = None;
                    scrollbar_drag = None;
                    press_pos = None;
                    press_handled = false;
                    if cursor_zone != 0 {
                        cursor_zone = 0;
                        window_clone.set_cursor_icon(CursorIcon::Default);
                    }
                }
                WindowEvent::MouseInput { state: mouse_state, button, .. } => {
                    if button == MouseButton::Left && mouse_state.is_pressed() {
                        press_pos = mouse_pos;
                        press_handled = false;
                        if std::env::var_os("IP_DEBUG").is_some() {
                            eprintln!("press mouse_pos={mouse_pos:?}");
                        }
                        if let Some((mx, my)) = mouse_pos {
                            let size = window_clone.inner_size();
                            let images_len = images.lock().unwrap().len();
                            let hit = hit_test(mx, my, size.width, size.height, cols, scroll_offset_y, &config, &groups, &collapsed, images_len);
                            if std::env::var_os("IP_DEBUG").is_some() {
                                eprintln!("press at {mx},{my} hit={hit:?} selected={selected:?}");
                            }
                            match hit {
                                HitTest::Scrollbar => {
                                    let total_h = content_total_height(&config, cols, images_len, &groups, &collapsed);
                                    if let Some((_, track_h, thumb_y, thumb_h)) = scrollbar_geometry(size.width, size.height, total_h, scroll_offset_y, &config) {
                                        let grab = if my >= thumb_y as i32 && my < (thumb_y + thumb_h) as i32 {
                                            my - thumb_y as i32
                                        } else {
                                            (thumb_h / 2) as i32
                                        };
                                        scrollbar_drag = Some(grab);
                                        press_handled = true;
                                        cursor_zone = 2;
                                        window_clone.set_cursor_icon(CursorIcon::Grabbing);
                                        let range = track_h.saturating_sub(thumb_h) as f32;
                                        if range > 0.0 {
                                            let eff = size.height.saturating_sub(2 * PADDING) as i32;
                                            let max_scroll = (total_h - eff).max(0) as f32;
                                            let ratio = ((my - PADDING as i32 - grab) as f32 / range).clamp(0.0, 1.0);
                                            scroll_offset_y = (ratio * max_scroll) as i32;
                                        }
                                        update_needed(&scheduler_clone, &images, &config, cols, size.height, scroll_offset_y, &groups, &collapsed, selected_image_index(selected, &groups));
                                        redraw_requested = true;
                                        window_clone.request_redraw();
                                    }
                                }
                                HitTest::Image(idx) => {
                                    press_handled = true;
                                    selected = Selection::Image(idx);
                                    let imgs = images.lock().unwrap();
                                    *selected_path_clone.borrow_mut() = Some(imgs[idx].path.clone());
                                    elwt.exit();
                                }
                                HitTest::Divider(gi) => {
                                    press_handled = true;
                                    collapsed[gi] = !collapsed[gi];
                                    selected = selection_after_toggle(selected, &groups, &collapsed);
                                    if dividers_on {
                                        scroll_offset_y = scroll_to_selected_divider(selected, scroll_offset_y, size.height, cols, &config, &groups, &collapsed);
                                    }
                                    update_needed(&scheduler_clone, &images, &config, cols, size.height, scroll_offset_y, &groups, &collapsed, selected_image_index(selected, &groups));
                                    redraw_requested = true;
                                    window_clone.request_redraw();
                                }
                                HitTest::None => {}
                            }
                        }
                    } else if button == MouseButton::Left {
                        if scrollbar_drag.take().is_some() {
                            hover_inhibited_at = Some(mouse_pos.unwrap_or((-1, -1)));
                            cursor_zone = 0;
                            window_clone.set_cursor_icon(CursorIcon::Default);
                        } else if !press_handled {
                            if std::env::var_os("IP_DEBUG").is_some() {
                                eprintln!("release fallback mouse_pos={mouse_pos:?} press_pos={press_pos:?}");
                            }
                            if let Some((mx, my)) = mouse_pos {
                                if press_pos.is_none() || press_pos == Some((mx, my)) {
                                    let size = window_clone.inner_size();
                                    let images_len = images.lock().unwrap().len();
                                    match hit_test(mx, my, size.width, size.height, cols, scroll_offset_y, &config, &groups, &collapsed, images_len) {
                                        HitTest::Image(idx) => {
                                            selected = Selection::Image(idx);
                                            let imgs = images.lock().unwrap();
                                            *selected_path_clone.borrow_mut() = Some(imgs[idx].path.clone());
                                            elwt.exit();
                                        }
                                        HitTest::Divider(gi) => {
                                            collapsed[gi] = !collapsed[gi];
                                            selected = selection_after_toggle(selected, &groups, &collapsed);
                                            if dividers_on {
                                                scroll_offset_y = scroll_to_selected_divider(selected, scroll_offset_y, size.height, cols, &config, &groups, &collapsed);
                                            }
                                            update_needed(&scheduler_clone, &images, &config, cols, size.height, scroll_offset_y, &groups, &collapsed, selected_image_index(selected, &groups));
                                            redraw_requested = true;
                                            window_clone.request_redraw();
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                        press_handled = false;
                        press_pos = None;
                    }
                }
                WindowEvent::Focused(focused) => {
                    if std::env::var_os("IP_DEBUG").is_some() {
                        eprintln!("focused={focused}");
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
                    draw_frame(buffer.pixels(), stride, width, height, &thumbnails, selected, &config, scroll_offset_y, cols, &groups, &collapsed, divider_font.as_ref());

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
    fn group_by_directory_orders_and_labels() {
        let folder = Path::new("/tmp/x");
        let paths = ["/tmp/x/a.jpg", "/tmp/x/sub/b.jpg", "/tmp/x/c.jpg", "/tmp/x/sub/d.jpg", "/tmp/x/sub/inner/e.jpg"]
            .iter().map(PathBuf::from).collect();
        let (ordered, groups) = group_by_directory(paths, folder);
        let names: Vec<String> = ordered.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["a.jpg", "c.jpg", "b.jpg", "d.jpg", "e.jpg"]);
        let labels: Vec<(&str, usize, usize)> = groups.iter().map(|g| (g.label.as_str(), g.start, g.count)).collect();
        assert_eq!(labels, [("x", 0, 2), ("sub", 2, 2), ("sub/inner", 4, 1)]);
    }

    #[test]
    fn build_layout_positions() {
        let config = Config::default();
        let groups = vec![
            Group { label: "a".into(), start: 0, count: 5 },
            Group { label: "b".into(), start: 5, count: 2 },
        ];
        let cells = build_layout(&groups, &[false, true], 2, &config);
        let ys: Vec<i32> = cells.iter().map(|c| c.y).collect();
        assert_eq!(ys, [10, 48, 48, 170, 170, 292, 414]);
        assert!(matches!(cells[6].kind, CellKind::Divider(1)));
        assert!(matches!(cells[3].kind, CellKind::Image(2, 0)));
    }

    #[test]
    fn divider_navigation() {
        let groups = vec![
            Group { label: "a".into(), start: 0, count: 5 },
            Group { label: "b".into(), start: 5, count: 2 },
        ];
        let collapsed = [false, true];
        assert_eq!(stops_list(&groups, &collapsed), [
            Selection::Divider(0),
            Selection::Image(0), Selection::Image(1), Selection::Image(2), Selection::Image(3), Selection::Image(4),
            Selection::Divider(1),
        ]);
        assert_eq!(step_stop(Selection::Image(4), &groups, &collapsed, true), Selection::Divider(1));
        assert_eq!(step_stop(Selection::Divider(1), &groups, &collapsed, true), Selection::Divider(0));
        assert_eq!(step_stop(Selection::Divider(0), &groups, &collapsed, false), Selection::Divider(1));
        assert_eq!(step_stop_row(Selection::Image(3), &groups, &collapsed, 2, true), Selection::Image(4));
        assert_eq!(step_stop_row(Selection::Image(4), &groups, &collapsed, 2, true), Selection::Divider(1));
        assert_eq!(step_stop_row(Selection::Divider(1), &groups, &collapsed, 2, true), Selection::Divider(0));
        assert_eq!(step_stop_row(Selection::Image(0), &groups, &collapsed, 2, false), Selection::Divider(0));
        assert_eq!(step_stop_row(Selection::Divider(0), &groups, &collapsed, 2, false), Selection::Divider(1));
        assert_eq!(selection_after_toggle(Selection::Image(2), &groups, &[true, true]), Selection::Divider(0));
        assert_eq!(selection_after_toggle(Selection::Divider(1), &groups, &[true, true]), Selection::Divider(1));
        assert_eq!(selection_after_toggle(Selection::Image(2), &groups, &[false, true]), Selection::Image(2));
    }

    #[test]
    fn dividers_active_needs_two_groups() {
        let mut config = Config::default();
        let one = vec![Group { label: "x".into(), start: 0, count: 3 }];
        let two = vec![
            Group { label: "x".into(), start: 0, count: 3 },
            Group { label: "y".into(), start: 3, count: 2 },
        ];
        assert!(dividers_active(&config, &two));
        config.directory_dividers = false;
        assert!(!dividers_active(&config, &two));
        config.directory_dividers = true;
        assert!(!dividers_active(&config, &[]));
        assert!(!dividers_active(&config, &one));
        assert!(dividers_active(&config, &two));
    }

    #[test]
    fn hit_test_flat() {
        let config = Config::default();
        let (groups, collapsed): (&[Group], &[bool]) = (&[], &[]);
        assert_eq!(hit_test(50, 15, 640, 480, 3, 0, &config, groups, collapsed, 30), HitTest::Image(0));
        assert_eq!(hit_test(250, 15, 640, 480, 3, 0, &config, groups, collapsed, 30), HitTest::Image(1));
        assert_eq!(hit_test(200, 15, 640, 480, 3, 0, &config, groups, collapsed, 30), HitTest::None);
        assert_eq!(hit_test(50, 125, 640, 480, 3, 0, &config, groups, collapsed, 30), HitTest::None);
        assert_eq!(hit_test(50, 137, 640, 480, 3, 0, &config, groups, collapsed, 30), HitTest::Image(3));
        assert_eq!(hit_test(635, 100, 640, 480, 3, 0, &config, groups, collapsed, 30), HitTest::Scrollbar);
        assert_eq!(hit_test(10, 15, 640, 480, 3, 0, &config, groups, collapsed, 30), HitTest::None);
    }

    #[test]
    fn hit_test_dividers() {
        let mut config = Config::default();
        config.directory_dividers = true;
        let groups = vec![
            Group { label: "a".into(), start: 0, count: 5 },
            Group { label: "b".into(), start: 5, count: 2 },
        ];
        let collapsed = [false, true];
        assert_eq!(hit_test(120, 20, 640, 480, 2, 0, &config, &groups, &collapsed, 7), HitTest::Divider(0));
        assert_eq!(hit_test(120, 60, 640, 480, 2, 0, &config, &groups, &collapsed, 7), HitTest::Image(0));
        assert_eq!(hit_test(120, 430, 640, 480, 2, 0, &config, &groups, &collapsed, 7), HitTest::Divider(1));
        assert_eq!(hit_test(111, 20, 640, 480, 2, 0, &config, &groups, &collapsed, 7), HitTest::Divider(0));
        assert_eq!(hit_test(110, 20, 640, 480, 2, 0, &config, &groups, &collapsed, 7), HitTest::None);
        assert_eq!(hit_test(527, 20, 640, 480, 2, 0, &config, &groups, &collapsed, 7), HitTest::Divider(0));
        assert_eq!(hit_test(528, 20, 640, 480, 2, 0, &config, &groups, &collapsed, 7), HitTest::None);
    }

    #[test]
    fn scrollbar_geometry_values() {
        let config = Config::default();
        assert_eq!(scrollbar_geometry(640, 480, 1230, 0, &config), Some((630, 460, 10, 172)));
        assert_eq!(scrollbar_geometry(640, 480, 1230, 770, &config), Some((630, 460, 298, 172)));
        assert_eq!(scrollbar_geometry(640, 480, 460, 0, &config), None);
    }

    #[test]
    fn exif_thumbnail_absent() {
        assert_eq!(exif_thumbnail_bytes(b"\xFF\xD8\xFF\xDA"), None);
        assert_eq!(exif_thumbnail_bytes(b"not a jpeg"), None);
        assert_eq!(exif_thumbnail_bytes(&[]), None);
    }
}
