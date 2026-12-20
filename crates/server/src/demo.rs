//! The fictional demo municipality "Musterhausen" (PRD FR-42, FR-43).
//!
//! Only compiled with the `demo` feature, so production builds do not contain
//! it. The streets come from the fictional fixture; the statuses are made up so
//! that every status is visible on the map.

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use domain::{Coord, PieceStatus};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::import::{ImportError, StreetSource, import_municipality};
use crate::overpass::parse_response;
use crate::store::{Municipality, MunicipalityRef, Store};

const STREETS: &str = include_str!("../tests/fixtures/musterhausen_v1.json");

struct Fixture;

impl StreetSource for Fixture {
    fn fetch_streets(
        &self,
        _osm_relation_id: i64,
    ) -> Result<Vec<crate::import::SourceStreet>, ImportError> {
        Ok(parse_response(STREETS)?)
    }
}

/// Day of a demo collection when none is given: far in the future, so it stays open.
const DEFAULT_DAY: &str = "2099-12-31";

#[derive(Deserialize, Default)]
struct NewDemoCollection {
    /// `YYYY-MM-DD`; defaults to [`DEFAULT_DAY`].
    day: Option<String>,
    /// One of the demo municipalities (`GET /demo/info`); defaults to the first.
    municipality: Option<i64>,
    /// An area layout of that municipality to use; without it a fresh one is made from the data.
    layout: Option<i64>,
    /// Keep the generated layout in the list, to copy and edit it in the layout editor.
    #[serde(default)]
    keep_layout: bool,
}

/// What the demo routes know: the store and which municipalities demo collections use.
#[derive(Clone)]
struct DemoState {
    store: crate::web::SharedStore,
    /// Names of the demo municipalities (`PASAGO_DEMO_MUNICIPALITY`, comma separated), compared
    /// without case; empty: see [`demo_municipalities`].
    selection: Vec<String>,
}

fn internal<E>(_: E) -> StatusCode {
    StatusCode::INTERNAL_SERVER_ERROR
}

/// The municipalities the demo is offered on: the selected ones by name, in the order of the
/// selection; without selection the fictional Musterhausen if present, else every municipality in
/// the database (so a database with only local data is found without configuration).
fn demo_municipalities(
    store: &Store,
    selection: &[String],
) -> Result<Vec<Municipality>, StatusCode> {
    let all = store.municipalities().map_err(internal)?;
    if selection.is_empty() {
        let (fixture, other): (Vec<_>, Vec<_>) = all
            .into_iter()
            .partition(|m| m.osm_relation_id == DEMO_RELATION_ID);
        return Ok(if fixture.is_empty() { other } else { fixture });
    }
    Ok(selection
        .iter()
        .filter_map(|name| all.iter().find(|m| m.name.eq_ignore_ascii_case(name)))
        .cloned()
        .collect())
}

/// The municipality demo collections are made on: the requested one (by id, it must be one of
/// the demo municipalities), else the first.
fn demo_municipality(
    store: &Store,
    selection: &[String],
    requested: Option<i64>,
) -> Result<Municipality, StatusCode> {
    let mut list = demo_municipalities(store, selection)?;
    match requested {
        Some(id) => list.into_iter().find(|m| m.id == id),
        None => (!list.is_empty()).then(|| list.remove(0)),
    }
    .ok_or(StatusCode::NOT_FOUND)
}

/// Convex hull of the points (Andrew's monotone chain), counter-clockwise, without repeating the
/// first point. Fewer than three distinct points are returned as they are.
#[must_use]
pub fn convex_hull(points: &[Coord]) -> Vec<Coord> {
    let mut p = points.to_vec();
    p.sort_by(|a, b| a.lon.total_cmp(&b.lon).then(a.lat.total_cmp(&b.lat)));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let cross = |o: Coord, a: Coord, b: Coord| {
        (a.lon - o.lon) * (b.lat - o.lat) - (a.lat - o.lat) * (b.lon - o.lon)
    };
    let chain = |points: &mut dyn Iterator<Item = &Coord>| {
        let mut chain: Vec<Coord> = Vec::new();
        for &c in points {
            while chain.len() >= 2
                && cross(chain[chain.len() - 2], chain[chain.len() - 1], c) <= 0.0
            {
                chain.pop();
            }
            chain.push(c);
        }
        chain.pop();
        chain
    };
    let mut hull = chain(&mut p.iter());
    hull.extend(chain(&mut p.iter().rev()));
    hull
}

/// `GET /demo/info`: the municipalities the demo is offered on, for the start page. `municipality`
/// is the name of the first (the one demo collections use when none is requested).
async fn info(State(state): State<DemoState>) -> Result<Json<Value>, StatusCode> {
    let store = state.store.lock().map_err(internal)?;
    let list = demo_municipalities(&store, &state.selection)?;
    let first = list.first().ok_or(StatusCode::NOT_FOUND)?.name.clone();
    let mut out = Vec::new();
    for m in &list {
        let Some(version) = store.versions(m.id).map_err(internal)?.pop() else {
            continue;
        };
        let pieces = store.pieces(version.id).map_err(internal)?;
        let Some((min, max, _)) = extent(&pieces) else {
            continue;
        };
        let points: Vec<Coord> = pieces
            .iter()
            .flat_map(|p| p.geometry.iter().copied())
            .collect();
        let has = |name: &str| {
            pieces
                .iter()
                .any(|p| p.street_name.as_deref() == Some(name))
        };
        out.push(json!({
            "id": m.id,
            "name": m.name,
            "centre": { "lon": f64::midpoint(min.lon, max.lon), "lat": f64::midpoint(min.lat, max.lat) },
            "bounds": [min.lon, min.lat, max.lon, max.lat],
            "outline": convex_hull(&points).iter().map(|c| [c.lon, c.lat]).collect::<Vec<_>>(),
            "piece_count": pieces.len(),
            // How the demo layout of this municipality is made (see `add_demo_areas`).
            "demo_layout": if m.osm_relation_id == DEMO_RELATION_ID {
                "strips"
            } else if BORDER_STREETS.iter().all(|s| has(s)) {
                "border_streets"
            } else {
                "quadrants"
            },
        }));
    }
    Ok(Json(
        json!({ "municipality": first, "municipalities": out }),
    ))
}

/// Four areas (north-west, north-east, south-west, south-east) that together cover the
/// bounding box `min`..`max`: the default layout of a municipality without a drawn one.
#[must_use]
pub fn quadrants(min: Coord, max: Coord) -> Vec<(&'static str, Vec<Coord>)> {
    let mid = Coord {
        lon: f64::midpoint(min.lon, max.lon),
        lat: f64::midpoint(min.lat, max.lat),
    };
    let rect = |west: f64, south: f64, east: f64, north: f64| {
        vec![
            Coord {
                lon: west,
                lat: south,
            },
            Coord {
                lon: east,
                lat: south,
            },
            Coord {
                lon: east,
                lat: north,
            },
            Coord {
                lon: west,
                lat: north,
            },
        ]
    };
    vec![
        ("Nordwest", rect(min.lon, mid.lat, mid.lon, max.lat)),
        ("Nordost", rect(mid.lon, mid.lat, max.lon, max.lat)),
        ("Südwest", rect(min.lon, min.lat, mid.lon, mid.lat)),
        ("Südost", rect(mid.lon, min.lat, max.lon, mid.lat)),
    ]
}

/// Bounding box of the pieces, and the street vertex nearest to its middle.
fn extent(pieces: &[crate::store::StoredPiece]) -> Option<(Coord, Coord, Coord)> {
    let all: Vec<Coord> = pieces
        .iter()
        .flat_map(|p| p.geometry.iter().copied())
        .collect();
    let first = *all.first()?;
    let (mut min, mut max) = (first, first);
    for c in &all {
        min = Coord {
            lon: min.lon.min(c.lon),
            lat: min.lat.min(c.lat),
        };
        max = Coord {
            lon: max.lon.max(c.lon),
            lat: max.lat.max(c.lat),
        };
    }
    let mid_lon = f64::midpoint(min.lon, max.lon);
    let mid_lat = f64::midpoint(min.lat, max.lat);
    let distance = |c: &Coord| (c.lon - mid_lon).powi(2) + (c.lat - mid_lat).powi(2);
    let nearest = all
        .into_iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .unwrap_or(first);
    Some((min, max, nearest))
}

/// Creates a collection on a demo municipality, with an area layout the caller chose or with a
/// fresh one made from the data. Without admin password: it only exists in demo builds that run in
/// demo mode.
///
/// The fictional Musterhausen gets three strips, any other (local) municipality the border street
/// layout or four quadrants, and a collection point on the street nearest to its middle.
async fn create_collection(
    State(state): State<DemoState>,
    body: Option<Json<NewDemoCollection>>,
) -> Result<(StatusCode, Json<Value>), StatusCode> {
    let request = body.map(|Json(b)| b).unwrap_or_default();
    let day = request.day.unwrap_or_else(|| DEFAULT_DAY.to_owned());
    if domain::closing::parse_day(&day).is_none() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut store = state.store.lock().map_err(internal)?;
    let municipality = demo_municipality(&store, &state.selection, request.municipality)?;
    let (layout, kind, point, generated) = if let Some(id) = request.layout {
        // A layout the caller made (or the template from before): used as it is.
        let layout = store
            .layout(id)
            .map_err(internal)?
            .filter(|l| l.municipality_id == municipality.id)
            .ok_or(StatusCode::NOT_FOUND)?;
        let pieces = store.pieces(layout.version_id).map_err(internal)?;
        let point = extent(&pieces).map(|(_, _, nearest)| nearest);
        (layout, "chosen", point, false)
    } else {
        let layout = store
            .create_layout(municipality.id, "Demo-Gebietsaufteilung", None)
            .map_err(internal)?
            .ok_or(StatusCode::NOT_FOUND)?;
        let made =
            add_demo_areas(&mut store, &layout, &municipality, BORDER_STREETS).map_err(internal)?;
        store
            .rename_layout(layout.id, made.kind.layout_name())
            .map_err(internal)?;
        eprintln!("demo layout: {:?}", made.kind);
        let kind = match made.kind {
            LayoutKind::Strips => "strips",
            LayoutKind::BorderStreets { .. } => "border_streets",
            LayoutKind::Quadrants => "quadrants",
        };
        (layout, kind, made.point, true)
    };
    let outcome = store
        .create_collection(layout.id, &day, point, &crate::token::random_hex())
        .map_err(internal)?;
    if generated && !request.keep_layout {
        // The collection has its own copy of the areas. Keeping the generated layout would fill the
        // list of the start page with one "Demo-Gebietsaufteilung" per started demo.
        store.delete_layout(layout.id).map_err(internal)?;
    }
    match outcome {
        crate::store::CreateOutcome::Created(c) => Ok((
            StatusCode::CREATED,
            Json(json!({
                "token": c.token,
                "join_path": format!("/#join/{}", c.token),
                "municipality": c.municipality_name,
                "collection_point": { "lon": c.collection_point.lon, "lat": c.collection_point.lat },
                "layout": kind,
                // Where the simulated vehicle starts; `null`: the simulator's own default, which
                // is the south end of Hauptstrasse in Musterhausen.
                "simulator_start": point
                    .map(|p| json!({ "lon": p.lon, "lat": p.lat })),
            })),
        )),
        _ => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

/// Names of the demo areas along the longer side of the municipality: west to east, or north to south.
const WEST_EAST: [&str; 3] = ["West", "Mitte", "Ost"];
const NORTH_SOUTH: [&str; 3] = ["Nord", "Mitte", "Süd"];

/// Splits the bounds of the layout's streets into three strips along the longer side and makes
/// each an area, so a demo shows claims and area bars. Data-driven: works for any municipality.
fn add_default_areas(
    store: &mut Store,
    layout: &crate::store::AreaLayout,
) -> Result<(), crate::store::StoreError> {
    let coords: Vec<_> = store
        .pieces(layout.version_id)?
        .into_iter()
        .flat_map(|p| p.geometry)
        .collect();
    if coords.is_empty() {
        return Ok(());
    }
    let fold = |f: fn(f64, f64) -> f64, init: f64, get: fn(&domain::Coord) -> f64| {
        coords.iter().map(get).fold(init, f)
    };
    let (west, east) = (
        fold(f64::min, f64::MAX, |c| c.lon),
        fold(f64::max, f64::MIN, |c| c.lon),
    );
    let (south, north) = (
        fold(f64::min, f64::MAX, |c| c.lat),
        fold(f64::max, f64::MIN, |c| c.lat),
    );
    // Degrees of longitude are shorter than degrees of latitude; compare in metres, roughly.
    let wide = (east - west) * south.to_radians().cos() >= north - south;
    let margin = 0.0002;
    let (lo, hi, names) = if wide {
        (west, east, WEST_EAST)
    } else {
        (south, north, NORTH_SOUTH)
    };
    let step = (hi - lo) / 3.0;
    for (i, name) in names.iter().enumerate() {
        let mut a = lo + step * i as f64;
        let mut b = lo + step * (i + 1) as f64;
        if i == 0 {
            a -= margin;
        }
        if i == 2 {
            b += margin;
        }
        let corner = |along: f64, across: f64| {
            if wide {
                domain::Coord {
                    lon: along,
                    lat: across,
                }
            } else {
                domain::Coord {
                    lon: across,
                    lat: along,
                }
            }
        };
        let (c0, c1) = if wide {
            (south - margin, north + margin)
        } else {
            (west - margin, east + margin)
        };
        let polygon = [corner(a, c0), corner(b, c0), corner(b, c1), corner(a, c1)];
        store.create_area(layout.id, name, &polygon)?;
    }
    Ok(())
}

/// The two streets that border the areas of the Niederrohrdorf demo. They are found by name in
/// the imported street data at seed time; nothing about them is committed.
pub const BORDER_STREETS: [&str; 2] = ["Mellingerstrasse", "Bremgartenstrasse"];

/// OpenStreetMap ways of the Niederrohrdorf demo that are marked "not relevant" (excluded): the three
/// small side streets that join the Holzrütistrasse from the south between its crossings with the
/// Rennweg and the Bremgartenstrasse, and the two ways of the Mellingerstrasse outside the village
/// (the road from Stetten to Mellingen past Holzrüti). A way that the data
/// does not have is skipped, so other municipalities are not affected.
pub const EXCLUDED_WAYS: [i64; 5] = [
    891_679_873,
    891_679_874,
    103_512_288,
    625_316_266,
    625_316_267,
];

/// Where the border between Südost and Nordost runs in the Niederrohrdorf demo: no named street
/// carries it, so it was drawn by hand: along the streets to the junction at the east end of the
/// village (two points on streets), then a free point at the village edge. Points that are not
/// on the street data of a municipality are ignored, so other municipalities are not affected.
const EAST_BORDER: [(f64, f64, bool); 3] = [
    (8.307_750_146_978_414, 47.423_701_123_123_56, true),
    (8.309_522_9, 47.424_635_3, true),
    (8.311_043_172_147_578, 47.424_775_321_465_44, false),
];

/// How the areas of a demo collection were made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutKind {
    /// The fictional Musterhausen: three strips.
    Strips,
    /// Four areas around the roundabout of the border streets, with halves on their pieces.
    BorderStreets {
        /// Pieces per area (whole), in the order of the areas.
        whole: Vec<usize>,
        /// Border pieces with halves.
        border: usize,
    },
    /// The border streets are missing in the data: four quadrants of the street extent.
    Quadrants,
}

/// What [`add_demo_areas`] made.
#[derive(Debug)]
pub struct DemoAreas {
    /// The collection point; `None`: the default one.
    pub point: Option<Coord>,
    pub kind: LayoutKind,
}

/// Areas of a demo collection, and its collection point. The fictional Musterhausen gets three
/// strips ([`add_default_areas`], collection point: the default). Any other municipality (local
/// data) gets, if it has the `border` streets, four areas around where they meet and halves on
/// their pieces ([`add_border_areas`]), otherwise four quadrants of its street extent. The
/// collection point is the street vertex nearest to the middle (the roundabout for border streets).
///
/// # Errors
/// On database errors.
pub fn add_demo_areas(
    store: &mut Store,
    layout: &crate::store::AreaLayout,
    municipality: &Municipality,
    border: [&str; 2],
) -> Result<DemoAreas, crate::store::StoreError> {
    if municipality.osm_relation_id == DEMO_RELATION_ID {
        add_default_areas(store, layout)?;
        return Ok(DemoAreas {
            point: None,
            kind: LayoutKind::Strips,
        });
    }
    if let Some(done) = add_border_areas(store, layout, border)? {
        return Ok(done);
    }
    let pieces = store.pieces(layout.version_id)?;
    let Some((min, max, nearest)) = extent(&pieces) else {
        return Ok(DemoAreas {
            point: None,
            kind: LayoutKind::Quadrants,
        });
    };
    for (name, polygon) in quadrants(min, max) {
        store.create_area(layout.id, name, &polygon)?;
    }
    Ok(DemoAreas {
        point: Some(nearest),
        kind: LayoutKind::Quadrants,
    })
}

/// How near (metres) a corner of the derived polygon has to be to a street node to count as a
/// point on the street.
const SNAP_M: f64 = 2.0;

/// Length of a polyline in metres.
fn length_m(points: &[Coord]) -> f64 {
    points
        .windows(2)
        .map(|w| domain::polyline_length_m(&[w[0], w[1]]))
        .sum()
}

/// The border points of an area polygon: corners on a street are snapped points, the others are
/// free points at the village edge. Of a run of snapped corners only as many are kept as the
/// route along the streets needs to run exactly where the run runs (a longer jump could take a
/// shorter way over other streets).
fn border_vertices(
    graph: &domain::border_route::StreetGraph,
    on_border_street: &dyn Fn(usize) -> bool,
    polygon: &[Coord],
) -> Vec<domain::border_route::BorderVertex> {
    use domain::border_route::BorderVertex;
    let snapped: Vec<Option<Coord>> = polygon
        .iter()
        .map(|c| {
            graph.snap(*c, SNAP_M).map(|s| Coord {
                lon: s.lon,
                lat: s.lat,
            })
        })
        .collect();
    // Start at a free corner, so no run wraps around the end of the list.
    let start = snapped.iter().position(Option::is_none).unwrap_or(0);
    let n = polygon.len();
    let at = |i: usize| (start + i) % n;
    let vertex = |c: Coord, snapped: bool| BorderVertex {
        lon: c.lon,
        lat: c.lat,
        snapped,
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let Some(first) = snapped[at(i)] else {
            out.push(vertex(polygon[at(i)], false));
            i += 1;
            continue;
        };
        let mut end = i;
        while end + 1 < n && snapped[at(end + 1)].is_some() {
            end += 1;
        }
        let run: Vec<Coord> = (i..=end).filter_map(|k| snapped[at(k)]).collect();
        out.push(vertex(first, true));
        let mut from = 0;
        while from + 1 < run.len() {
            // The farthest corner the route still reaches along the run itself.
            let mut best = from + 1;
            for to in from + 2..run.len() {
                let along = length_m(&run[from..=to]);
                let exact = graph
                    .route(run[from], run[to])
                    .is_some_and(|(coords, route)| {
                        // Only along the border streets, and as long as the run itself.
                        route.iter().all(|r| on_border_street(r.piece))
                            && (length_m(&coords) - along).abs() <= along * 0.005 + 1.0
                    });
                if exact {
                    best = to;
                }
            }
            out.push(vertex(run[best], true));
            from = best;
        }
        i = end + 1;
    }
    out
}

/// The layout around the roundabout of two border streets (issue 28): one area per sector, whole
/// pieces by polygon, and the pieces of the two streets as border pieces with a half per side
/// (PRD FR-4). `None` if the data lacks the streets or they do not cross near each other.
fn add_border_areas(
    store: &mut Store,
    layout: &crate::store::AreaLayout,
    border: [&str; 2],
) -> Result<Option<DemoAreas>, crate::store::StoreError> {
    use domain::border_layout::{PieceGeometry, border_layout_with_hints};
    let pieces = store.pieces(layout.version_id)?;
    let geometry: Vec<_> = pieces
        .iter()
        .map(|p| PieceGeometry {
            street_name: p.street_name.as_deref(),
            geometry: &p.geometry,
        })
        .collect();
    let hint: domain::border_layout::BorderHint = EAST_BORDER
        .iter()
        .map(|&(lon, lat, snapped)| (Coord { lon, lat }, snapped))
        .collect();
    let Some(found) = border_layout_with_hints(&geometry, border, &[hint]) else {
        return Ok(None);
    };
    // The areas are drawn like the admin draws them (ADR 0006): points on the border streets are
    // snapped, the route between them follows the streets; the village edge is free points.
    let graph = domain::border_route::StreetGraph::new(
        &pieces
            .iter()
            .map(|p| p.geometry.clone())
            .collect::<Vec<_>>(),
    );
    // The border pieces: the named streets and the streets that carry them on (border_layout).
    let on_border: std::collections::HashSet<usize> =
        found.halves.iter().map(|h| h.piece).collect();
    let mut area_ids = Vec::new();
    for (name, polygon) in &found.areas {
        let vertices = border_vertices(&graph, &|i| on_border.contains(&i), polygon);
        match store.create_bordered_area(layout.id, name, &vertices)? {
            crate::store::BorderOutcome::Created(area) => area_ids.push(area.id),
            _ => {
                for id in area_ids {
                    store.delete_area(layout.id, id)?;
                }
                return Ok(None);
            }
        }
    }
    for way in EXCLUDED_WAYS {
        store.set_street_marking(layout.id, way, Some(domain::Marking::NotRelevant))?;
    }
    assign_leftovers(store, layout.id)?;
    let border_pieces = store
        .layout_piece_details(layout.id)?
        .unwrap_or_default()
        .iter()
        .filter(|d| matches!(d.assignment, domain::PieceAssignment::Halves { .. }))
        .count();
    let mut whole = Vec::new();
    for id in &area_ids {
        whole.push(usize::try_from(store.area_piece_count(*id)?).unwrap_or(0));
    }
    let point = collection_point_on(&pieces, COLLECTION_STREET, border[1], COLLECTION_OFFSET_M)
        .unwrap_or(found.roundabout);
    Ok(Some(DemoAreas {
        point: Some(point),
        kind: LayoutKind::BorderStreets {
            whole,
            border: border_pieces,
        },
    }))
}

/// The street the collection point of the border-street demo lies on, and how far (metres) from
/// the second border street it is.
const COLLECTION_STREET: &str = "Esterlistrasse";
const COLLECTION_OFFSET_M: f64 = 50.0;

/// The vertex of `street` whose distance to the nearest vertex of `from_street` is closest to
/// `offset_m`. `None` if one of the streets is missing in the data.
fn collection_point_on(
    pieces: &[crate::store::StoredPiece],
    street: &str,
    from_street: &str,
    offset_m: f64,
) -> Option<Coord> {
    let vertices = |name: &str| -> Vec<Coord> {
        pieces
            .iter()
            .filter(|p| p.street_name.as_deref() == Some(name))
            .flat_map(|p| p.geometry.iter().copied())
            .collect()
    };
    let (on, from) = (vertices(street), vertices(from_street));
    let metres = |a: &Coord, b: &Coord| {
        let dy = (a.lat - b.lat) * 111_320.0;
        let dx = (a.lon - b.lon) * 111_320.0 * a.lat.to_radians().cos();
        dx.hypot(dy)
    };
    let gap = |c: &Coord| {
        from.iter()
            .map(|f| metres(c, f))
            .fold(f64::INFINITY, f64::min)
    };
    on.into_iter()
        .map(|c| ((gap(&c) - offset_m).abs(), c))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, c)| c)
}

/// Every street that is not excluded belongs to an area: a piece no polygon reaches (a lone road
/// far from the village) goes to the area of the nearest piece that has one.
fn assign_leftovers(store: &mut Store, layout_id: i64) -> Result<(), crate::store::StoreError> {
    let details = store.layout_piece_details(layout_id)?.unwrap_or_default();
    let area_of = |a: &domain::PieceAssignment| match *a {
        domain::PieceAssignment::Whole(id) => Some(id),
        domain::PieceAssignment::Halves { left, right } => left.or(right),
        domain::PieceAssignment::Unassigned => None,
    };
    let cos = details
        .iter()
        .find_map(|d| d.piece.geometry.first())
        .map_or(1.0, |c| c.lat.to_radians().cos());
    let xy = |c: &Coord| (c.lon * cos, c.lat);
    let placed: Vec<(i64, Vec<(f64, f64)>)> = details
        .iter()
        .filter_map(|d| {
            area_of(&d.assignment).map(|id| (id, d.piece.geometry.iter().map(xy).collect()))
        })
        .collect();
    for d in details
        .iter()
        .filter(|d| d.marking.is_none() && area_of(&d.assignment).is_none())
    {
        let mine: Vec<(f64, f64)> = d.piece.geometry.iter().map(xy).collect();
        let nearest = placed
            .iter()
            .map(|(id, other)| {
                let dist = mine
                    .iter()
                    .flat_map(|a| other.iter().map(move |b| (a.0 - b.0).hypot(a.1 - b.1)))
                    .fold(f64::INFINITY, f64::min);
                (dist, *id)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, id)) = nearest {
            store.set_piece_area(layout_id, d.piece.osm_way_id, d.piece.index, Some(id))?;
        }
    }
    Ok(())
}

impl LayoutKind {
    /// The name of the area layout; it tells the admin which layout the demo fell back to.
    fn layout_name(&self) -> &'static str {
        match self {
            Self::Strips | Self::BorderStreets { .. } => "Demo-Gebietsaufteilung",
            Self::Quadrants => "Demo-Gebietsaufteilung (Viertel, Grenzstrassen nicht gefunden)",
        }
    }
}

/// `POST /demo/collections` (`{day?, municipality?, layout?}`): a demo collection with a join link, and `GET /demo/info`.
/// The caller nests this router under `/api`, and only when the server runs in demo mode
/// (`PASAGO_DEMO=1`). `selection` is the name of the municipality to use (see
/// [`demo_municipality`]).
pub fn router(store: crate::web::SharedStore, selection: Option<String>) -> Router {
    let selection = selection
        .iter()
        .flat_map(|s| s.split(','))
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .collect();
    Router::new()
        .route("/demo/collections", post(create_collection))
        .route("/demo/info", get(info))
        .with_state(DemoState { store, selection })
}

/// The admin routes without the admin password, for the area layout editor on the demo start page
/// (to be nested under `/api/demo/admin`). A demo server is for local use only: anyone who can
/// reach it can edit its data. Like [`router`] it only exists in demo builds, and the caller adds
/// it only in demo mode.
pub fn admin_router(
    store: crate::web::SharedStore,
    source: std::sync::Arc<dyn StreetSource + Send + Sync>,
) -> Router {
    crate::admin::router_without_password(store, source)
}

const DEMO_RELATION_ID: i64 = 424_242;

/// Imports Musterhausen from the fixture and sets some statuses.
///
/// # Errors
/// If the import or a status update fails.
pub fn seed(store: &mut Store) -> Result<(), ImportError> {
    let municipality = MunicipalityRef {
        osm_relation_id: DEMO_RELATION_ID,
        name: "Musterhausen".to_owned(),
    };
    let version = import_municipality(store, &Fixture, &municipality)?;
    for index in 0..=3 {
        store.set_piece_status(version.id, 1001, index, PieceStatus::Controlled)?;
    }
    for index in 4..=6 {
        store.set_piece_status(version.id, 1001, index, PieceStatus::Collected)?;
    }
    store.set_piece_status(version.id, 1003, 1, PieceStatus::Excluded)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_is_present_in_the_demo_municipality() {
        let mut store = Store::open_in_memory().unwrap();
        seed(&mut store).unwrap();
        let version = store
            .versions(store.municipalities().unwrap()[0].id)
            .unwrap()[0]
            .id;
        let statuses: Vec<_> = store
            .pieces_with_status(version)
            .unwrap()
            .into_iter()
            .map(|(_, s)| s)
            .collect();
        for status in PieceStatus::ALL {
            assert!(statuses.contains(&status), "{status:?} missing");
        }
    }

    /// Fictional streets: Hauptstrasse west-east, Bahnhofstrasse south-north, crossing at
    /// (47.0, 8.0), and a Gartenweg in the north-east.
    struct Crossing;
    impl StreetSource for Crossing {
        fn fetch_streets(&self, _: i64) -> Result<Vec<crate::import::SourceStreet>, ImportError> {
            let way = |id, name: &str, a: (f64, f64), b: (f64, f64)| crate::import::SourceStreet {
                osm_way_id: id,
                name: Some(name.to_owned()),
                geometry: vec![Coord { lon: a.0, lat: a.1 }, Coord { lon: b.0, lat: b.1 }],
            };
            Ok(vec![
                way(1, "Hauptstrasse", (7.997, 47.0), (8.0, 47.0)),
                way(2, "Hauptstrasse", (8.0, 47.0), (8.003, 47.0)),
                way(3, "Bahnhofstrasse", (8.0, 46.997), (8.0, 47.0)),
                way(4, "Bahnhofstrasse", (8.0, 47.0), (8.0, 47.003)),
                way(5, "Gartenweg", (8.001, 47.001), (8.002, 47.001)),
                way(6, "Seeweg", (7.998, 46.998), (7.998, 46.999)),
            ])
        }
    }

    fn local_layout(border: [&str; 2]) -> (Store, DemoAreas, i64) {
        let mut store = Store::open_in_memory().unwrap();
        let reference = MunicipalityRef {
            osm_relation_id: 7,
            name: "Beispielstadt".to_owned(),
        };
        import_municipality(&mut store, &Crossing, &reference).unwrap();
        let municipality = store.municipalities().unwrap().remove(0);
        let layout = store
            .create_layout(municipality.id, "Demo", None)
            .unwrap()
            .unwrap();
        let made = add_demo_areas(&mut store, &layout, &municipality, border).unwrap();
        (store, made, layout.id)
    }

    #[test]
    fn border_streets_make_four_areas_with_halves_on_their_pieces() {
        let (store, made, layout) = local_layout(["Hauptstrasse", "Bahnhofstrasse"]);
        let areas = store.areas(layout).unwrap();
        let names: Vec<_> = areas.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Südwest", "Nordost", "Südost", "Nordwest"]);
        let LayoutKind::BorderStreets { whole, border } = made.kind else {
            panic!("expected the border street layout");
        };
        // Every piece of the two streets has halves in two areas; Gartenweg is whole in Nordost,
        // Seeweg whole in Südwest.
        assert!(border > 0);
        assert_eq!(
            whole,
            [11, 8, 0, 0],
            "Seeweg and Gartenweg pieces (about 10 m each)"
        );
        let details = store.layout_piece_details(layout).unwrap().unwrap();
        for d in details {
            let name = d.piece.street_name.as_deref().unwrap();
            let on_border = name == "Hauptstrasse" || name == "Bahnhofstrasse";
            let halves = matches!(
                d.assignment,
                domain::PieceAssignment::Halves { left: Some(l), right: Some(r) } if l != r
            );
            assert_eq!(halves, on_border, "{name}");
            assert_ne!(d.assignment, domain::PieceAssignment::Unassigned, "{name}");
        }
        assert!(made.point.is_some());
    }

    #[test]
    fn missing_border_streets_fall_back_to_quadrants() {
        let (store, made, layout) = local_layout(["Mellingerstrasse", "Bremgartenstrasse"]);
        assert_eq!(made.kind, LayoutKind::Quadrants);
        assert_eq!(store.areas(layout).unwrap().len(), 4);
        assert!(
            made.kind.layout_name().contains("nicht gefunden"),
            "the layout name says that the fallback was used"
        );
    }
}
