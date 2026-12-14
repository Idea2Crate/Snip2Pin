//! Software rendering of the same egui meshes used by the editing preview.
use egui::{ColorImage, Mesh, Pos2, Rgba, Vec2, epaint::WHITE_UV};
use std::ops::Range;
#[cfg(test)]
mod tests;

// A short row costs less to scan than to search three boundaries.
const DIRECT_SCAN_PIXELS: usize = 32;

fn edge(a: Pos2, b: Pos2, p: Pos2) -> f32 {
    let u = b - a;
    let v = p - a;
    u.x * v.y - u.y * v.x
}
fn top_left(a: Pos2, b: Pos2) -> bool {
    b.y < a.y || (b.y == a.y && b.x > a.x)
}

fn inside_edge(value: f32, includes_boundary: bool) -> bool {
    value > 0.0 || (value == 0.0 && includes_boundary)
}

fn first_matching(mut columns: Range<usize>, predicate: impl Fn(usize) -> bool) -> usize {
    while columns.start < columns.end {
        let mid = columns.start + columns.len() / 2;
        if predicate(mid) {
            columns.end = mid;
        } else {
            columns.start = mid + 1;
        }
    }
    columns.start
}

fn clip_scanline(
    mut columns: Range<usize>,
    origin_x: f32,
    y: f32,
    sides: [(Pos2, Pos2, bool); 3],
) -> Range<usize> {
    // On a fixed row, an edge predicate changes at most once. Search that
    // boundary with the same sample and edge rule used for painting.
    for (a, b, includes_boundary) in sides {
        if columns.is_empty() {
            break;
        }
        let inside = |x| {
            let point = Pos2::new(origin_x + (x as f32 + 0.5), y);
            inside_edge(edge(a, b, point), includes_boundary)
        };
        match (inside(columns.start), inside(columns.end - 1)) {
            (true, true) => {}
            (false, false) => return 0..0,
            (false, true) => columns.start = first_matching(columns.clone(), inside),
            (true, false) => columns.end = first_matching(columns.clone(), |x| !inside(x)),
        }
    }
    columns
}

fn sample(image: &ColorImage, uv: Pos2) -> Rgba {
    let x = (uv.x * image.width() as f32 - 0.5).clamp(0.0, (image.width() - 1) as f32);
    let y = (uv.y * image.height() as f32 - 0.5).clamp(0.0, (image.height() - 1) as f32);
    let left = x.floor() as usize;
    let top = y.floor() as usize;
    let right = (left + 1).min(image.width() - 1);
    let bottom = (top + 1).min(image.height() - 1);
    let dx = x - left as f32;
    let dy = y - top as f32;
    let a = Rgba::from(image[(left, top)]) * (1.0 - dx) + Rgba::from(image[(right, top)]) * dx;
    let b =
        Rgba::from(image[(left, bottom)]) * (1.0 - dx) + Rgba::from(image[(right, bottom)]) * dx;
    a * (1.0 - dy) + b * dy
}

pub(super) fn paint(
    target: &mut ColorImage,
    atlas: Option<&ColorImage>,
    mesh: &Mesh,
    origin: Pos2,
) {
    for indices in mesh.indices.as_chunks::<3>().0 {
        let mut vertices = [
            mesh.vertices[indices[0] as usize],
            mesh.vertices[indices[1] as usize],
            mesh.vertices[indices[2] as usize],
        ];
        let mut area = edge(vertices[0].pos, vertices[1].pos, vertices[2].pos);
        if !area.is_finite() || area == 0.0 {
            continue;
        }
        if area < 0.0 {
            vertices.swap(1, 2);
            area = -area;
        }
        let [a, b, c] = vertices;
        // Egui reserves WHITE_UV for solid colors. Text and atlas-backed dots
        // still use normal texture sampling.
        let texture = vertices
            .iter()
            .any(|vertex| vertex.uv != WHITE_UV)
            .then(|| atlas.expect("textured triangles require the atlas"));
        let minimum = a.pos.min(b.pos).min(c.pos) - origin;
        let maximum = a.pos.max(b.pos).max(c.pos) - origin;
        let low = minimum.floor().max(Vec2::ZERO);
        let high = maximum
            .ceil()
            .min(Vec2::new(target.width() as f32, target.height() as f32));
        let colors = [
            Rgba::from(a.color),
            Rgba::from(b.color),
            Rgba::from(c.color),
        ];
        let sides =
            [(b.pos, c.pos), (c.pos, a.pos), (a.pos, b.pos)].map(|(a, b)| (a, b, top_left(a, b)));
        let columns = low.x as usize..high.x.max(0.0) as usize;
        let search_columns = columns.len() > DIRECT_SCAN_PIXELS;
        for y in low.y as usize..high.y.max(0.0) as usize {
            let sample_y = origin.y + (y as f32 + 0.5);
            let visible = if search_columns {
                clip_scanline(columns.clone(), origin.x, sample_y, sides)
            } else {
                columns.clone()
            };
            for x in visible {
                let point = Pos2::new(origin.x + (x as f32 + 0.5), sample_y);
                let edges = sides.map(|(a, b, _)| edge(a, b, point));
                if !edges
                    .iter()
                    .zip(sides)
                    .all(|(&value, (_, _, includes_boundary))| {
                        inside_edge(value, includes_boundary)
                    })
                {
                    continue;
                }
                let weights = edges.map(|value| value / area);
                let color =
                    colors[0] * weights[0] + colors[1] * weights[1] + colors[2] * weights[2];
                let source = if let Some(atlas) = texture {
                    let uv = a.uv.to_vec2() * weights[0]
                        + b.uv.to_vec2() * weights[1]
                        + c.uv.to_vec2() * weights[2];
                    color * sample(atlas, uv.to_pos2())
                } else {
                    color
                };
                let destination = Rgba::from(target[(x, y)]);
                target[(x, y)] = (source + destination * (1.0 - source.a())).into();
            }
        }
    }
}
