//! Icones et miniatures reelles via le shell Windows (IShellItemImageFactory).
//! Chargement en arriere-plan (4 threads), cache partage, le rendu ne bloque jamais.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW,
    HGDIOBJ, ReleaseDC,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, IBindCtx};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::core::PCWSTR;

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    path: PathBuf,
    px: i32,
    thumbnail: bool,
}

struct Request {
    key: Key,
}

/// Memoire maximale des images gardees (RGBA decode). Au-dela, les moins recemment affichees sont oubliees.
const BUDGET: usize = 160 * 1024 * 1024;

#[derive(Default)]
struct State {
    /// Image (ou None si le shell n'en a pas) et date du dernier usage.
    ready: HashMap<Key, (Option<Arc<RenderImage>>, u64)>,
    pending: HashSet<Key>,
    bytes: usize,
    tick: u64,
    /// Images oubliees : leur texture doit etre retiree de l'atlas du GPU (`take_evicted`).
    evicted: Vec<Arc<RenderImage>>,
}

fn image_bytes(img: &Option<Arc<RenderImage>>) -> usize {
    img.as_ref().map(|i| {
        let s = i.size(0);
        (s.width.0.max(0) as usize) * (s.height.0.max(0) as usize) * 4
    }).unwrap_or(0)
}

impl State {
    fn insert(&mut self, key: Key, image: Option<Arc<RenderImage>>) {
        self.tick += 1;
        self.bytes += image_bytes(&image);
        if let Some((old, _)) = self.ready.insert(key, (image, self.tick)) {
            self.bytes = self.bytes.saturating_sub(image_bytes(&old));
            self.evicted.extend(old);
        }
        if self.bytes > BUDGET {
            // Oublie les plus anciennes jusqu'aux trois quarts du budget.
            let mut by_age: Vec<(u64, Key)> = self.ready.iter().map(|(k, (_, t))| (*t, k.clone())).collect();
            by_age.sort_unstable_by_key(|(t, _)| *t);
            for (_, k) in by_age {
                if self.bytes <= BUDGET / 4 * 3 {
                    break;
                }
                if let Some((img, _)) = self.ready.remove(&k) {
                    self.bytes = self.bytes.saturating_sub(image_bytes(&img));
                    self.evicted.extend(img);
                }
            }
        }
    }
}

/// Cache d'icones partage entre l'UI et les threads de chargement.
#[derive(Clone)]
pub struct IconCache {
    state: Arc<Mutex<State>>,
    requests: flume::Sender<Request>,
}

impl IconCache {
    /// Lance les threads de chargement. `done` recoit un signal par image prete.
    pub fn new(done: flume::Sender<()>) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = flume::unbounded::<Request>();
        for _ in 0..4 {
            let rx = rx.clone();
            let state = state.clone();
            let done = done.clone();
            std::thread::spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                }
                while let Ok(req) = rx.recv() {
                    let image = mac_folder_image(&req.key.path, req.key.px)
                        .or_else(|| shell_image(&req.key.path, req.key.px, req.key.thumbnail));
                    let mut s = state.lock().unwrap();
                    s.pending.remove(&req.key);
                    s.insert(req.key, image);
                    drop(s);
                    let _ = done.send(());
                }
            });
        }
        Self { state, requests: tx }
    }

    /// Oublie toutes les images (apres modification de fichiers).
    pub fn clear_all(&self) {
        let mut s = self.state.lock().unwrap();
        let old: Vec<_> = s.ready.drain().filter_map(|(_, (img, _))| img).collect();
        s.evicted.extend(old);
        s.bytes = 0;
    }

    /// Images oubliees depuis le dernier appel : l'appelant les retire de l'atlas du GPU (`cx.drop_image`),
    /// sinon leurs textures resteraient en memoire video.
    pub fn take_evicted(&self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.state.lock().unwrap().evicted)
    }

    /// Retourne l'image si elle est prete ; sinon la demande en arriere-plan et retourne None.
    pub fn get(&self, path: &Path, px: i32, thumbnail: bool) -> Option<Arc<RenderImage>> {
        let key = Key { path: path.to_path_buf(), px, thumbnail };
        let mut s = self.state.lock().unwrap();
        s.tick += 1;
        let now = s.tick;
        if let Some((img, used)) = s.ready.get_mut(&key) {
            *used = now;
            return img.clone();
        }
        if s.pending.insert(key.clone()) {
            let _ = self.requests.send(Request { key });
        }
        None
    }
}

fn shell_image(path: &Path, px: i32, thumbnail: bool) -> Option<Arc<RenderImage>> {
    // Raccourcis (.lnk) : pas de miniature, seulement l'icone de l'application visee.
    let thumbnail = thumbnail && path.extension().map(|e| !e.eq_ignore_ascii_case("lnk")).unwrap_or(true);
    unsafe {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None::<&IBindCtx>).ok()?;
        let flags = if thumbnail { SIIGBF_BIGGERSIZEOK } else { SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY };
        let hbmp = factory.GetImage(SIZE { cx: px, cy: px }, flags).ok()?;

        let mut bm = BITMAP::default();
        GetObjectW(HGDIOBJ(hbmp.0), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void));
        let (w, h) = (bm.bmWidth, bm.bmHeight.saturating_abs());
        // Taille plausible seulement : le calcul du tampon ne doit jamais deborder.
        if w <= 0 || h <= 0 || w > 4096 || h > 4096 {
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
            return None;
        }

        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // de haut en bas
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
        let hdc = GetDC(None);
        let lines = GetDIBits(hdc, hbmp, 0, h as u32, Some(buf.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, hdc);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        if lines == 0 {
            return None;
        }

        // Le shell fournit du BGRA pre-multiplie ; GPUI attend du BGRA non pre-multiplie.
        for p in buf.chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a > 0 && a < 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        let image = RgbaImage::from_raw(w as u32, h as u32, buf)?;
        Some(Arc::new(RenderImage::new(vec![Frame::new(image)])))
    }
}

// ---- Liquid Glass dimensional blue-violet folder icons ----

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn sdf_round_rect(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> f32 {
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let hx = (x1 - x0) * 0.5 - r;
    let hy = (y1 - y0) * 0.5 - r;
    let dx = (px - cx).abs() - hx;
    let dy = (py - cy).abs() - hy;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
}

fn blend_over(dst: &mut [u8; 4], r: f32, g: f32, b: f32, a: f32) {
    if a <= 0.001 {
        return;
    }
    let da = dst[3] as f32 / 255.0;
    let out_a = a + da * (1.0 - a);
    if out_a <= 0.001 {
        return;
    }
    let mix = |dc: u8, sc: f32| -> u8 {
        let v = (sc * a + (dc as f32) * da * (1.0 - a)) / out_a;
        v.round().clamp(0.0, 255.0) as u8
    };
    // Stored as BGRA for GPUI RenderImage.
    dst[0] = mix(dst[0], b);
    dst[1] = mix(dst[1], g);
    dst[2] = mix(dst[2], r);
    dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
}

fn render_liquid_folder(size: u32, key: &str) -> RgbaImage {
    let mut img = RgbaImage::new(size, size);
    let s = size as f32;
    let aa = 1.25 / s;
    let is_downloads = key == "Downloads";

    for y in 0..size {
        for x in 0..size {
            let nx = (x as f32 + 0.5) / s;
            let ny = (y as f32 + 0.5) / s;
            let mut px_bgra = [0u8, 0, 0, 0];

            // 1. Soft grounding shadow below folder.
            let sh_d = sdf_round_rect(nx, ny - 0.018, 0.09, 0.72, 0.91, 0.875, 0.08);
            let sh_a = (1.0 - smoothstep(-0.02, 0.04, sh_d)) * 0.18;
            blend_over(&mut px_bgra, 18.0, 32.0, 82.0, sh_a);

            // 2. Rear panel + top-left tab with smooth shoulder.
            let tab_d = sdf_round_rect(nx, ny, 0.08, 0.145, 0.43, 0.36, 0.055);
            let body_d = sdf_round_rect(nx, ny, 0.08, 0.215, 0.92, 0.84, 0.085);
            // Smooth union (k = 0.03) between tab and rear body.
            let k = 0.035;
            let h = (0.5 + 0.5 * (body_d - tab_d) / k).clamp(0.0, 1.0);
            let rear_d = body_d * (1.0 - h) + tab_d * h - k * h * (1.0 - h);
            let rear_a = 1.0 - smoothstep(-aa, aa, rear_d);
            if rear_a > 0.001 {
                let t = ((ny - 0.145) / 0.70).clamp(0.0, 1.0);
                let rr = 96.0 * (1.0 - t) + 70.0 * t;
                let rg = 136.0 * (1.0 - t) + 105.0 * t;
                let rb = 242.0 * (1.0 - t) + 220.0 * t;
                blend_over(&mut px_bgra, rr, rg, rb, rear_a);
                // Subtle top rim highlight on rear tab/body.
                let rim = (1.0 - (rear_d.abs() / (aa * 2.2)).clamp(0.0, 1.0)) * (1.0 - smoothstep(0.14, 0.30, ny));
                blend_over(&mut px_bgra, 178.0, 204.0, 255.0, rim * 0.45 * rear_a);
            }

            // 3. Peeking white/cream paper sheet nestled between panels.
            let paper_top = if is_downloads { 0.245 } else { 0.265 };
            let paper_d = sdf_round_rect(nx, ny, 0.135, paper_top, 0.865, 0.46, 0.042);
            let paper_a = (1.0 - smoothstep(-aa, aa, paper_d)) * rear_a.max(0.95);
            if paper_a > 0.001 {
                let pt = ((ny - paper_top) / 0.12).clamp(0.0, 1.0);
                let pr = 246.0 - pt * 18.0;
                let pg = 248.0 - pt * 16.0;
                let pb = 252.0 - pt * 10.0;
                blend_over(&mut px_bgra, pr, pg, pb, paper_a);
            }

            // 4. Subtle contact shadow under front panel lip.
            let lip_sh_d = sdf_round_rect(nx, ny + 0.01, 0.085, 0.295, 0.915, 0.40, 0.085);
            let lip_sh_a = (1.0 - smoothstep(-0.01, 0.02, lip_sh_d)) * 0.14;
            blend_over(&mut px_bgra, 25.0, 48.0, 128.0, lip_sh_a);

            // 5. Front panel with periwinkle-blue vertical gradient and soft upper specular edge.
            let front_d = sdf_round_rect(nx, ny, 0.08, 0.305, 0.92, 0.865, 0.088);
            let front_a = 1.0 - smoothstep(-aa, aa, front_d);
            if front_a > 0.001 {
                let t = ((ny - 0.305) / 0.56).clamp(0.0, 1.0);
                // Top #7DA3FF -> Mid #6B92FB -> Bottom #547CF2
                let fr = 125.0 * (1.0 - t) + 84.0 * t;
                let fg = 163.0 * (1.0 - t) + 124.0 * t;
                let fb = 255.0 * (1.0 - t) + 242.0 * t;
                blend_over(&mut px_bgra, fr, fg, fb, front_a);

                // Soft upper-edge specular highlight along top lip of front panel.
                let top_band = 1.0 - smoothstep(0.305, 0.335, ny);
                let inner_edge = 1.0 - smoothstep(-0.018, 0.0, front_d);
                let spec_a = top_band * inner_edge * 0.42 * front_a;
                blend_over(&mut px_bgra, 200.0, 222.0, 255.0, spec_a);
            }

            img.put_pixel(x, y, image::Rgba(px_bgra));
        }
    }
    img
}

/// Icone de dossier Liquid Glass pour `path` ; None si ce n'est pas un dossier.
fn mac_folder_image(path: &Path, px: i32) -> Option<Arc<RenderImage>> {
    use std::sync::OnceLock;
    static CACHE: OnceLock<Mutex<HashMap<(&'static str, i32), Option<Arc<RenderImage>>>>> = OnceLock::new();
    if path.parent().is_none() || !path.is_dir() {
        return None; // racine de disque ou fichier : icone du shell
    }
    let home = crate::fs::home_dir();
    let key = ["Desktop", "Documents", "Downloads", "Videos", "Music", "Pictures"]
        .into_iter()
        .find(|k| path == home.join(k))
        .unwrap_or("generic");
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
    cache
        .entry((key, px))
        .or_insert_with(|| {
            let target = (px.max(16) as u32).min(256);
            // Render at 2x (capped at 256) for crisp anti-aliased edges.
            let render_sz = (target * 2).min(256);
            let bgra = render_liquid_folder(render_sz, key);
            let final_bgra = if render_sz != target {
                image::imageops::resize(&bgra, target, target, image::imageops::FilterType::Lanczos3)
            } else {
                bgra
            };
            Some(Arc::new(RenderImage::new(vec![Frame::new(final_bgra)])))
        })
        .clone()
}
