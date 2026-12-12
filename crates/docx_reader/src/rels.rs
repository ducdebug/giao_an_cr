use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::Event;

/// Một mục quan hệ trong `word/_rels/document.xml.rels`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelEntry {
    pub target: String,
    pub is_external: bool,
    pub rel_type: String,
}

/// Phân tích `word/_rels/document.xml.rels` → `HashMap<rId, RelEntry>`.
pub fn parse_rels(xml: &str) -> HashMap<String, RelEntry> {
    let mut map = HashMap::new();
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                if local_name(e.name().as_ref()) == b"Relationship" {
                    let mut id = None;
                    let mut target = None;
                    let mut rel_type = String::new();
                    let mut is_external = false;

                    for attr in e.attributes().flatten() {
                        let key = local_name(attr.key.as_ref());
                        let val = attr.unescape_value().unwrap_or_default().into_owned();
                        match key {
                            b"Id" => id = Some(val),
                            b"Target" => target = Some(val),
                            b"Type" => rel_type = val,
                            b"TargetMode" => {
                                is_external = val.eq_ignore_ascii_case("External");
                            }
                            _ => {}
                        }
                    }

                    if let (Some(id), Some(target)) = (id, target) {
                        map.insert(
                            id,
                            RelEntry {
                                target,
                                is_external,
                                rel_type,
                            },
                        );
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    map
}

pub(crate) fn local_name(full: &[u8]) -> &[u8] {
    match full.iter().rposition(|&b| b == b':') {
        Some(pos) => &full[pos + 1..],
        None => full,
    }
}
