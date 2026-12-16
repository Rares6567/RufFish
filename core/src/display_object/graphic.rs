use crate::avm1::Object as Avm1Object;
use crate::avm2::{
    Activation as Avm2Activation, Avm2, ClassObject as Avm2ClassObject,
    StageObject as Avm2StageObject,
};
use crate::context::{RenderContext, UpdateContext};
use crate::display_object::{BoundsMode, DisplayObjectBase};
use crate::drawing::Drawing;
use crate::library::MovieLibrarySource;
use crate::prelude::*;
use crate::tag_utils::SwfMovie;
use crate::tessellation_cache::TessellationCache;
use crate::vminterface::Instantiator;
use core::fmt;
use gc_arena::barrier::unlock;
use gc_arena::lock::Lock;
use gc_arena::{Collect, Gc, Mutation};
use ruffle_common::utils::HasPrefixField;
use ruffle_render::backend::ShapeHandle;
use ruffle_render::bitmap::PixelRegion;
use ruffle_render::commands::CommandHandler;
use std::cell::{OnceCell, RefCell, RefMut};

#[derive(Clone, Copy, Debug)]
struct SimpleBitmapFillInfo {
    bitmap_id: CharacterId,
    dest_offset_x: i32,
    dest_offset_y: i32,
    source_region: PixelRegion,
}

#[derive(Clone, Copy, Debug)]
pub struct SimpleBitmapFill<'gc> {
    pub movie: SwfMovie<'gc>,
    pub bitmap_id: CharacterId,
    pub dest_offset_x: i32,
    pub dest_offset_y: i32,
    pub source_region: PixelRegion,
}

fn check_side_covers(mut intervals: Vec<(i32, i32)>, min: i32, max: i32) -> bool {
    if intervals.is_empty() {
        return false;
    }
    intervals.sort_unstable();
    let mut cur = min;
    for (a, b) in intervals {
        if a != cur || b <= a {
            return false;
        }
        cur = b;
    }
    cur == max
}

fn analyze_simple_bitmap_fill(shape: &swf::Shape) -> Option<SimpleBitmapFillInfo> {
    if !shape.styles.line_styles.is_empty() {
        return None;
    }

    let mut cursor = swf::Point::ZERO;
    let mut fill0: u32 = 0;
    let mut fill1: u32 = 0;
    let mut used_fill: Option<u32> = None;
    let mut segments: Vec<(i32, i32, i32, i32)> = Vec::with_capacity(4);

    for record in &shape.shape {
        match record {
            swf::ShapeRecord::StyleChange(sc) => {
                if sc.new_styles.is_some() {
                    return None;
                }
                if sc.line_style.is_some_and(|l| l != 0) {
                    return None;
                }
                if let Some(m) = sc.move_to {
                    cursor = m;
                }
                if let Some(f) = sc.fill_style_0 {
                    fill0 = f;
                }
                if let Some(f) = sc.fill_style_1 {
                    fill1 = f;
                }
            }
            swf::ShapeRecord::CurvedEdge { .. } => return None,
            swf::ShapeRecord::StraightEdge { delta } => {
                let dx = delta.dx.get();
                let dy = delta.dy.get();
                if dx == 0 && dy == 0 {
                    continue;
                }
                if dx != 0 && dy != 0 {
                    return None;
                }
                let active_fill = match (fill0, fill1) {
                    (f, 0) | (0, f) if f != 0 => f,
                    _ => return None,
                };
                if let Some(prev) = used_fill {
                    if prev != active_fill {
                        return None;
                    }
                } else {
                    used_fill = Some(active_fill);
                }
                let x0 = cursor.x.get();
                let y0 = cursor.y.get();
                cursor += *delta;
                segments.push((x0, y0, cursor.x.get(), cursor.y.get()));
            }
        }
    }

    let fill_idx = used_fill?.checked_sub(1)? as usize;
    let swf::FillStyle::Bitmap {
        id: bitmap_id,
        matrix,
        ..
    } = shape.styles.fill_styles.get(fill_idx)?
    else {
        return None;
    };

    if matrix.a != swf::Fixed16::from_f32(20.0)
        || matrix.b != swf::Fixed16::ZERO
        || matrix.c != swf::Fixed16::ZERO
        || matrix.d != swf::Fixed16::from_f32(20.0)
    {
        return None;
    }

    let fill_tx = matrix.tx.get();
    let fill_ty = matrix.ty.get();
    if fill_tx % 20 != 0 || fill_ty % 20 != 0 {
        return None;
    }

    if segments.len() < 4 {
        return None;
    }

    let mut x_min = i32::MAX;
    let mut x_max = i32::MIN;
    let mut y_min = i32::MAX;
    let mut y_max = i32::MIN;
    for &(x0, y0, x1, y1) in &segments {
        x_min = x_min.min(x0).min(x1);
        x_max = x_max.max(x0).max(x1);
        y_min = y_min.min(y0).min(y1);
        y_max = y_max.max(y0).max(y1);
    }

    if x_max <= x_min || y_max <= y_min {
        return None;
    }
    if x_min % 20 != 0 || x_max % 20 != 0 || y_min % 20 != 0 || y_max % 20 != 0 {
        return None;
    }

    let mut top = Vec::new();
    let mut bottom = Vec::new();
    let mut left = Vec::new();
    let mut right = Vec::new();
    for &(x0, y0, x1, y1) in &segments {
        if y0 == y1 {
            let interval = (x0.min(x1), x0.max(x1));
            if y0 == y_min {
                top.push(interval);
            } else if y0 == y_max {
                bottom.push(interval);
            } else {
                return None;
            }
        } else if x0 == x1 {
            let interval = (y0.min(y1), y0.max(y1));
            if x0 == x_min {
                left.push(interval);
            } else if x0 == x_max {
                right.push(interval);
            } else {
                return None;
            }
        } else {
            return None;
        }
    }

    if !check_side_covers(top, x_min, x_max)
        || !check_side_covers(bottom, x_min, x_max)
        || !check_side_covers(left, y_min, y_max)
        || !check_side_covers(right, y_min, y_max)
    {
        return None;
    }

    let src_x0 = (x_min - fill_tx) / 20;
    let src_y0 = (y_min - fill_ty) / 20;
    let src_x1 = (x_max - fill_tx) / 20;
    let src_y1 = (y_max - fill_ty) / 20;
    if src_x0 < 0 || src_y0 < 0 || src_x1 <= src_x0 || src_y1 <= src_y0 {
        return None;
    }

    Some(SimpleBitmapFillInfo {
        bitmap_id: *bitmap_id,
        dest_offset_x: x_min / 20,
        dest_offset_y: y_min / 20,
        source_region: PixelRegion::for_region(
            src_x0 as u32,
            src_y0 as u32,
            (src_x1 - src_x0) as u32,
            (src_y1 - src_y0) as u32,
        ),
    })
}

#[derive(Clone, Collect, Copy)]
#[collect(no_drop)]
pub struct Graphic<'gc>(Gc<'gc, GraphicData<'gc>>);

impl fmt::Debug for Graphic<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Graphic")
            .field("ptr", &Gc::as_ptr(self.0))
            .finish()
    }
}

#[derive(Clone, Collect, HasPrefixField)]
#[collect(no_drop)]
#[repr(C, align(8))]
pub struct GraphicData<'gc> {
    base: DisplayObjectBase<'gc>,
    shared: Lock<Gc<'gc, GraphicShared<'gc>>>,
    class: Lock<Option<Avm2ClassObject<'gc>>>,
    avm2_object: Lock<Option<Avm2StageObject<'gc>>>,
    /// This is lazily allocated on demand, to make `GraphicData` smaller in the common case.
    #[collect(require_static)]
    drawing: OnceCell<Box<RefCell<Drawing>>>,
}

impl<'gc> Graphic<'gc> {
    /// Construct a `Graphic` from it's associated `Shape` tag.
    pub fn from_swf_tag(
        context: &mut UpdateContext<'gc>,
        swf_shape: swf::Shape,
        movie: SwfMovie<'gc>,
    ) -> Self {
        let shared = GraphicShared {
            id: swf_shape.id,
            shape_bounds: swf_shape.shape_bounds,
            edge_bounds: swf_shape.edge_bounds,
            shape: swf_shape,
            movie,
            scaled_handle: RefCell::new(TessellationCache::new()),
            simple_bitmap_fill: OnceCell::new(),
        };

        Graphic(Gc::new(
            context.gc(),
            GraphicData {
                base: Default::default(),
                shared: Lock::new(Gc::new(context.gc(), shared)),
                class: Lock::new(None),
                avm2_object: Lock::new(None),
                drawing: OnceCell::new(),
            },
        ))
    }

    /// Construct an empty `Graphic`.
    pub fn empty(context: &mut UpdateContext<'gc>) -> Self {
        let shared = GraphicShared {
            id: 0,
            shape_bounds: Default::default(),
            edge_bounds: Default::default(),
            shape: swf::Shape {
                version: 32,
                id: 0,
                shape_bounds: Default::default(),
                edge_bounds: Default::default(),
                flags: swf::ShapeFlag::empty(),
                styles: swf::ShapeStyles {
                    fill_styles: Vec::new(),
                    line_styles: Vec::new(),
                },
                shape: Vec::new(),
            },
            movie: *context.root_swf,
            scaled_handle: RefCell::new(TessellationCache::new()),
            simple_bitmap_fill: OnceCell::new(),
        };

        Graphic(Gc::new(
            context.gc(),
            GraphicData {
                base: Default::default(),
                shared: Lock::new(Gc::new(context.gc(), shared)),
                class: Lock::new(None),
                avm2_object: Lock::new(None),
                drawing: OnceCell::new(),
            },
        ))
    }

    pub fn instantiate(self, mc: &Mutation<'gc>) -> Self {
        Self(Gc::new(mc, (*self.0).clone()))
    }

    pub fn drawing_mut(&self) -> RefMut<'_, Drawing> {
        self.0.drawing.get_or_init(Default::default).borrow_mut()
    }

    pub fn set_avm2_class(self, mc: &Mutation<'gc>, class: Avm2ClassObject<'gc>) {
        unlock!(Gc::write(mc, self.0), GraphicData, class).set(Some(class));
    }

    fn set_shared(self, mc: &Mutation<'gc>, shared: Gc<'gc, GraphicShared<'gc>>) {
        unlock!(Gc::write(mc, self.0), GraphicData, shared).set(shared);
    }

    pub fn simple_bitmap_fill(self) -> Option<SimpleBitmapFill<'gc>> {
        if self.0.drawing.get().is_some() {
            return None;
        }
        let shared = self.0.shared.get();
        let info = (*shared
            .simple_bitmap_fill
            .get_or_init(|| analyze_simple_bitmap_fill(&shared.shape)))?;
        Some(SimpleBitmapFill {
            movie: shared.movie,
            bitmap_id: info.bitmap_id,
            dest_offset_x: info.dest_offset_x,
            dest_offset_y: info.dest_offset_y,
            source_region: info.source_region,
        })
    }

    /// Returns the best shape handle for the current scale, tessellating if necessary.
    ///
    /// Shapes are not tessellated when they are defined: the first draw tessellates
    /// at the scale it is drawn at.
    fn get_or_retessellate_handle(
        self,
        context: &mut RenderContext<'_, 'gc>,
        current_scale: f32,
    ) -> ShapeHandle {
        // Since graphics are created from a shared shape, we may be able to reuse a
        // cached tessellation from another instance at a similar scale.
        let shared = self.0.shared.get();

        {
            let mut cache = shared.scaled_handle.borrow_mut();
            if let Some(handle) = cache.find_near_and_touch(current_scale) {
                // Found a cached handle at a similar scale; reuse it.
                return handle;
            }
        }

        // Tessellate at the current scale
        let library = context
            .library
            .library_for_movie(shared.movie)
            .expect("Graphic's movie has a library");
        let new_handle = context.renderer.register_shape_with_scale(
            (&shared.shape).into(),
            &MovieLibrarySource { library },
            current_scale,
        );

        {
            let mut cache = shared.scaled_handle.borrow_mut();
            tracing::debug!(
                "Graphic id={} retessellated: new_scale={:.2}, cache_size={}",
                shared.id,
                current_scale,
                cache.len()
            );
            cache.insert(current_scale, new_handle.clone());
        }

        new_handle
    }
}

impl<'gc> TDisplayObject<'gc> for Graphic<'gc> {
    fn base(self) -> Gc<'gc, DisplayObjectBase<'gc>> {
        HasPrefixField::as_prefix_gc(self.0)
    }

    fn id(self) -> CharacterId {
        self.0.shared.get().id
    }

    fn self_bounds(self, mode: BoundsMode) -> Rectangle<Twips> {
        let include_strokes = mode.includes_strokes();

        if let Some(drawing) = self.0.drawing.get() {
            drawing.borrow().self_bounds(include_strokes)
        } else if include_strokes {
            self.0.shared.get().shape_bounds
        } else {
            self.0.shared.get().edge_bounds
        }
    }

    fn construct_frame(self, context: &mut UpdateContext<'gc>) {
        if self.movie().is_action_script_3() && self.object2().is_none() {
            let class_object = self
                .0
                .class
                .get()
                .unwrap_or_else(|| context.avm2.classes().shape);

            let mut activation = Avm2Activation::from_nothing(context);

            match Avm2StageObject::for_display_object_childless(
                &mut activation,
                self.into(),
                class_object,
            ) {
                Ok(object) => self.set_object2(activation.context, object),
                Err(err) => {
                    Avm2::uncaught_error(
                        &mut activation,
                        Some(self.into()),
                        err,
                        "Error running AVM2 construction for shape",
                    );
                }
            }

            self.on_construction_complete(context);
        }
    }

    fn replace_with(self, context: &mut UpdateContext<'gc>, id: CharacterId) {
        // Static assets like Graphics can replace themselves via a PlaceObject tag with PlaceObjectAction::Replace.
        // This does not create a new instance, but instead swaps out the underlying static data to point to the new art.
        if let Some(new_graphic) = context
            .library
            .library_for_movie_mut(self.movie())
            .get_graphic(id)
        {
            self.set_shared(context.gc(), new_graphic.0.shared.get());
        } else {
            tracing::warn!("PlaceObject: expected Graphic at character ID {}", id);
        }
        self.invalidate_cached_bitmap();
    }

    fn render_self(self, context: &mut RenderContext<'_, 'gc>) {
        if !context.is_offscreen
            && !self
                .world_bounds(BoundsMode::Engine)
                .intersects(&context.stage.view_bounds())
        {
            // Off-screen; culled
            return;
        }

        if let Some(drawing) = self.0.drawing.get() {
            drawing.borrow().render(context);
        } else if !self.0.shared.get().shape.shape.is_empty() {
            let transform = context.transform_stack.transform();

            // Calculate the current scale from the transform, to determine if
            // we can reuse a cached tessellation or need to retessellate.
            let matrix = &transform.matrix;
            let scale_x = f32::abs(matrix.a + matrix.c);
            let scale_y = f32::abs(matrix.b + matrix.d);
            let current_scale = ((scale_x * scale_x + scale_y * scale_y) / 2.0).sqrt();

            let handle = self.get_or_retessellate_handle(context, current_scale);

            context.commands.render_shape(handle, transform)
        }
    }

    fn hit_test_shape(
        self,
        _context: &mut UpdateContext<'gc>,
        point: Point<Twips>,
        options: HitTestOptions,
    ) -> bool {
        // Transform point to local coordinates and test.
        if (!options.contains(HitTestOptions::SKIP_INVISIBLE) || self.visible())
            && self.world_bounds(BoundsMode::Engine).contains(point)
        {
            let Some(local_matrix) = self.global_to_local_matrix() else {
                return false;
            };
            let point = local_matrix * point;
            if let Some(drawing) = self.0.drawing.get() {
                if drawing.borrow().hit_test(point, &local_matrix) {
                    return true;
                }
            } else {
                let shape = &self.0.shared.get().shape;
                return ruffle_render::shape_utils::shape_hit_test(shape, point, &local_matrix);
            }
        }

        false
    }

    fn post_instantiation(
        self,
        context: &mut UpdateContext<'gc>,
        _init_object: Option<Avm1Object<'gc>>,
        _instantiated_by: Instantiator,
        _run_frame: bool,
    ) {
        if self.movie().is_action_script_3() {
            self.set_default_instance_name(context);
        }
    }

    fn movie(self) -> SwfMovie<'gc> {
        self.0.shared.get().movie
    }

    fn object1(self) -> Option<Avm1Object<'gc>> {
        None
    }

    fn object2(self) -> Option<Avm2StageObject<'gc>> {
        self.0.avm2_object.get()
    }

    fn set_object2(self, context: &mut UpdateContext<'gc>, to: Avm2StageObject<'gc>) {
        let mc = context.gc();
        unlock!(Gc::write(mc, self.0), GraphicData, avm2_object).set(Some(to));
    }

    fn as_drawing(&self) -> Option<RefMut<'_, Drawing>> {
        Some(self.drawing_mut())
    }
}

/// Data shared between all instances of a Graphic.
#[derive(Collect)]
#[collect(no_drop)]
struct GraphicShared<'gc> {
    movie: SwfMovie<'gc>,
    id: CharacterId,

    #[collect(require_static)]
    shape: swf::Shape,

    #[collect(require_static)]
    shape_bounds: Rectangle<Twips>,

    #[collect(require_static)]
    edge_bounds: Rectangle<Twips>,

    #[collect(require_static)]
    scaled_handle: RefCell<TessellationCache>,

    #[collect(require_static)]
    simple_bitmap_fill: OnceCell<Option<SimpleBitmapFillInfo>>,
}
