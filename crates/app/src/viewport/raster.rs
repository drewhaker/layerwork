//! Depth-tested solid rendering. Each of four subpixels keeps its own depth
//! and part index. The bed stays visible through the transparent background.
mod layers;
mod relief;
mod shadow;
use super::{egui, pos2, vec2, Color32, Object, Pos2, Projection, Rect, Selection, Vec2};
use egui::{ColorImage, Painter, TextureHandle, TextureOptions};

// Bound CPU storage regardless of window size or system zoom. At most
// 1.5 million output pixels * 4 samples * 12 bytes = 72 MiB per camera.
const MAX_PIXELS: usize = 1536 * 1024;
const EMPTY: u32 = u32::MAX;
const INVALID: Color32 = Color32::from_rgb(185, 46, 28);

fn resolution(size: Vec2, ppp: f32, max_side: usize) -> [usize; 2] {
    let physical = (size * ppp).round();
    let limit = max_side.clamp(1, MAX_PIXELS);
    let scale = 1.0_f32
        .min(limit as f32 / physical.max_elem())
        .min((MAX_PIXELS as f32 / (physical.x * physical.y)).sqrt());
    let width = ((physical.x * scale) as usize).clamp(1, limit);
    let height = ((physical.y * scale) as usize).clamp(1, limit.min(MAX_PIXELS / width));
    [width, height]
}

#[derive(Clone, Copy)]
struct Vertex {
    x: f32,
    y: f32,
    z: f32,
    light: Vec2,
}

impl Vertex {
    fn at_y(self, end: Self, y: f32) -> Self {
        let t = (y - self.y) / (end.y - self.y);
        Self {
            x: self.x + (end.x - self.x) * t,
            y,
            z: self.z + (end.z - self.z) * t,
            light: self.light + (end.light - self.light) * t,
        }
    }
}

#[derive(Clone, Copy)]
struct Sample {
    depth: f32,
    owner: u32,
    color: Color32,
}

const BACKGROUND: Sample = Sample {
    depth: f32::NEG_INFINITY,
    owner: EMPTY,
    color: Color32::TRANSPARENT,
};

#[derive(Default)]
struct Raster {
    width: usize,
    height: usize,
    samples: Vec<Sample>,
}

// Include sample centers on top and left edges only. Adjacent triangles
// traversing their shared edge in opposite directions must meet exactly.
fn first(value: f32, limit: usize) -> usize {
    ((value - 0.5).ceil() as usize).min(limit)
}

impl Raster {
    fn reset(&mut self, [width, height]: [usize; 2]) {
        self.width = width * 2;
        self.height = height * 2;
        let count = self.width * self.height;
        self.samples.clear();
        self.samples.reserve_exact(count);
        self.samples.resize(count, BACKGROUND);
    }

    fn triangle(&mut self, mut tri: [Vertex; 3], owner: u32, color: Color32) {
        tri.sort_unstable_by(|a, b| a.y.total_cmp(&b.y));
        let [a, b, c] = tri;
        let top = first(a.y, self.height);
        let bottom = first(c.y, self.height);
        if top >= bottom
            || (b.x - a.x) * (c.y - a.y) == (b.y - a.y) * (c.x - a.x)
            || tri.iter().all(|v| v.x < 0.)
            || tri.iter().all(|v| v.x > self.width as f32)
        {
            return;
        }
        // Scan spans instead of the entire bounding box. A long narrow face
        // can cover the whole window with only a few visible samples.
        for y in top..bottom {
            let cy = y as f32 + 0.5;
            let mut left = a.at_y(c, cy);
            let mut right = if cy < b.y {
                a.at_y(b, cy)
            } else {
                b.at_y(c, cy)
            };
            if left.x > right.x {
                std::mem::swap(&mut left, &mut right);
            }
            let lo = first(left.x, self.width);
            let hi = first(right.x, self.width);
            if lo >= hi {
                continue;
            }
            // Projected depth is affine across the span.
            let inverse = 1. / (right.x - left.x);
            let slope = (right.z - left.z) * inverse;
            let lights = (right.light - left.light) * inverse;
            let start = lo as f32 + 0.5 - left.x;
            let row = y * self.width;
            for (offset, sample) in self.samples[row + lo..row + hi].iter_mut().enumerate() {
                let step = start + offset as f32;
                let depth = left.z + step * slope;
                if depth > sample.depth {
                    let light = left.light + lights * step;
                    let channel = |v: u8| (v as f32 * light.x + light.y) as u8;
                    let color = Color32::from_rgb(
                        channel(color.r()),
                        channel(color.g()),
                        channel(color.b()),
                    );
                    *sample = Sample {
                        depth,
                        owner,
                        color,
                    };
                }
            }
        }
    }

    fn pick(&self, local: Vec2) -> Option<usize> {
        let x = local.x.floor();
        let y = local.y.floor();
        if !(0.0..self.width as f32).contains(&x) || !(0.0..self.height as f32).contains(&y) {
            return None;
        }
        let owner = self.samples[y as usize * self.width + x as usize].owner;
        (owner != EMPTY).then_some(owner as usize)
    }

    // Outline the visible silhouette, including holes. Keep the stroke outside
    // the part on the floor and just inside it where another part is behind it.
    // Hidden faces, internal caps and boundaries between colors cannot add ink.
    fn outline(&mut self, objects: &[Object], selected: usize, accent: Color32, density: f32) {
        if !objects
            .iter()
            .enumerate()
            .any(|(i, o)| o.visible && !o.wire && (o.invalid || i == selected))
        {
            return;
        }
        let outer = (density * 3. + 0.5).min(24.);
        let inner = (density * 1.5).min(outer);
        let w = self.width;
        for y in 0..self.height {
            for x in 0..w {
                let i = y * w + x;
                let owner = self.samples[i].owner;
                if owner == EMPTY {
                    continue;
                }
                let color = if objects[owner as usize].invalid {
                    INVALID
                } else if owner as usize == selected {
                    accent
                } else {
                    continue;
                };
                let mut floor = false;
                let mut contact = false;
                let mut check = |n: usize| match self.samples[n].owner {
                    EMPTY => floor = true,
                    other if other != owner => contact = true,
                    _ => {}
                };
                if x > 0 {
                    check(i - 1);
                }
                if x + 1 < w {
                    check(i + 1);
                }
                if y > 0 {
                    check(i - w);
                }
                if y + 1 < self.height {
                    check(i + w);
                }
                if !(floor || contact) {
                    continue;
                }
                if !contact {
                    // Add a fine dark rim only where the stock color would
                    // otherwise hide the outline, such as amber on orange.
                    let p = &mut self.samples[i].color;
                    let contrast = p
                        .r()
                        .abs_diff(color.r())
                        .saturating_add(p.g().abs_diff(color.g()))
                        .saturating_add(p.b().abs_diff(color.b()));
                    if contrast < 110 {
                        *p = p.blend(Color32::from_black_alpha(110 - contrast));
                    }
                }
                let radius = if floor { outer } else { inner }.ceil() as isize;
                for dy in -radius..=radius {
                    let ny = y.wrapping_add_signed(dy);
                    if ny >= self.height {
                        continue;
                    }
                    for dx in -radius..=radius {
                        let nx = x.wrapping_add_signed(dx);
                        let distance = (dx * dx + dy * dy) as f32;
                        if nx >= w || distance > outer * outer {
                            continue;
                        }
                        let sample = &mut self.samples[ny * w + nx];
                        if (floor && sample.owner == EMPTY && sample.color != INVALID)
                            || (contact && sample.owner == owner && distance <= inner * inner)
                        {
                            sample.color = color;
                        }
                    }
                }
            }
        }
    }

    // The earlier revision is deliberately drawn over the current solids.
    // Its blue lines never affect depth or ownership, including in empty space.
    fn wire(&mut self, a: Vertex, b: Vertex, density: f32) {
        let swap = (b.x - a.x).abs() < (b.y - a.y).abs();
        let coords = |v: Vertex| if swap { (v.y, v.x) } else { (v.x, v.y) };
        let (mut a, mut b) = (coords(a), coords(b));
        if b.0 < a.0 {
            std::mem::swap(&mut a, &mut b);
        }
        if b.0 == a.0 {
            return;
        }
        let (width, height) = if swap {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        let slope = (b.1 - a.1) / (b.0 - a.0);
        let half = 0.375 * density * (1. + slope * slope).sqrt();
        let ink = Color32::from_rgba_unmultiplied(35, 97, 200, 100);
        for x in first(a.0, width)..first(b.0, width) {
            let center = a.1 + (x as f32 + 0.5 - a.0) * slope;
            for y in first(center - half, height)..first(center + half, height) {
                let i = if swap {
                    x * self.width + y
                } else {
                    y * self.width + x
                };
                let cell = &mut self.samples[i];
                cell.color = cell.color.blend(ink);
            }
        }
    }

    fn resolve(&self) -> ColorImage {
        let size = [self.width / 2, self.height / 2];
        let mut image = ColorImage::new(size, Color32::TRANSPARENT);
        for (rows, output) in self
            .samples
            .chunks_exact(2 * self.width)
            .zip(image.pixels.chunks_exact_mut(size[0]))
        {
            let (upper, lower) = rows.split_at(self.width);
            for (x, pixel) in output.iter_mut().enumerate() {
                let i = x * 2;
                let colors = [
                    upper[i].color,
                    upper[i + 1].color,
                    lower[i].color,
                    lower[i + 1].color,
                ];
                *pixel = if colors.iter().all(|c| *c == colors[0]) {
                    colors[0]
                } else {
                    let channels = colors.map(|c| c.to_array());
                    let [r, g, b, a] = std::array::from_fn(|i| {
                        let sum: u16 = channels.iter().map(|c| c[i] as u16).sum();
                        ((sum + 2) / 4) as u8
                    });
                    Color32::from_rgba_premultiplied(r, g, b, a)
                };
            }
        }
        image
    }
}

#[derive(PartialEq)]
struct Frame {
    projection: Projection,
    size: [usize; 2],
    extent: Vec2,
    selected: Option<(usize, Color32)>,
    objects: Vec<(u64, bool, bool, bool)>,
}

impl Frame {
    fn render(&self, objects: &[Object], raster: &mut Raster) -> ColorImage {
        raster.reset(self.size);
        let scale = self.sample_scale();
        let density = scale.min_elem();
        let mut vertices = Vec::new();
        for wire in [false, true] {
            if wire {
                raster.relief(density, self.projection.scale);
                let Some((selected, accent)) = self.selected else {
                    break;
                };
                raster.outline(objects, selected, accent, density);
            }
            for (index, object) in objects
                .iter()
                .enumerate()
                .filter(|(_, o)| o.visible && o.wire == wire)
            {
                vertices.clear();
                let fill = super::lighting::fill(
                    super::Bounds {
                        low: object.bounds[0],
                        high: object.bounds[1],
                    },
                    self.projection,
                );
                vertices.extend(object.mesh.vertices.iter().map(|&v| {
                    let (p, z) = self.projection.project(v);
                    Vertex {
                        x: p.x * scale.x,
                        y: p.y * scale.y,
                        z,
                        light: Vec2::splat(fill(v)),
                    }
                }));
                let light = object.normals.illuminate(self.projection);
                let mut finish = super::lighting::Finish::new(Color32::TRANSPARENT);
                for (face, tri) in object.mesh.triangles.iter().enumerate() {
                    let [a, b, c] = tri.map(|i| vertices[i as usize]);
                    if wire {
                        raster.wire(a, b, density);
                        raster.wire(b, c, density);
                        raster.wire(c, a, density);
                    } else {
                        let stock = object.color(face);
                        if stock != finish.stock {
                            finish = super::lighting::Finish::new(stock);
                        }
                        let mut corners = [a, b, c];
                        for (vertex, normal) in corners.iter_mut().zip(object.normals.corners[face])
                        {
                            vertex.light = finish.shade(light[normal as usize], vertex.light.x);
                        }
                        raster.triangle(corners, index as u32, finish.pigment);
                    }
                }
            }
        }
        let mut image = raster.resolve();
        self.layers(raster, &mut image);
        self.shadow(objects, &mut image);
        image
    }

    fn sample_scale(&self) -> Vec2 {
        vec2((self.size[0] * 2) as f32, (self.size[1] * 2) as f32) / self.extent
    }
}

pub(super) fn preview(
    painter: &Painter,
    extent: Vec2,
    projection: Projection,
    objects: &[Object],
) -> TextureHandle {
    let ctx = painter.ctx();
    let frame = Frame {
        projection,
        extent,
        size: resolution(
            extent,
            painter.pixels_per_point(),
            ctx.input(|i| i.max_texture_side),
        ),
        selected: None,
        objects: Vec::new(),
    };
    let image = frame.render(objects, &mut Raster::default());
    ctx.load_texture("Layerwork preview", image, TextureOptions::LINEAR)
}

// Skip empty floor pixels. The eight corners bound all projected triangles
// (and their floor shadows) since the lens is outside the object bounds.
// Keep the crop aligned with physical pixels, including fractional GUI zoom.
fn crop(view: Projection, size: Vec2, objects: &[Object], ppp: f32) -> Rect {
    let mut bounds = Rect::NOTHING;
    for o in objects.iter().filter(|o| o.visible) {
        for bits in 0..8 {
            let p = std::array::from_fn(|a| o.bounds[(bits >> a) & 1][a]);
            bounds.extend_with(view.project(p).0.to_pos2());
            if !o.wire && view.pitch.0 > 0.01 {
                bounds.extend_with(shadow::floor(view, p).to_pos2());
            }
        }
    }
    let padded = bounds.expand(2. * shadow::radius(view) + 7.);
    let unit = 4. / ppp;
    let min = (padded.min.to_vec2() / unit).floor() * unit;
    let max = (padded.max.to_vec2() / unit).ceil() * unit;
    Rect::from_min_max(min.to_pos2(), max.to_pos2())
        .intersect(Rect::from_min_size(Pos2::ZERO, size))
}

#[derive(Default)]
pub(super) struct Cache {
    origin: Vec2,
    moving_until: f64,
    frame: Option<Frame>,
    texture: Option<TextureHandle>,
    raster: Raster,
}

impl Cache {
    pub(super) fn motion(&mut self, ctx: &egui::Context) {
        self.moving_until = ctx.input(|i| i.time) + 0.065;
    }

    pub(super) fn owner_at(&self, local: Vec2) -> Option<usize> {
        self.raster
            .pick((local - self.origin) * self.frame.as_ref()?.sample_scale())
    }
    pub(super) fn draw(
        &mut self,
        painter: &Painter,
        rect: Rect,
        projection: Projection,
        objects: &[Object],
        Selection {
            index: selected,
            accent,
        }: Selection<'_>,
        click: Option<Pos2>,
    ) {
        let ctx = painter.ctx();
        let ppp = painter.pixels_per_point();
        let region = crop(projection, rect.size(), objects, ppp);
        if !region.is_positive() {
            self.frame = None;
            return;
        }
        self.origin = region.min.to_vec2();
        // Bound work while the camera is moving, then replace the texture
        // at full display density once the gesture or wheel input settles.
        let remaining = self.moving_until - ctx.input(|i| i.time);
        let ppp = if remaining > 0. {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
            ppp.min(1.).min((420_000. / region.area()).sqrt())
        } else {
            ppp
        };
        let frame = Frame {
            projection: Projection {
                offset: projection.offset - self.origin,
                ..projection
            },
            size: resolution(region.size(), ppp, ctx.input(|i| i.max_texture_side)),
            extent: region.size(),
            selected: Some((*selected, accent)),
            objects: objects
                .iter()
                .map(|o| (o.revision, o.visible, o.wire, o.invalid))
                .collect(),
        };
        if self.frame.as_ref() != Some(&frame) {
            let image = frame.render(objects, &mut self.raster);
            if let Some(texture) = &mut self.texture {
                texture.set(image, TextureOptions::LINEAR);
            } else {
                self.texture =
                    Some(ctx.load_texture("Layerwork viewport", image, TextureOptions::LINEAR));
            }
            self.frame = Some(frame);
        }
        if let Some(index) = click.and_then(|p| self.owner_at(p - rect.min)) {
            if index != *selected {
                *selected = index;
                ctx.request_repaint();
            }
        }
        if let Some(texture) = &self.texture {
            painter.image(
                texture.id(),
                region.translate(rect.min.to_vec2()),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        }
    }
}

#[cfg(test)]
mod tests;
