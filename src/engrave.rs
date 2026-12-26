//! Verovio lays a score out as SVG, resvg turns it into pixels. Runs on its own
//! thread, because both take a moment.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{ColorImage, Pos2, Rect, pos2, vec2};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;
use verovio::Toolkit;

use crate::practice::{Step, base_id, build_steps};

/// Height of one slice of the page, so long scores fit in GPU textures.
const TILE: u32 = 1024;
const VEROVIO_SCALE: f32 = 45.0;

#[derive(Clone, PartialEq)]
pub struct Request {
    pub path: PathBuf,
    /// Width available for the page, in logical pixels before zoom.
    pub width: f32,
    pub zoom: f32,
    /// Device pixels per logical pixel.
    pub pixels_per_point: f32,
}

/// One note, rasterised alone in white so it can be drawn tinted over the page.
pub struct Sprite {
    pub image: ColorImage,
    /// Where it sits on the page, in logical pixels.
    pub rect: Rect,
    /// Vertical extent of the line of music it belongs to.
    pub system: (f32, f32),
}

pub struct Page {
    pub size: eframe::egui::Vec2,
    pub tiles: Vec<(Rect, ColorImage)>,
    pub notes: HashMap<String, Sprite>,
    pub steps: Vec<Step>,
    pub bar_starts: Vec<f64>,
    pub end_q: f64,
}

pub struct Engraver {
    requests: Sender<Request>,
    pub results: Receiver<(Request, Result<Page, String>)>,
}

impl Engraver {
    pub fn start(wake: impl Fn() + Send + 'static) -> Self {
        let (requests, inbox) = channel::<Request>();
        let (outbox, results) = channel();
        std::thread::spawn(move || {
            let fonts = usvg::FontdbResolver::new(fonts);
            let resolvers = usvg::Resolvers {
                font: &fonts,
                ..Default::default()
            };
            let mut toolkit = Toolkit::new();
            while let Ok(mut request) = inbox.recv() {
                // Only the newest request matters.
                while let Ok(newer) = inbox.try_recv() {
                    request = newer;
                }
                let result = engrave(&mut toolkit, &resolvers, &request);
                if outbox.send((request, result)).is_err() {
                    break;
                }
                wake();
            }
        });
        Self { requests, results }
    }

    pub fn request(&self, request: Request) {
        let _ = self.requests.send(request);
    }
}

/// System fonts for the score's text, plus Leipzig for the music symbols in it.
fn fonts() -> usvg::fontdb::Database {
    let mut db = usvg::fontdb::Database::new();
    db.load_system_fonts();
    db.load_font_data(include_bytes!("../assets/Leipzig.ttf").to_vec());
    // Verovio asks for "Times"; make sure something answers.
    for family in [
        "Times New Roman",
        "Liberation Serif",
        "DejaVu Serif",
        "Noto Serif",
    ] {
        let query = usvg::fontdb::Query {
            families: &[usvg::fontdb::Family::Name(family)],
            ..Default::default()
        };
        if db.query(&query).is_some() {
            db.set_serif_family(family);
            break;
        }
    }
    db
}

fn engrave(tk: &mut Toolkit, fonts: &usvg::Resolvers, request: &Request) -> Result<Page, String> {
    let fail = |e: &dyn std::fmt::Display| e.to_string();
    let mxl = std::fs::read(&request.path).map_err(|e| fail(&e))?;

    let layout_width = request.width / request.zoom;
    let options = serde_json::json!({
        "scale": VEROVIO_SCALE,
        "pageWidth": (layout_width * 100.0 / VEROVIO_SCALE).round().max(600.0),
        "pageHeight": 60000,
        "adjustPageHeight": true,
        "header": "none",
        "footer": "none",
        "smuflTextFont": "none",
    });
    tk.set_options(&options.to_string()).map_err(|e| fail(&e))?;
    // The same ids on every engraving, so highlights survive a resize.
    tk.reset_xml_id_seed(1);
    tk.load_zip_data_buffer(&mxl).map_err(|e| fail(&e))?;

    // Device pixels per SVG pixel, and logical pixels per SVG pixel.
    let raster = request.zoom * request.pixels_per_point;
    let logical = request.zoom;

    let mut tiles = Vec::new();
    let mut notes = HashMap::new();
    let mut top = 0.0f32;
    let mut width = 0.0f32;
    for number in 1..=tk.page_count() {
        let svg = tk.render_to_svg(number).map_err(|e| fail(&e))?;
        let tree =
            usvg::Tree::from_str(&svg, &usvg::Options::default(), fonts).map_err(|e| fail(&e))?;
        let size = tree.size();
        rasterise_page(&tree, raster, logical, top, &mut tiles);
        collect_notes(&svg, &tree, raster, logical, top, &mut notes)?;
        width = width.max(size.width() * logical);
        top += size.height() * logical;
    }

    tk.render_to_midi().map_err(|e| fail(&e))?;
    let timemap = tk
        .render_to_timemap_with_options(r#"{"includeMeasures": true}"#)
        .map_err(|e| fail(&e))?;
    let timemap: Vec<serde_json::Value> = serde_json::from_str(&timemap).map_err(|e| fail(&e))?;

    let mei = tk.to_mei().map_err(|e| fail(&e))?;
    let mei = roxmltree::Document::parse(&mei).map_err(|e| fail(&e))?;
    let (tie_ends, grace_notes) = unplayed(&mei);

    let mut events = Vec::new();
    let mut bar_starts = Vec::new();
    let mut end_q = 0.0;
    let mut pitches = HashMap::new();
    for entry in &timemap {
        let q = entry["qstamp"].as_f64().unwrap_or(end_q);
        end_q = q;
        if entry.get("measureOn").is_some() {
            bar_starts.push(q);
        }
        let on: Vec<String> = entry["on"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_str().map(str::to_owned))
            .collect();
        for id in &on {
            if let Ok(Some(values)) = tk.midi_values_for_element(id)
                && let Ok(pitch) = u8::try_from(values.pitch)
            {
                pitches.insert(id.clone(), pitch);
            }
        }
        if !on.is_empty() {
            events.push((q, on));
        }
    }
    let steps = build_steps(&events, &pitches, &tie_ends, &grace_notes);
    if steps.is_empty() {
        return Err("there is nothing to play in this score".into());
    }

    Ok(Page {
        size: vec2(width, top),
        tiles,
        notes,
        steps,
        bar_starts,
        end_q,
    })
}

/// Ids of notes that are not struck on their own: tie continuations, and the
/// grace or cue notes that nobody is asked to play.
fn unplayed(mei: &roxmltree::Document) -> (HashSet<String>, HashSet<String>) {
    let id = |n: roxmltree::Node| {
        n.attribute(("http://www.w3.org/XML/1998/namespace", "id"))
            .map(str::to_owned)
    };
    let tie_ends = mei
        .descendants()
        .filter(|n| n.tag_name().name() == "tie")
        .filter_map(|n| Some(n.attribute("endid")?.trim_start_matches('#').to_owned()))
        .collect();
    let grace = mei
        .descendants()
        .filter(|n| n.tag_name().name() == "note")
        .filter(|n| {
            n.ancestors().any(|a| {
                a.attribute("grace").is_some()
                    || a.attribute("cue") == Some("true")
                    || a.tag_name().name() == "graceGrp"
            })
        })
        .filter_map(id)
        .collect();
    (tie_ends, grace)
}

fn rasterise_page(
    tree: &usvg::Tree,
    raster: f32,
    logical: f32,
    top: f32,
    tiles: &mut Vec<(Rect, ColorImage)>,
) {
    let width = (tree.size().width() * raster).ceil() as u32;
    let height = (tree.size().height() * raster).ceil() as u32;
    let points_per_pixel = logical / raster;
    for y in (0..height).step_by(TILE as usize) {
        let h = TILE.min(height - y);
        let Some(mut pixmap) = Pixmap::new(width, h) else {
            continue;
        };
        let transform = Transform::from_scale(raster, raster).post_translate(0.0, -(y as f32));
        resvg::render(tree, transform, &mut pixmap.as_mut());
        let rect = Rect::from_min_size(
            pos2(0.0, top + y as f32 * points_per_pixel),
            vec2(width as f32, h as f32) * points_per_pixel,
        );
        let image =
            ColorImage::from_rgba_premultiplied([width as usize, h as usize], pixmap.data());
        tiles.push((rect, image));
    }
}

fn collect_notes(
    svg: &str,
    tree: &usvg::Tree,
    raster: f32,
    logical: f32,
    top: f32,
    notes: &mut HashMap<String, Sprite>,
) -> Result<(), String> {
    // usvg forgets class names, so find the notes in the source SVG.
    let document = roxmltree::Document::parse(svg).map_err(|e| e.to_string())?;
    let class = |n: &roxmltree::Node, name: &str| {
        n.attribute("class")
            .is_some_and(|c| c.split(' ').any(|c| c == name))
    };
    for element in document.descendants().filter(|n| class(n, "note")) {
        let Some(id) = element.attribute("id") else {
            continue;
        };
        let Some(usvg::Node::Group(group)) = tree.node_by_id(id) else {
            continue;
        };
        let Some(bbox) = group.abs_layer_bounding_box() else {
            continue;
        };

        let system = element
            .ancestors()
            .find(|n| class(n, "system"))
            .and_then(|n| {
                tree.node_by_id(n.attribute("id")?)?
                    .abs_layer_bounding_box()
            })
            .unwrap_or(bbox);

        let size = |v: f32| (v * raster).ceil() as u32 + 1;
        let Some(mut pixmap) = Pixmap::new(size(bbox.width()), size(bbox.height())) else {
            continue;
        };
        // resvg applies only the node's own transform, then shifts its bounding
        // box to the origin. Slip the ancestors' transforms in between.
        let Some(to_parent) = group.transform().invert() else {
            continue;
        };
        let parents = group.abs_transform().pre_concat(to_parent);
        let transform = Transform::from_scale(raster, raster)
            .pre_translate(-bbox.x(), -bbox.y())
            .pre_concat(parents)
            .pre_translate(bbox.x(), bbox.y());
        let node = usvg::Node::Group(Box::new((**group).clone()));
        resvg::render_node(&node, transform, &mut pixmap.as_mut());

        let alpha: Vec<u8> = pixmap
            .pixels()
            .iter()
            .flat_map(|p| [p.alpha(); 4])
            .collect();
        let dimensions = [pixmap.width() as usize, pixmap.height() as usize];
        let min: Pos2 = pos2(bbox.x() * logical, top + bbox.y() * logical);
        notes.insert(
            base_id(id).to_owned(),
            Sprite {
                image: ColorImage::from_rgba_premultiplied(dimensions, &alpha),
                rect: Rect::from_min_size(
                    min,
                    vec2(dimensions[0] as f32, dimensions[1] as f32) * (logical / raster),
                ),
                system: (
                    top + system.top() * logical,
                    top + system.bottom() * logical,
                ),
            },
        );
    }
    Ok(())
}
