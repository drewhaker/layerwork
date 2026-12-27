use super::{Profile, Report};
use Report::{Discrepancy, Unsupported};

/// Compare the actual heater setpoints at extrusion time, not priming or
/// cooldown commands. Only perimeter speeds and first-layer moves have
/// matching requested values in Layerwork. Travel, infill and retractions
/// must not be mistaken for them.
pub fn compare(gcode: &str, profile: &Profile) -> Report {
    let mut tool = 0usize;
    let mut nozzle = vec![None; profile.tools.len()];
    let mut bed = None;
    let mut seen = vec![false; profile.tools.len()];
    let mut layer = 0usize;
    let mut role = "";
    let mut speed = 0.;
    let (mut x, mut y, mut e) = (0., 0., 0.);
    let mut relative = false;
    let mut relative_e = false;
    let mut unit = 1.;
    let mut moves = 0;
    let mut limited = 0;
    let setting = |name: &str| {
        gcode.lines().find_map(|line| {
            let (key, value) = line.strip_prefix("; ")?.split_once(" = ")?;
            if key != name {
                return None;
            }
            value.parse::<f64>().ok().filter(|x| x.is_finite())
        })
    };
    let cooling = setting("cooling") == Some(1.)
        && setting("slowdown_below_layer_time").is_some_and(|n| n > 0.);
    let small = setting("small_perimeter_speed");
    let speeds = [profile.first_mm_s, profile.outer_mm_s, profile.inner_mm_s];
    let mut explicit = [false; 3];
    for (i, key) in [
        "first_layer_speed",
        "external_perimeter_speed",
        "perimeter_speed",
    ]
    .iter()
    .enumerate()
    {
        if let Some(observed) = setting(key) {
            explicit[i] = true;
            if (observed - speeds[i]).abs() > 0.1 {
                return Discrepancy {
                    line: 0,
                    tool,
                    field: key,
                    expected: speeds[i],
                    observed,
                };
            }
        }
    }
    for (index, raw) in gcode.lines().enumerate() {
        let line = index + 1;
        if raw.trim() == ";LAYER_CHANGE" {
            layer += 1;
            role = "";
            continue;
        }
        if let Some(name) = raw.trim().strip_prefix(";TYPE:") {
            role = name;
            continue;
        }
        let mut parts = raw
            .split(';')
            .next()
            .unwrap_or_default()
            .split_ascii_whitespace();
        let Some(cmd) = parts.next() else {
            continue;
        };
        let arg = |key: char| {
            parts.clone().find_map(|a| {
                a.strip_prefix(key)?
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
            })
        };
        match cmd {
            "G20" => unit = 25.4,
            "G21" => unit = 1.,
            "G90" => relative = false,
            "G91" => relative = true,
            "M82" => relative_e = false,
            "M83" => relative_e = true,
            "G92" => {
                if let Some(v) = arg('E') {
                    e = v * unit;
                }
                if let Some(v) = arg('X') {
                    x = v * unit;
                }
                if let Some(v) = arg('Y') {
                    y = v * unit;
                }
            }
            "M104" | "M109" => {
                let n = arg('T').map_or(tool, |v| v as usize);
                let Some(value) = nozzle.get_mut(n) else {
                    return Unsupported("Unknown heater");
                };
                *value = arg('S').or_else(|| arg('R'));
            }
            "M140" | "M190" => bed = arg('S').or_else(|| arg('R')),
            "G0" | "G1" => {
                if let Some(f) = arg('F') {
                    speed = f * unit / 60.;
                }
                let next = |axis, previous, rel: bool| {
                    arg(axis).map_or(previous, |v| v * unit + if rel { previous } else { 0. })
                };
                let nx = next('X', x, relative);
                let ny = next('Y', y, relative);
                let ne = next('E', e, relative_e);
                let distance = (nx - x).hypot(ny - y);
                let extruded = ne - e;
                (x, y, e) = (nx, ny, ne);
                if distance <= 0. || extruded <= 0. || layer == 0 {
                    continue;
                }
                let group = match role {
                    "Perimeter" | "External perimeter" if layer == 1 => 0,
                    "External perimeter" => 1,
                    "Perimeter" => 2,
                    _ => continue,
                };
                let Some(target) = profile.tools.get(tool) else {
                    return Unsupported("Unknown tool");
                };
                let stage = usize::from(layer > 1);
                for (field, expected, observed) in [
                    ("Nozzle °C", target.nozzle_c[stage], nozzle[tool]),
                    ("Bed °C", target.bed_c[stage], bed),
                ] {
                    let Some(observed) = observed else {
                        return Unsupported("Missing heater setpoint");
                    };
                    if (observed - f64::from(expected)).abs() > 0.5 {
                        return Discrepancy {
                            line,
                            tool,
                            field,
                            expected: expected.into(),
                            observed,
                        };
                    }
                }
                if speed <= 0. {
                    return Unsupported("Missing feed rate");
                }
                let area = std::f64::consts::PI * (target.filament_diameter_mm / 2.).powi(2);
                let flow_speed = target.max_flow_mm3_s * distance / (area * extruded);
                let requested = speeds[group];
                let cap = requested.min(flow_speed);
                if speed > cap + 0.6
                    || speed < cap - 0.6
                        && !(explicit[group]
                            && (cooling || small.is_some_and(|s| (speed - s).abs() < 0.1)))
                {
                    return Discrepancy {
                        line,
                        tool,
                        field: "Speed mm/s",
                        expected: cap,
                        observed: speed,
                    };
                }
                if speed < requested - 0.6 {
                    limited += 1;
                }
                moves += 1;
                seen[tool] = true;
            }
            "G2" | "G3" | "M220" | "M221" => {
                return Unsupported("Motion overrides or curves require manual verification")
            }
            _ if cmd.starts_with('T') => {
                let Ok(n) = cmd[1..].parse() else {
                    return Unsupported("Unknown tool command");
                };
                tool = n;
            }
            _ => {}
        }
    }
    if moves == 0 || seen.contains(&false) {
        return Unsupported("Incomplete tool or perimeter evidence");
    }
    Report::Pass { moves, limited }
}
