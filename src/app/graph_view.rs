use rune::{Color, El, LineCap, Shape, el};
use rune_kit::Kit;

use crate::design::{graph, radius, space};
use crate::model::{GraphEdge, GraphRow, History, UNCOMMITTED};

const LINE: f32 = space::XS;
const RADIUS: f32 = space::S;
const STUB: f32 = 0.2;
const DASH: f32 = 3.0;

fn color(index: u16, kit: &Kit) -> Color {
    if index == UNCOMMITTED {
        return kit.c.text_faint;
    }
    let palette = if kit.c.bg_base.luminance() < 0.5 {
        &graph::DARK
    } else {
        &graph::LIGHT
    };
    crate::design::rgb(palette[index as usize % palette.len()])
}

fn lane(index: u16) -> f32 {
    graph::LANE * (f32::from(index) + 1.0)
}

fn edge(shape: Shape, edge: &GraphEdge, mid: f32, pitch: f32, origin: f32, kit: &Kit) -> Shape {
    let (from, to) = if pitch > 0.0 {
        (lane(edge.from), lane(edge.to))
    } else {
        (lane(edge.to), lane(edge.from))
    };
    let end = mid + pitch * 0.5;
    let ink = color(edge.color, kit);
    if edge.color == UNCOMMITTED {
        return dashed_edge(shape, from, mid, end, origin, ink);
    }
    if from == to {
        return shape.line([from, mid], [to, end], LINE, LineCap::Round, ink);
    }

    const STEPS: usize = 6;
    let stub = pitch * STUB;
    let diagonal_y = pitch - 2.0 * stub;
    let diagonal_x = to - from;
    let length = diagonal_x.hypot(diagonal_y);
    let corner_y = mid + stub;
    let rounding = f32::from(radius::L).min(stub.abs() * 0.5).min(length * 0.5);
    let start_y = corner_y - rounding.copysign(stub);
    let bend_x = diagonal_x * rounding / length;
    let bend_y = diagonal_y * rounding / length;
    let mut points = Vec::with_capacity(STEPS + 3);
    points.push([from, mid]);
    points.extend((0..=STEPS).map(|i| {
        let t = i as f32 / STEPS as f32;
        let u = 1.0 - t;
        [
            from + t * t * bend_x,
            corner_y + u * u * (start_y - corner_y) + t * t * bend_y,
        ]
    }));
    points.push([from.midpoint(to), end]);
    shape.stroke(points, LINE, ink)
}

fn dashed_edge(mut shape: Shape, x: f32, a: f32, b: f32, origin: f32, ink: Color) -> Shape {
    let start = a.min(b);
    let end = a.max(b);
    let mut dash = start - (start - origin).rem_euclid(2.0 * DASH);
    while dash < end {
        if dash + DASH > start {
            shape = shape.line([x, dash], [x, dash + DASH], LINE, LineCap::Butt, ink);
        }
        dash += 2.0 * DASH;
    }
    shape
}

pub(super) fn cell(
    history: &History,
    index: Option<usize>,
    pitch: f32,
    links: bool,
    kit: &Kit,
) -> El {
    let height = pitch - space::S;
    let cell = el().size(graph::width(history.lanes), height).a11y_hidden();
    let Some((index, current)) =
        index.and_then(|index| history.graph.get(index).map(|row| (index, row)))
    else {
        return cell;
    };
    let mut shape = Shape::new();
    let mid = height * 0.5;
    if links {
        let origin = mid - index as f32 * pitch + RADIUS + LINE * 0.5;
        let prev_edges = index
            .checked_sub(1)
            .and_then(|index| history.graph.get(index))
            .map_or(&[][..], |row| row.edges.as_slice());
        for previous in prev_edges {
            shape = edge(shape, previous, mid, -pitch, origin, kit);
        }
        for next in &current.edges {
            shape = edge(shape, next, mid, pitch, origin, kit);
        }
    }
    cell.shape(dot(shape, current, mid, kit))
}

fn dot(shape: Shape, row: &GraphRow, mid: f32, kit: &Kit) -> Shape {
    let center_x = lane(row.lane);
    let circle = |radius| [center_x - radius, mid - radius, 2.0 * radius, 2.0 * radius];
    let ink = color(row.color, kit);
    if row.head || row.color == UNCOMMITTED {
        let outer = RADIUS + LINE * 0.5;
        let inner = RADIUS - LINE * 0.5;
        shape.rounded_rect(circle(outer), outer, ink).rounded_rect(
            circle(inner),
            inner,
            kit.c.bg_base,
        )
    } else {
        shape.rounded_rect(circle(RADIUS), RADIUS, ink)
    }
}
