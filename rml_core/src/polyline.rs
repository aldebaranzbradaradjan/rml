//! The geometry of a Polyline: its `points` read as runs of points, and the triangles that
//! draw them. A line is a strip of quads, mitered at each point (beveled at a sharp one), with a fringe of a pixel on
//! each side whose alpha goes down to 0: its edges are antialiased without multisampling.

/// A point, in the node's box.
pub(crate) type Point = (f32, f32);

/// The runs of `points`, "x,y x,y …": a pair that is no two numbers (`-`, `nan`…) ends a
/// run, the line has a gap there (a missing value in a chart).
pub(crate) fn parse_runs(points: &str) -> Vec<Vec<Point>> {
    let mut runs = Vec::new();
    let mut run: Vec<Point> = Vec::new();
    for pair in points.split_whitespace() {
        let point = pair.split_once(',').and_then(|(x, y)| {
            let (x, y) = (x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?);
            (x.is_finite() && y.is_finite()).then_some((x, y))
        });
        match point {
            // The same point twice has no direction: kept once.
            Some(p) if run.last().is_some_and(|&last| close(last, p)) => {}
            Some(p) => run.push(p),
            None if !run.is_empty() => runs.push(std::mem::take(&mut run)),
            None => {}
        }
    }
    if !run.is_empty() {
        runs.push(run);
    }
    runs
}

fn close(a: Point, b: Point) -> bool {
    (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4
}

/// A vertex: where, and how much of the color (0 at the outer edge of the fringe).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Vertex {
    pub x: f32,
    pub y: f32,
    pub alpha: f32,
}

/// Triangles: vertices and the indices of their corners, three by three.
#[derive(Debug, Default)]
pub(crate) struct Triangles {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
}

/// The most points in a piece of a line drawn at once: its vertices and indices fit in a draw
/// call of macroquad (10000 vertices, 5000 indices by default).
pub(crate) const PIECE: usize = 128;

/// How far a miter goes, at most, in half widths: a sharper corner is beveled.
const MITER_LIMIT: f32 = 4.0;

/// The cross sections of the line through `run` (at least two points): a point, and the
/// offset of its edges for a half width of 1. At a corner, the offset is along the bisector,
/// 1 / the cosine of half the angle long (a miter); past [`MITER_LIMIT`], the corner is cut
/// (a bevel): two sections at the point, square to each segment, keep the line as wide.
fn sections(run: &[Point]) -> Vec<(Point, Point)> {
    let normal = |a: Point, b: Point| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt();
        (-dy / len, dx / len)
    };
    let normals: Vec<Point> = run.windows(2).map(|w| normal(w[0], w[1])).collect();
    let mut sections = Vec::with_capacity(run.len());
    for (i, &point) in run.iter().enumerate() {
        let before = normals[i.saturating_sub(1)];
        let after = normals[i.min(normals.len() - 1)];
        let (sx, sy) = (before.0 + after.0, before.1 + after.1);
        let len = (sx * sx + sy * sy).sqrt();
        let (mx, my) = (sx / len.max(1e-6), sy / len.max(1e-6));
        let cos = mx * after.0 + my * after.1;
        if len < 1e-3 || 1.0 / cos > MITER_LIMIT {
            sections.push((point, before));
            sections.push((point, after));
        } else {
            sections.push((point, (mx / cos, my / cos)));
        }
    }
    sections
}

/// The triangles of the line through `run`, `half` wide on each side of it, with a `fringe`
/// beyond: one piece per [`PIECE`] cross sections (the last of a piece is the first of the
/// next).
pub(crate) fn stroke(run: &[Point], half: f32, fringe: f32) -> Vec<Triangles> {
    if run.len() < 2 {
        return Vec::new();
    }
    let sections = sections(run);
    let mut pieces = Vec::new();
    let mut start = 0;
    while start + 1 < sections.len() {
        let end = (start + PIECE).min(sections.len());
        let mut piece = Triangles::default();
        for &((x, y), (mx, my)) in &sections[start..end] {
            for (offset, alpha) in [(half + fringe, 0.0), (half, 1.0), (-half, 1.0), (-half - fringe, 0.0)] {
                piece.vertices.push(Vertex { x: x + mx * offset, y: y + my * offset, alpha });
            }
        }
        for segment in 0..(end - start - 1) as u16 {
            let (a, b) = (segment * 4, segment * 4 + 4);
            // The fringe, the line, the other fringe.
            for edge in 0..3 {
                let (a, b) = (a + edge, b + edge);
                piece.indices.extend([a, a + 1, b, a + 1, b + 1, b]);
            }
        }
        pieces.push(piece);
        start = end - 1;
    }
    pieces
}

/// The triangles that fill the part of the box under the line through `run`, down to
/// `bottom`: a quad under each segment (a line that goes back on itself covers twice).
pub(crate) fn fill_under(run: &[Point], bottom: f32) -> Vec<Triangles> {
    let mut pieces = Vec::new();
    let mut start = 0;
    while start + 1 < run.len() {
        let end = (start + PIECE).min(run.len());
        let mut piece = Triangles::default();
        for &(x, y) in &run[start..end] {
            piece.vertices.push(Vertex { x, y, alpha: 1.0 });
            piece.vertices.push(Vertex { x, y: bottom, alpha: 1.0 });
        }
        for segment in 0..(end - start - 1) as u16 {
            let (a, b) = (segment * 2, segment * 2 + 2);
            piece.indices.extend([a, a + 1, b, a + 1, b + 1, b]);
        }
        pieces.push(piece);
        start = end - 1;
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_are_read_in_runs() {
        assert_eq!(parse_runs(""), Vec::<Vec<Point>>::new());
        assert_eq!(parse_runs(" 0,0  10,5\n20,0 "), vec![vec![(0.0, 0.0), (10.0, 5.0), (20.0, 0.0)]]);
        // A missing value cuts the line; the same point twice is kept once.
        assert_eq!(
            parse_runs("0,0 1,1 1,1 - 3,3 4,x 5,5 6,6 nan,1"),
            vec![vec![(0.0, 0.0), (1.0, 1.0)], vec![(3.0, 3.0)], vec![(5.0, 5.0), (6.0, 6.0)]]
        );
    }

    #[test]
    fn a_straight_line_is_a_strip_around_it() {
        let pieces = stroke(&[(0.0, 10.0), (100.0, 10.0)], 2.0, 1.0);
        assert_eq!(pieces.len(), 1);
        let ys: Vec<f32> = pieces[0].vertices.iter().map(|v| v.y).collect();
        assert_eq!(ys, [13.0, 12.0, 8.0, 7.0, 13.0, 12.0, 8.0, 7.0]);
        let alphas: Vec<f32> = pieces[0].vertices.iter().map(|v| v.alpha).collect();
        assert_eq!(alphas, [0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0]);
        assert_eq!(pieces[0].indices.len(), 18);
    }

    #[test]
    fn a_corner_is_mitered_and_a_sharp_one_cut() {
        // A right angle: the outer corner at √2 half widths, on the bisector.
        let pieces = stroke(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], 1.0, 0.0);
        let corner = pieces[0].vertices[5];
        assert!((corner.x - 9.0).abs() < 1e-5 && (corner.y - 1.0).abs() < 1e-5, "{corner:?}");
        // Almost back on itself: beveled, two sections at the corner, each square to its
        // segment, the line as wide as elsewhere.
        let pieces = stroke(&[(0.0, 0.0), (10.0, 0.0), (0.0, 0.1)], 1.0, 0.0);
        assert_eq!(pieces[0].vertices.len(), 4 * 4);
        let (tip, other) = (pieces[0].vertices[5], pieces[0].vertices[9]);
        assert!((tip.x - 10.0).abs() < 1e-5 && (tip.y - 1.0).abs() < 1e-5, "{tip:?}");
        let reach = ((other.x - 10.0).powi(2) + other.y.powi(2)).sqrt();
        assert!((reach - 1.0).abs() < 1e-4, "{reach}");
    }

    #[test]
    fn a_long_line_is_drawn_in_pieces_that_join() {
        let run: Vec<Point> = (0..300).map(|i| (i as f32, (i % 7) as f32)).collect();
        let pieces = stroke(&run, 1.0, 1.0);
        assert_eq!(pieces.len(), 3); // 0–127, 127–254, 254–299
        assert_eq!(pieces[0].vertices[PIECE * 4 - 4..], pieces[1].vertices[..4]);
        for piece in &pieces {
            assert!(piece.indices.iter().all(|&i| (i as usize) < piece.vertices.len()));
        }
        let filled = fill_under(&run, 50.0);
        assert_eq!(filled.len(), 3);
        assert_eq!(filled[2].indices.len(), 45 * 6);
    }
}
