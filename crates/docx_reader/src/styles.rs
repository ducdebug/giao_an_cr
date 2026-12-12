use std::collections::{HashMap, HashSet};

use ir::ParaRole;
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::rels::local_name;

#[derive(Debug, Clone, Default)]
pub struct StyleInfo {
    pub style_id: String,
    pub name: Option<String>,
    pub based_on: Option<String>,
    pub num_id: Option<String>,
    pub ilvl: Option<u8>,
    pub font_name: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct StyleMap {
    styles: HashMap<String, StyleInfo>,
}

impl StyleMap {
    pub fn parse(xml: &str) -> Self {
        let mut styles = HashMap::new();
        let mut reader = Reader::from_str(xml);
        let mut buf = Vec::new();

        let mut current: Option<StyleInfo> = None;
        let mut in_ppr = false;
        let mut in_numpr = false;
        let mut in_rpr = false;

        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(ref e)) => {
                    let lname = local_name(e.name().into_inner());
                    match lname {
                        b"style" => {
                            let mut style_id = String::new();
                            for attr in e.attributes().flatten() {
                                if local_name(attr.key.as_ref()) == b"styleId" {
                                    style_id =
                                        attr.unescape_value().unwrap_or_default().into_owned();
                                }
                            }
                            if !style_id.is_empty() {
                                current = Some(StyleInfo {
                                    style_id,
                                    ..StyleInfo::default()
                                });
                            }
                        }
                        b"pPr" if current.is_some() => in_ppr = true,
                        b"numPr" if in_ppr => in_numpr = true,
                        b"rPr" if current.is_some() => in_rpr = true,
                        _ => handle_style_leaf(lname, e, current.as_mut(), in_numpr, in_rpr),
                    }
                }
                Ok(Event::Empty(ref e)) => {
                    let lname = local_name(e.name().into_inner());
                    handle_style_leaf(lname, e, current.as_mut(), in_numpr, in_rpr);
                }
                Ok(Event::End(ref e)) => {
                    let lname = local_name(e.name().into_inner());
                    match lname {
                        b"style" => {
                            if let Some(st) = current.take() {
                                styles.insert(st.style_id.clone(), st);
                            }
                            in_ppr = false;
                            in_numpr = false;
                            in_rpr = false;
                        }
                        b"pPr" => {
                            in_ppr = false;
                            in_numpr = false;
                        }
                        b"numPr" => in_numpr = false,
                        b"rPr" => in_rpr = false,
                        _ => {}
                    }
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
            buf.clear();
        }

        Self { styles }
    }

    /// Giải quyết `ParaRole` cho một `style_id` (hỗ trợ chuỗi `basedOn` không vòng lặp).
    pub fn resolve_role(&self, style_id: &str) -> ParaRole {
        let mut visited = HashSet::new();
        let mut cur = Some(style_id);
        while let Some(id) = cur {
            if !visited.insert(id) {
                break;
            }
            if let Some(role) = match_role_name(id) {
                return role;
            }
            if let Some(info) = self.styles.get(id) {
                if let Some(name) = &info.name
                    && let Some(role) = match_role_name(name)
                {
                    return role;
                }
                cur = info.based_on.as_deref();
            } else {
                break;
            }
        }
        ParaRole::Normal
    }

    /// Giải quyết `(num_id, ilvl)` kế thừa từ style (nếu đoạn không khai báo trực tiếp).
    pub fn resolve_num_pr(&self, style_id: &str) -> Option<(String, u8)> {
        let mut visited = HashSet::new();
        let mut cur = Some(style_id);
        let mut found_num_id = None;
        let mut found_ilvl = None;

        while let Some(id) = cur {
            if !visited.insert(id) {
                break;
            }
            if let Some(info) = self.styles.get(id) {
                if found_num_id.is_none() {
                    found_num_id = info.num_id.clone();
                }
                if found_ilvl.is_none() {
                    found_ilvl = info.ilvl;
                }
                if found_num_id.is_some() {
                    return found_num_id.map(|nid| (nid, found_ilvl.unwrap_or(0)));
                }
                cur = info.based_on.as_deref();
            } else {
                break;
            }
        }
        None
    }

    /// Giải quyết tên font của style (để phát hiện font cũ `.Vn*` / `VNI-*`).
    pub fn resolve_font(&self, style_id: &str) -> Option<&str> {
        let mut visited = HashSet::new();
        let mut cur = Some(style_id);
        while let Some(id) = cur {
            if !visited.insert(id) {
                break;
            }
            if let Some(info) = self.styles.get(id) {
                if let Some(font) = &info.font_name {
                    return Some(font.as_str());
                }
                cur = info.based_on.as_deref();
            } else {
                break;
            }
        }
        None
    }
}

fn handle_style_leaf(
    lname: &[u8],
    e: &quick_xml::events::BytesStart<'_>,
    current: Option<&mut StyleInfo>,
    in_numpr: bool,
    in_rpr: bool,
) {
    let Some(st) = current else {
        return;
    };
    let get_val = || -> Option<String> {
        for attr in e.attributes().flatten() {
            if local_name(attr.key.as_ref()) == b"val" {
                return Some(attr.unescape_value().unwrap_or_default().into_owned());
            }
        }
        None
    };

    match lname {
        b"name" => st.name = get_val(),
        b"basedOn" => st.based_on = get_val(),
        b"numId" if in_numpr => st.num_id = get_val(),
        b"ilvl" if in_numpr => {
            if let Some(v) = get_val() {
                st.ilvl = v.parse::<u8>().ok();
            }
        }
        b"rFonts" if in_rpr => {
            for attr in e.attributes().flatten() {
                let k = local_name(attr.key.as_ref());
                if matches!(k, b"ascii" | b"hAnsi" | b"cs") {
                    let v = attr.unescape_value().unwrap_or_default().into_owned();
                    if !v.is_empty() {
                        st.font_name = Some(v);
                        break;
                    }
                }
            }
        }
        _ => {}
    }
}

fn match_role_name(raw: &str) -> Option<ParaRole> {
    let lower = raw.trim().to_ascii_lowercase();
    let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
    match compact.as_str() {
        "title" => Some(ParaRole::Title),
        "heading1" | "heading_1" | "h1" => Some(ParaRole::Heading1),
        "heading2" | "heading_2" | "h2" => Some(ParaRole::Heading2),
        "heading3" | "heading_3" | "h3" => Some(ParaRole::Heading3),
        _ => None,
    }
}
