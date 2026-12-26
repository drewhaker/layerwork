use super::{mesh::Builder, Mesh, MAX_TRIANGLES};

// A 1,000,000-face binary STL is 50,000,084 bytes.
pub const MAX_STL_BYTES: usize = 64 * 1024 * 1024;
const TOO_DETAILED: &str = "This STL exceeds 1,000,000 triangles. Export a lower-detail model or import fewer parts at once.";

/// STL has no declared unit. Scale must be supplied by the importer in mm/unit.
pub fn import_stl(bytes: &[u8], scale_mm: f64) -> Result<Mesh, String> {
    if bytes.len() > MAX_STL_BYTES || !scale_mm.is_finite() || scale_mm <= 0. {
        return Err("STL exceeds 64 MiB or the selected scale is invalid".into());
    }
    let mut b = Builder::new();
    let mut add = |v: [[f64; 3]; 3]| -> Result<(), String> {
        if b.mesh.triangles.len() >= MAX_TRIANGLES {
            return Err(TOO_DETAILED.into());
        }
        let t = v.map(|p| b.vertex(p.map(|x| x * scale_mm)));
        b.mesh.triangles.push(t);
        Ok(())
    };
    let binary_count = bytes
        .get(80..84)
        .map(|n| u32::from_le_bytes(n.try_into().unwrap()) as usize);
    if binary_count.and_then(|n| n.checked_mul(50)?.checked_add(84)) == Some(bytes.len()) {
        if binary_count.unwrap() > MAX_TRIANGLES {
            return Err(TOO_DETAILED.into());
        }
        for f in bytes[84..].chunks_exact(50) {
            let mut triangle = [[0.; 3]; 3];
            for (dst, src) in triangle.iter_mut().flatten().zip(f[12..48].chunks_exact(4)) {
                *dst = f32::from_le_bytes(src.try_into().unwrap()).into()
            }
            add(triangle)?;
        }
    } else {
        let text = std::str::from_utf8(bytes).map_err(|_| "Malformed binary STL")?;
        let mut lines = text.lines().map(str::trim).filter(|x| !x.is_empty());
        let first = lines.next().and_then(|x| x.split_whitespace().next());
        if first != Some("solid") {
            return Err("Expected an ASCII STL solid or a complete binary STL".into());
        }
        loop {
            let line = lines.next().ok_or("Incomplete ASCII STL")?;
            if line.split_whitespace().next() == Some("endsolid") {
                break;
            }
            let mut words = line.split_whitespace();
            if words.next() != Some("facet") || words.next() != Some("normal") {
                return Err("Expected facet normal".into());
            }
            parse_xyz(words)?;
            if lines
                .next()
                .map(|x| x.split_whitespace().eq(["outer", "loop"]))
                != Some(true)
            {
                return Err("Expected outer loop".into());
            }
            let mut tri = [[0.; 3]; 3];
            for v in &mut tri {
                let mut fields = lines
                    .next()
                    .ok_or("Incomplete STL facet")?
                    .split_whitespace();
                if fields.next() != Some("vertex") {
                    return Err("Expected STL vertex".into());
                }
                *v = parse_xyz(fields)?;
            }
            if lines.next() != Some("endloop") || lines.next() != Some("endfacet") {
                return Err("Incomplete STL facet".into());
            }
            add(tri)?;
        }
        if lines.next().is_some() {
            return Err("Additional STL solids or trailing data are unsupported".into());
        }
    }
    b.mesh.validate()?;
    Ok(b.mesh)
}
fn parse_xyz<'a>(mut fields: impl Iterator<Item = &'a str>) -> Result<[f64; 3], String> {
    let mut v = [0f64; 3];
    for x in &mut v {
        *x = fields
            .next()
            .ok_or("Missing coordinate")?
            .parse()
            .map_err(|_| "Invalid number")?;
        if !x.is_finite() {
            return Err("Non-finite coordinate".into());
        }
    }
    if fields.next().is_some() {
        return Err("Unexpected STL field".into());
    }
    Ok(v)
}
