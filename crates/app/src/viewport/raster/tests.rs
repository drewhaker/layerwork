use super::*;
use crate::skin::{AMBER, ORANGE};
use layerwork_domain::Mesh;

fn v(x: f32, y: f32, z: f32) -> Vertex {
    Vertex {
        x,
        y,
        z,
        light: vec2(1., 0.),
    }
}

#[test]
fn crossing_faces_pick_the_visible_part_on_each_side_in_both_draw_orders() {
    let mut raster = Raster::default();
    // These overlap completely in projection. One crosses the other at x=4.
    let sloped = [v(0., 0., -4.), v(16., 0., 12.), v(0., 16., -4.)];
    let flat = [v(0., 0., 0.), v(0., 16., 0.), v(16., 0., 0.)];
    for order in [[0, 1], [1, 0]] {
        raster.reset([8, 8]);
        for i in order {
            let (tri, color) = [(flat, Color32::RED), (sloped, Color32::BLUE)][i];
            raster.triangle(tri, i as u32, color);
        }
        let image = raster.resolve();
        assert_eq!(image[(0, 0)], Color32::RED);
        assert_eq!(image[(4, 0)], Color32::BLUE);
        assert_eq!(raster.pick(vec2(3.75, 1.25)), Some(0));
        assert_eq!(raster.pick(vec2(4.25, 1.25)), Some(1));
        assert_eq!(raster.pick(vec2(14.5, 14.5)), None);
        assert_eq!(raster.pick(vec2(-0.1, 1.)), None);
        assert_eq!(raster.pick(vec2(16., 1.)), None);
    }
}

#[test]
fn clipped_slanted_surface_hides_internal_caps_and_has_no_diagonal_cracks() {
    let mut raster = Raster::default();
    raster.reset([30, 20]);
    let p = |x, y| v(x, y, x + y * 2.);
    let [a, b, c, d] = [p(-40., -40.), p(80., -40.), p(80., 80.), p(-40., 80.)];
    for tri in [[a, b, c], [d, c, a]] {
        raster.triangle(tri, 0, Color32::GREEN);
    }
    let behind = [v(0., 0., -0.1), v(60., 0., 59.9), v(0., 40., 79.9)];
    raster.triangle(behind, 0, Color32::BLUE);
    let edge_on = [v(2., 0., 100.), v(2., 15., 150.), v(2., 32., 200.)];
    raster.triangle(edge_on, 1, Color32::RED);
    for (i, sample) in raster.samples.iter().enumerate() {
        let depth = (i % 60) as f32 + 2. * (i / 60) as f32 + 1.5;
        assert!((sample.depth - depth).abs() < 0.0001);
        assert_eq!(sample.color, Color32::GREEN);
        assert_eq!(sample.owner, 0);
    }
}

#[test]
fn relief_skips_small_facets_but_keeps_grooves_and_ridges() {
    let mut raster = Raster::default();
    raster.reset([30, 30]);
    let base = Color32::GRAY;
    let mut crease = |slope: f32| {
        for row in raster.samples.chunks_mut(raster.width) {
            for (x, sample) in row.iter_mut().enumerate() {
                *sample = Sample {
                    depth: slope * x.abs_diff(30) as f32,
                    owner: 0,
                    color: base,
                };
            }
        }
        raster.relief(2., 10.);
        raster.samples[30 * raster.width + 30].color
    };
    assert_eq!(crease(0.0009), base);
    assert_eq!(crease(-0.0009), base);
    assert!(crease(0.01).r() < base.r());
    assert!(crease(-0.01).r() > base.r());
}

#[test]
fn subpixels_resolve_premultiplied_coverage_at_display_density_with_bounded_storage() {
    let size = vec2(600., 250.);
    assert_eq!(resolution(size, 1., 4096), [600, 250]);
    assert_eq!(resolution(size, 1.5, 4096), [900, 375]);
    for size in [vec2(10000., 9000.), vec2(1., 50000.), vec2(2304., 1300.)] {
        let [w, h] = resolution(size, 4., 2048);
        assert!(w * h <= MAX_PIXELS && w <= 2048 && h <= 2048 && w > 0 && h > 0);
    }
    let [w, h] = resolution(vec2(1e10, 1.), 1., usize::MAX);
    assert!(w * h <= MAX_PIXELS && h == 1);
    let mut raster = Raster::default();
    raster.reset([1, 1]);
    raster.triangle(
        [v(0., 0., 0.), v(2., 0., 0.), v(0., 2., 0.)],
        0,
        Color32::RED,
    );
    assert_eq!(raster.resolve()[(0, 0)].to_array(), [64, 0, 0, 64]);
}

fn face(depth: f64) -> Object {
    Object::new(
        "Panel".into(),
        "panel".into(),
        Mesh {
            vertices: vec![[4., -depth, -4.], [20., -depth, -4.], [4., -depth, -20.]],
            triangles: vec![[0, 1, 2]],
        },
    )
}

fn projection() -> Projection {
    Projection {
        center: [0.; 3],
        offset: Vec2::ZERO,
        scale: 1.,
        perspective: 0.,
        yaw: (0., 1.),
        pitch: (0., 1.),
    }
}

#[test]
fn only_visible_solids_contribute_outlines_or_selection() {
    let mut objects = [face(0.), face(1.)];
    objects[0].invalid = true;
    let mut raster = Raster::default();
    let frame = Frame {
        projection: projection(),
        size: [24, 24],
        extent: vec2(24., 24.),
        selected: Some((1, ORANGE)),
        objects: vec![],
    };
    let image = frame.render(&objects, &mut raster);
    assert!(!image.pixels.contains(&INVALID));
    assert!(image.pixels.contains(&ORANGE));
    let assistant = Frame {
        selected: Some((1, AMBER)),
        objects: vec![],
        ..frame
    };
    assert!(assistant != frame);
    let highlighted = assistant.render(&objects, &mut raster);
    assert!(highlighted.pixels.contains(&AMBER));
    assert!(!highlighted.pixels.contains(&ORANGE));
    assert_eq!(raster.pick(vec2(10., 10.)), Some(1));
    assert_eq!(raster.pick(vec2(6., 10.)), None);

    objects[1].visible = false;
    let image = frame.render(&objects, &mut raster);
    assert!(image.pixels.contains(&INVALID));
    assert_eq!(raster.pick(vec2(10., 10.)), Some(0));

    objects[1].visible = true;
    objects[1].wire = true;
    let overlay = frame.render(&objects, &mut raster);
    assert_ne!(overlay.pixels, image.pixels);
    assert_eq!(raster.pick(vec2(8., 10.)), Some(0));
    objects[0].visible = false;
    let wire_only = frame.render(&objects, &mut raster);
    assert!(wire_only.pixels.iter().any(|p| p.a() > 0));
    assert!(raster.samples.iter().all(|s| s.owner == EMPTY));
}

#[test]
fn an_overlapping_part_keeps_its_outline_without_painting_the_part_behind_it() {
    let objects = [face(0.), face(1.)];
    let mut raster = Raster::default();
    raster.reset([20, 20]);
    raster.samples.fill(Sample {
        depth: 0.,
        owner: 0,
        color: Color32::GRAY,
    });
    for y in 10..30 {
        for x in 10..30 {
            raster.samples[y * raster.width + x] = Sample {
                depth: 1.,
                owner: 1,
                color: if x < 20 {
                    Color32::GREEN
                } else {
                    Color32::BLUE
                },
            };
        }
    }
    raster.outline(&objects, 1, ORANGE, 2.);
    let row = &raster.samples[20 * raster.width..21 * raster.width];
    assert_eq!(row[9].color, Color32::GRAY);
    assert_eq!(row[10].color, ORANGE);
    assert_eq!(row[19].color, Color32::GREEN);
    assert_eq!(row[20].color, Color32::BLUE);
    assert_eq!(row[29].color, ORANGE);
    assert_eq!(row[30].color, Color32::GRAY);
    assert_eq!(raster.pick(vec2(9., 20.)), Some(0));
    assert_eq!(raster.pick(vec2(10., 20.)), Some(1));
}

#[test]
fn amber_stock_gets_a_contrasting_rim_with_the_original_color_inside() {
    let mut raster = Raster::default();
    raster.reset([20, 20]);
    raster.triangle([v(10., 0., 1.), v(10., 40., 1.), v(40., 20., 1.)], 0, AMBER);
    raster.outline(&[face(0.)], 0, AMBER, 2.);
    let row = &raster.samples[20 * raster.width..21 * raster.width];
    assert_eq!(row[9].color, AMBER);
    assert!(row[10].color.r() < AMBER.r());
    assert_eq!(row[11].color, AMBER);
    assert_eq!(raster.pick(vec2(9., 20.)), None);
    assert_eq!(raster.pick(vec2(10., 20.)), Some(0));
}

#[test]
fn scrolling_and_picking_reuse_texture_but_repainting_and_overlay_changes_refresh_it() {
    let ctx = egui::Context::default();
    let mut cache = Cache::default();
    let mut selected = 0;
    let mut objects = [face(0.), face(1.)];
    let mut draw = |offset: Pos2, objects: &[Object], click: Option<Pos2>| {
        let output = ctx.run(Default::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            cache.draw(
                &painter,
                Rect::from_min_size(offset, vec2(24., 24.)),
                projection(),
                objects,
                Selection {
                    index: &mut selected,
                    accent: ORANGE,
                },
                click,
            );
        });
        let id = cache.texture.as_ref().unwrap().id();
        (
            output.textures_delta.set.iter().any(|(tex, _)| *tex == id),
            selected,
        )
    };
    let moved = pos2(2., 38.);
    assert_eq!(draw(Pos2::ZERO, &objects, None), (true, 0));
    assert_eq!(
        draw(moved, &objects, Some(moved + vec2(6., 6.))),
        (false, 1)
    );
    assert_eq!(draw(moved, &objects, None), (true, 1));
    assert_eq!(draw(moved, &objects, None), (false, 1));
    objects[1].paint("#008800", None);
    assert_eq!(draw(moved, &objects, None), (true, 1));
    objects[1].invalid = true;
    assert_eq!(draw(moved, &objects, None), (true, 1));
    objects[1].wire = true;
    assert_eq!(draw(moved, &objects, Some(moved + vec2(6., 6.))), (true, 0));
    objects[1] = face(2.);
    assert_eq!(draw(moved, &objects, None), (true, 0));
    objects[1].visible = false;
    assert_eq!(draw(moved, &objects, None), (true, 0));
}

#[test]
fn perspective_projection_preserves_crossing_triangle_occlusion() {
    let camera = Projection {
        perspective: 0.02,
        ..projection()
    };
    let vertex = |x: f64, y: f64, z: f64| {
        let (p, d) = camera.project([x, -z, -y]);
        v(p.x, p.y, d)
    };
    let mut raster = Raster::default();
    raster.reset([16, 16]);
    // The same screen-space x=4 intersection at world z=0. Linear
    // interpolation of unprojected depths would move the boundary to x=5.26.
    raster.triangle(
        [
            vertex(0., 0., -4.),
            vertex(16., 0., 12.),
            vertex(0., 16., -4.),
        ],
        0,
        Color32::RED,
    );
    raster.triangle(
        [vertex(0., 0., 0.), vertex(16., 0., 0.), vertex(0., 16., 0.)],
        1,
        Color32::BLUE,
    );
    assert_eq!(raster.pick(vec2(3.5, 1.5)), Some(1));
    assert_eq!(raster.pick(vec2(4.5, 1.5)), Some(0));
}

#[test]
fn print_texture_follows_the_model_and_fades_out_on_caps_and_at_card_scale() {
    let mut raster = Raster::default();
    raster.reset([16, 16]);
    raster.samples.fill(Sample {
        depth: 0.,
        owner: 3,
        color: Color32::GRAY,
    });
    let draw = |offset, scale, pitch| {
        let frame = Frame {
            projection: Projection {
                offset,
                scale,
                pitch,
                ..projection()
            },
            size: [16, 16],
            extent: vec2(16., 16.),
            selected: Some((3, ORANGE)),
            objects: vec![],
        };
        let mut image = raster.resolve();
        frame.layers(&raster, &mut image);
        image
    };
    let original = raster.resolve();
    let front = (0., 1.);
    let close = draw(Vec2::ZERO, 12., front);
    let panned = draw(vec2(2., 1.), 12., front);
    assert_ne!(original, close);
    for y in 0..15 {
        for x in 0..14 {
            let p = close[(x, y)];
            assert_eq!(p, panned[(x + 2, y + 1)]);
            assert_eq!(p.r(), p.b());
            assert!(p.r().abs_diff(Color32::GRAY.r()) <= 7);
        }
    }
    assert_eq!(draw(Vec2::ZERO, 12., (1., 0.)), original);
    assert_eq!(draw(Vec2::ZERO, 2., front), original);
    assert_eq!(raster.pick(vec2(4., 3.)), Some(3));
}

#[test]
fn floor_reflections_follow_each_filament_without_tinting_other_parts() {
    let panel = |x, color: &str| {
        let mut object = Object::new(
            "Tile".into(),
            format!("tile-{x}"),
            Mesh {
                vertices: vec![[x, 10., 0.], [x + 24., 10., 0.], [x, 34., 0.]],
                triangles: vec![[0, 1, 2]],
            },
        );
        object.paint(color, None);
        object
    };
    let frame = Frame {
        projection: Projection {
            offset: vec2(0., 46.),
            pitch: (1., 0.),
            ..projection()
        },
        size: [100, 56],
        extent: vec2(100., 56.),
        selected: Some((0, ORANGE)),
        objects: vec![],
    };
    let floor = |color| {
        let mut image = ColorImage::new(frame.size, Color32::TRANSPARENT);
        frame.shadow(&[panel(10., color), panel(62., "#0000FF")], &mut image);
        image
    };
    let first = floor("#FF0000");
    let second = floor("#00FF00");
    let red = first[(9, 29)];
    let green = second[(9, 29)];
    let blue = first[(61, 29)];
    assert!(red.r() > red.b() && green.g() > green.r() && blue.b() > blue.r());
    assert_eq!(red.a(), green.a());
    assert_eq!(second[(61, 29)], blue);
    assert_eq!(second[(49, 29)], Color32::TRANSPARENT);
}

#[test]
fn soft_floor_shadows_leave_transparent_borders_and_are_not_pickable() {
    let part = layerwork_domain::Scene::pins().parts.remove(0);
    let mesh = part.placed_mesh().unwrap();
    let mut objects = [Object::new(part.name, part.id, mesh)];
    let mut raster = Raster::default();
    let frame = Frame {
        projection: Projection {
            scale: 3.,
            center: [20., 30., 8.],
            offset: vec2(50., 50.),
            pitch: 0.42_f32.sin_cos(),
            ..projection()
        },
        size: [100, 100],
        extent: vec2(100., 100.),
        selected: None,
        objects: vec![],
    };
    let image = frame.render(&objects, &mut raster);
    let mut soft = 0;
    for y in 0..100 {
        for x in 0..100 {
            let alpha = image[(x, y)].a();
            if x == 0 || x == 99 || y == 0 || y == 99 {
                assert_eq!(alpha, 0);
            }
            if alpha > 0 && alpha < 60 {
                assert_eq!(
                    raster.pick(vec2(x as f32 * 2. + 1., y as f32 * 2. + 1.)),
                    None
                );
                soft += 1;
            }
        }
    }
    assert!(soft > 100);
    objects[0].visible = false;
    let image = frame.render(&objects, &mut raster);
    assert!(image
        .pixels
        .iter()
        .all(|color| *color == Color32::TRANSPARENT));
}

#[test]
fn cropped_frames_keep_local_picking_when_camera_and_canvas_both_move() {
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(1.5);
    let objects = [face(0.), face(1.)];
    let mut cache = Cache::default();
    let mut selected = 0;
    for (offset, pan, moving, time) in [
        (pos2(10., 20.), vec2(100., 50.), false, 0.5),
        (pos2(30., 50.), vec2(120., 90.), true, 1.),
        (pos2(30., 50.), vec2(120., 90.), false, 2.),
    ] {
        let input = egui::RawInput {
            time: Some(time),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            if moving {
                cache.motion(ctx);
            }
            cache.draw(
                &painter,
                Rect::from_min_size(offset, vec2(400., 300.)),
                Projection {
                    offset: pan,
                    ..projection()
                },
                &objects,
                Selection {
                    index: &mut selected,
                    accent: ORANGE,
                },
                Some(offset + pan + vec2(6., 6.)),
            );
        });
        let frame = cache.frame.as_ref().unwrap();
        assert!(frame.extent.x < 100. && frame.extent.y < 100.);
        let expected = if moving { 1. } else { 1.5 };
        assert!((frame.size[0] as f32 / frame.extent.x - expected).abs() < 0.04);
        assert_eq!(selected, 1);
        assert_eq!(cache.owner_at(pan + vec2(6., 6.)), Some(1));
        assert_eq!(cache.owner_at(vec2(6., 6.)), None);
        selected = 0;
    }
}
