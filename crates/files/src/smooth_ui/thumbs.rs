//! Keep one thumbnail per file version so zooming can reuse the same bitmap.
use crate::smooth_ui::icons;
use smooth_compose::Bitmap;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use windows::core::PCWSTR;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetObjectW, BITMAP,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
    SIIGBF_THUMBNAILONLY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_SMOOTH_THUMB: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 0x410;
const DECODE_PX: i32 = 256;
const MAX_CACHED: usize = 240;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ThumbKey {
    pub path: PathBuf,
    pub modified: u64,
    pub size: u64,
    pub icon_only: bool,
}

struct ReadyThumb {
    key: ThumbKey,
    w: u32,
    h: u32,
    bgra: Vec<u8>,
}

pub struct ThumbCache {
    map: HashMap<ThumbKey, Option<Rc<Bitmap>>>,
    order: VecDeque<ThumbKey>,
    pending: HashSet<ThumbKey>,
    tx: Sender<(isize, ThumbKey)>,
    ready: Arc<Mutex<Vec<ReadyThumb>>>,
}

impl ThumbCache {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<(isize, ThumbKey)>();
        let ready: Arc<Mutex<Vec<ReadyThumb>>> = Arc::new(Mutex::new(Vec::new()));
        let ready_worker = ready.clone();
        let _ = std::thread::Builder::new().name("smooth-thumbs".into()).spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            while let Ok((hwnd, key)) = rx.recv() {
                if let Some(decoded) = decode_thumbnail(&key.path, DECODE_PX, key.icon_only) {
                    let mut q = ready_worker.lock().unwrap_or_else(|e| e.into_inner());
                    q.push(ReadyThumb { key, w: decoded.0, h: decoded.1, bgra: decoded.2 });
                    drop(q);
                    if hwnd != 0 {
                        PostMessageW(hwnd as _, WM_SMOOTH_THUMB, 0, 0);
                    }
                } else {
                    let mut q = ready_worker.lock().unwrap_or_else(|e| e.into_inner());
                    q.push(ReadyThumb { key, w: 0, h: 0, bgra: Vec::new() });
                }
            }
            CoUninitialize();
        });
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
            pending: HashSet::new(),
            tx,
            ready,
        }
    }

    pub fn drain(&mut self) -> bool {
        let batch = {
            let mut q = self.ready.lock().unwrap_or_else(|e| e.into_inner());
            if q.is_empty() {
                return false;
            }
            std::mem::take(&mut *q)
        };
        let mut any_new = false;
        for item in batch {
            self.pending.remove(&item.key);
            if item.w > 0 && item.h > 0 && item.bgra.len() == (item.w * item.h * 4) as usize {
                let bmp = Bitmap::new(item.w, item.h, item.bgra);
                bmp.pack();
                self.insert(item.key, Some(bmp));
                any_new = true;
            } else {
                self.insert(item.key, None);
            }
        }
        any_new
    }

    fn insert(&mut self, key: ThumbKey, val: Option<Rc<Bitmap>>) {
        if !self.map.contains_key(&key) {
            self.order.push_back(key.clone());
        }
        self.map.insert(key, val);
        while self.order.len() > MAX_CACHED {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
    }

    /// Returns cached thumbnail (or Windows shell icon when `windows_icons` is true).
    pub fn get_or_request(&mut self, hwnd: isize, path: &Path, name: &str, is_dir: bool, modified: u64, size: u64, windows_icons: bool) -> Option<Rc<Bitmap>> {
        let thumb = icons::wants_thumbnail(name, is_dir);
        if !thumb && !windows_icons {
            return None;
        }
        let icon_only = !thumb;
        let key = ThumbKey { path: path.to_path_buf(), modified: if icon_only { 0 } else { modified }, size: if icon_only { 0 } else { size }, icon_only };
        if let Some(found) = self.map.get(&key) {
            return found.clone();
        }
        if self.pending.len() < 128 && self.pending.insert(key.clone()) {
            let _ = self.tx.send((hwnd, key));
        }
        None
    }
}

/// Decodes a thumbnail or default Windows shell icon into premultiplied BGRA pixels (`w, h, bytes`).
fn decode_thumbnail(path: &Path, max_px: i32, icon_only: bool) -> Option<(u32, u32, Vec<u8>)> {
    let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let flags = if icon_only {
            SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK
        } else {
            SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK
        };
        let px = if icon_only { 64 } else { max_px };
        let hbmp = factory.GetImage(SIZE { cx: px, cy: px }, flags).ok()?;
        let out = hbitmap_to_premul_bgra(hbmp);
        let _ = DeleteObject(hbmp.into());
        out
    }
}

unsafe fn hbitmap_to_premul_bgra(hbmp: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, GetDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(hbmp.into(), size_of::<BITMAP>() as i32, Some((&raw mut bm).cast())) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
        if w <= 0 || h <= 0 || w > 1024 || h > 1024 {
            return None;
        }
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(None);
        if dc.0.is_null() {
            return None;
        }
        let copied = GetDIBits(dc, hbmp, 0, h as u32, Some(buf.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        if copied == 0 {
            return None;
        }
        // Shell thumbnails sometimes leave alpha at 0 even for opaque pixels.
        let any_alpha = buf.chunks_exact(4).any(|p| p[3] != 0);
        if !any_alpha {
            for p in buf.chunks_exact_mut(4) {
                p[3] = 255;
            }
        } else {
            // Ensure premultiplied BGRA for Direct2D.
            for p in buf.chunks_exact_mut(4) {
                let a = p[3] as u32;
                if a < 255 {
                    p[0] = ((p[0] as u32 * a + 127) / 255) as u8;
                    p[1] = ((p[1] as u32 * a + 127) / 255) as u8;
                    p[2] = ((p[2] as u32 * a + 127) / 255) as u8;
                }
            }
        }
        Some((w as u32, h as u32, buf))
    }
}
