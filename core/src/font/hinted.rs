//! Hinted rasterization of device font glyphs.
//!
//! Device fonts are normally drawn as vector outlines, which at small sizes looks thin and
//! blurry compared to Flash Player, where the OS rasterizes device text with hinting at the
//! final pixel size. This renders such glyphs with TrueType hinting (or the auto-hinter) at
//! their actual on-screen size and caches the coverage bitmaps in a font atlas.

use crate::font::{FontAtlas, FontAtlasGlyph, FontFileData};
use ab_glyph_rasterizer::{Rasterizer, point};
use ruffle_render::bitmap::{Bitmap, BitmapFormat, BitmapSize};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{
    DrawSettings, Engine, HintingInstance, HintingOptions, OutlinePen, SmoothMode, Target,
};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::cell::RefCell;
use swf::Twips;

/// Sizes outside of this range use the vector path: tiny text gains nothing from hinting,
/// and large text looks fine without it while wasting atlas space.
const MIN_PPEM: f32 = 4.0;
const MAX_PPEM: f32 = 128.0;

/// How many sizes of a single glyph are kept around.
const MAX_CACHED_SIZES: usize = 4;

/// How many hinting instances (one per font and size) are kept around.
const MAX_CACHED_HINTERS: usize = 16;

thread_local! {
    static ATLAS: FontAtlas = FontAtlas::new(
        BitmapSize { width: 1024, height: 1024 },
        BitmapFormat::Rgba,
    );

    static HINTERS: RefCell<Vec<(HinterKey, Option<HintingInstance>)>> =
        const { RefCell::new(Vec::new()) };
}

pub fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("RUFFLE_NO_HINTED_TEXT").is_none())
}

/// Hinting style, selectable with `RUFFLE_TEXT_HINTING` (`auto`, `mono`, `light`,
/// `interpreter` or `none`). The default auto-hinter snaps stems and bars to the pixel grid
/// in both directions, which is closest to how Flash Player's device text looks.
fn hinting_options() -> Option<HintingOptions> {
    static OPTIONS: std::sync::OnceLock<Option<HintingOptions>> = std::sync::OnceLock::new();
    OPTIONS
        .get_or_init(|| {
            let auto = |target| HintingOptions {
                engine: Engine::Auto(None),
                target,
            };
            match std::env::var("RUFFLE_TEXT_HINTING").as_deref() {
                Ok("none") => None,
                Ok("mono") => Some(auto(Target::Mono)),
                Ok("light") => Some(auto(Target::from(SmoothMode::Light))),
                Ok("interpreter") => Some(HintingOptions {
                    engine: Engine::AutoFallback,
                    target: Target::from(SmoothMode::Normal),
                }),
                _ => Some(auto(Target::from(SmoothMode::Normal))),
            }
        })
        .clone()
}

/// Exponent applied to glyph coverage; values above 1 make text bolder.
fn coverage_gamma() -> f32 {
    static GAMMA: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *GAMMA.get_or_init(|| {
        std::env::var("RUFFLE_TEXT_GAMMA")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|g| *g > 0.0)
            .unwrap_or(1.0)
    })
}

#[derive(Clone, PartialEq)]
struct HinterKey {
    data: *const u8,
    font_index: u32,
    ppem_64: u32,
}

/// A rasterized glyph, positioned relative to the glyph origin on the baseline.
#[derive(Clone, Debug)]
pub struct HintedGlyphBitmap {
    pub atlas_glyph: FontAtlasGlyph,
    /// Offset in pixels from the origin to the left edge of the bitmap.
    pub left: i32,
    /// Offset in pixels from the origin up to the top edge of the bitmap.
    pub top: i32,
}

/// What's needed to rasterize a glyph of a device font at any size.
#[derive(Clone, Debug)]
pub struct HintedGlyphSource {
    data: FontFileData,
    font_index: u32,
    glyph_id: u32,
    units_per_em: f32,
    cache: RefCell<Vec<(u32, Option<HintedGlyphBitmap>)>>,
}

impl HintedGlyphSource {
    pub fn new(data: FontFileData, font_index: u32, glyph_id: u32, units_per_em: f32) -> Self {
        Self {
            data,
            font_index,
            glyph_id,
            units_per_em,
            cache: RefCell::new(Vec::new()),
        }
    }

    /// Converts the horizontal scale of a glyph's render matrix (font units are treated
    /// as twips) into pixels per em, if that's a size we hint at.
    pub fn ppem_for_scale(&self, scale: f32) -> Option<f32> {
        // Like GDI, rasterize at whole pixel sizes; hinting is designed for those.
        let ppem = (scale * self.units_per_em / Twips::TWIPS_PER_PIXEL as f32).round();
        (MIN_PPEM..=MAX_PPEM).contains(&ppem).then_some(ppem)
    }

    /// Returns the glyph rasterized at the given size, or `None` if it has no ink.
    pub fn bitmap(&self, ppem: f32) -> Option<HintedGlyphBitmap> {
        // Quantize to 1/64 px, like FreeType's 26.6 sizes.
        let ppem_64 = (ppem * 64.0).round() as u32;
        let mut cache = self.cache.borrow_mut();
        if let Some(pos) = cache.iter().position(|(size, _)| *size == ppem_64) {
            let entry = cache.remove(pos);
            let result = entry.1.clone();
            cache.push(entry);
            return result;
        }
        let result = self.rasterize(ppem_64);
        if cache.len() >= MAX_CACHED_SIZES {
            cache.remove(0);
        }
        cache.push((ppem_64, result.clone()));
        result
    }

    fn rasterize(&self, ppem_64: u32) -> Option<HintedGlyphBitmap> {
        let font = FontRef::from_index(&self.data, self.font_index).ok()?;
        let outlines = font.outline_glyphs();
        let outline = outlines.get(GlyphId::new(self.glyph_id))?;
        let size = Size::new(ppem_64 as f32 / 64.0);

        let mut pen = PathCollector::default();
        let drew = with_hinter(&self.data, self.font_index, ppem_64, |hinter| {
            let settings = match hinter {
                Some(hinter) => DrawSettings::hinted(hinter, false),
                None => DrawSettings::unhinted(size, LocationRef::default()),
            };
            outline.draw(settings, &mut pen).is_ok()
        });
        if !drew || pen.segments.is_empty() {
            return None;
        }

        let (left, bottom, right, top) = pen.pixel_bounds()?;
        let width = (right - left) as usize;
        let height = (top - bottom) as usize;
        if width == 0 || height == 0 || width > 1024 || height > 1024 {
            return None;
        }

        // Skrifa outlines are y-up with the origin on the baseline; the bitmap is y-down.
        let to_bitmap = |x: f32, y: f32| point(x - left as f32, top as f32 - y);
        let mut rasterizer = Rasterizer::new(width, height);
        for segment in &pen.segments {
            match *segment {
                Segment::Line(a, b) => {
                    rasterizer.draw_line(to_bitmap(a.0, a.1), to_bitmap(b.0, b.1))
                }
                Segment::Quad(a, c, b) => rasterizer.draw_quad(
                    to_bitmap(a.0, a.1),
                    to_bitmap(c.0, c.1),
                    to_bitmap(b.0, b.1),
                ),
                Segment::Cubic(a, c0, c1, b) => rasterizer.draw_cubic(
                    to_bitmap(a.0, a.1),
                    to_bitmap(c0.0, c0.1),
                    to_bitmap(c1.0, c1.1),
                    to_bitmap(b.0, b.1),
                ),
            }
        }

        let gamma = coverage_gamma();
        let mut pixels = vec![0u8; width * height * 4];
        let mut has_ink = false;
        rasterizer.for_each_pixel(|index, coverage| {
            let mut coverage = coverage.clamp(0.0, 1.0);
            if gamma != 1.0 {
                coverage = coverage.powf(1.0 / gamma);
            }
            let value = (coverage * 255.0).round() as u8;
            if value != 0 {
                has_ink = true;
                // Premultiplied white; the text color is applied through the color transform.
                pixels[index * 4..index * 4 + 4].fill(value);
            }
        });
        if !has_ink {
            return None;
        }

        let bitmap = Bitmap::new(width as u32, height as u32, BitmapFormat::Rgba, pixels);
        let atlas_glyph = ATLAS.with(|atlas| {
            atlas.new_glyph(
                bitmap,
                Twips::from_pixels_i32(left),
                Twips::from_pixels_i32(-top),
            )
        });
        Some(HintedGlyphBitmap {
            atlas_glyph,
            left,
            top,
        })
    }
}

/// Runs `f` with a hinting instance for the given font and size, creating it if needed.
/// `f` receives `None` if the font can't be hinted.
fn with_hinter<R>(
    data: &FontFileData,
    font_index: u32,
    ppem_64: u32,
    f: impl FnOnce(Option<&HintingInstance>) -> R,
) -> R {
    let key = HinterKey {
        data: data.as_ptr(),
        font_index,
        ppem_64,
    };
    HINTERS.with(|hinters| {
        let mut hinters = hinters.borrow_mut();
        let index = match hinters.iter().position(|(k, _)| *k == key) {
            Some(index) => index,
            None => {
                let instance = hinting_options().and_then(|options| {
                    let font = FontRef::from_index(data, font_index).ok()?;
                    HintingInstance::new(
                        &font.outline_glyphs(),
                        Size::new(ppem_64 as f32 / 64.0),
                        LocationRef::default(),
                        options,
                    )
                    .ok()
                });
                if hinters.len() >= MAX_CACHED_HINTERS {
                    hinters.remove(0);
                }
                hinters.push((key, instance));
                hinters.len() - 1
            }
        };
        f(hinters[index].1.as_ref())
    })
}

#[derive(Clone, Copy)]
enum Segment {
    Line((f32, f32), (f32, f32)),
    Quad((f32, f32), (f32, f32), (f32, f32)),
    Cubic((f32, f32), (f32, f32), (f32, f32), (f32, f32)),
}

#[derive(Default)]
struct PathCollector {
    segments: Vec<Segment>,
    start: (f32, f32),
    current: (f32, f32),
}

impl PathCollector {
    fn close_contour(&mut self) {
        if self.current != self.start {
            self.segments.push(Segment::Line(self.current, self.start));
            self.current = self.start;
        }
    }

    /// Integer pixel bounds `(left, bottom, right, top)` of all points (y-up).
    fn pixel_bounds(&self) -> Option<(i32, i32, i32, i32)> {
        let mut min = (f32::MAX, f32::MAX);
        let mut max = (f32::MIN, f32::MIN);
        let mut add = |p: (f32, f32)| {
            min = (min.0.min(p.0), min.1.min(p.1));
            max = (max.0.max(p.0), max.1.max(p.1));
        };
        for segment in &self.segments {
            match *segment {
                Segment::Line(a, b) => {
                    add(a);
                    add(b);
                }
                Segment::Quad(a, c, b) => {
                    add(a);
                    add(c);
                    add(b);
                }
                Segment::Cubic(a, c0, c1, b) => {
                    add(a);
                    add(c0);
                    add(c1);
                    add(b);
                }
            }
        }
        if min.0 > max.0 || min.1 > max.1 || !min.0.is_finite() || !max.1.is_finite() {
            return None;
        }
        Some((
            min.0.floor() as i32,
            min.1.floor() as i32,
            max.0.ceil() as i32,
            max.1.ceil() as i32,
        ))
    }
}

impl OutlinePen for PathCollector {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close_contour();
        self.start = (x, y);
        self.current = (x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.segments.push(Segment::Line(self.current, (x, y)));
        self.current = (x, y);
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.segments
            .push(Segment::Quad(self.current, (cx0, cy0), (x, y)));
        self.current = (x, y);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.segments
            .push(Segment::Cubic(self.current, (cx0, cy0), (cx1, cy1), (x, y)));
        self.current = (x, y);
    }

    fn close(&mut self) {
        self.close_contour();
    }
}
