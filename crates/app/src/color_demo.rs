//! A four-color pencil cup and a matching single-color tray. Keep the cup
//! active so opening the project shows all four bands on the first plate.
use crate::{
    materials::example_filaments,
    workbench::{data_dir, Bench, Exported, Filament},
};
use anyhow::Result;
use layerwork_domain::{Axis, BooleanOp, Part, Placement, Shape};
use std::{f64::consts::TAU, path::Path};

fn vessel(id: &str, name: &str, radius: f64, height_mm: f64) -> Part {
    // Lift the cutter above the bed by the floor thickness. Cutting through
    // the top leaves a hollow 16-sided vessel with a flat printable base.
    let wall = 2.4;
    let prism = |r: f64| Shape::Extrude {
        outline: (0..16)
            .map(|i| {
                let (sin, cos) = (f64::from(i) * TAU / 16.).sin_cos();
                [r * cos, r * sin]
            })
            .collect(),
        height_mm,
    };
    Part {
        id: id.into(),
        name: name.into(),
        material: Filament::default().id,
        shape: Shape::Boolean {
            base: Box::new(prism(radius)),
            tool: Box::new(prism(radius - wall)),
            tool_placement: Placement {
                xyz: [0., 0., wall],
                ..Default::default()
            },
            op: BooleanOp::Cut,
        },
        placement: Placement {
            xyz: [128., 128., 0.],
            ..Default::default()
        },
    }
}

pub fn create(path: &Path, output: &Path) -> Result<Exported> {
    let mut bench = Bench::create(path, false, &data_dir()?)?;
    let [lagoon, honey] = example_filaments();
    let variant = |name: &str, hex: &str| {
        let mut profile = lagoon.clone();
        profile.name = format!("PLA+ · {name}");
        profile.color = hex.into();
        let mut properties = profile.properties();
        properties.claims.product = profile.name.clone();
        properties.claims.color = name.into();
        profile.settings = Some(properties);
        profile
    };
    let cobalt = variant("Cobalt", "#315AC5");
    let coral = variant("Coral", "#F16A5D");
    let profiles = [cobalt, lagoon, honey, coral]
        .into_iter()
        .map(|f| bench.save_profile(f))
        .collect::<Result<Vec<_>>>()?;

    let mut design = bench.design.clone();
    design
        .scene
        .parts
        .push(vessel("cup", "Pencil cup", 40., 88.));
    bench.set_colors(&mut design, "cup", Axis::Z, &[22., 44., 66.], &profiles)?;
    design.add_plate()?;
    design
        .scene
        .parts
        .push(vessel("tray", "Cobalt tray", 44., 7.));
    bench.set_colors(&mut design, "tray", Axis::Z, &[], &profiles[..1])?;
    design.select(1)?;
    bench.draft(design)?;
    let revision = bench.commit("Four-color pencil cup and matching tray")?;
    let slots = profiles.into_iter().zip((1..=4).map(Some)).collect();
    bench.export_plates(&revision, &[1, 2], None, &slots, output)
}
