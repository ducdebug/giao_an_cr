use std::collections::{BTreeMap, HashMap};

use ir::{ListDef, ListFormat, ListId, ListLevel};
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::rels::local_name;

/// Phân tích `word/numbering.xml` → `BTreeMap<numId gốc, ListDef>`.
pub fn parse_numbering(xml: &str, id_prefix: &str) -> HashMap<String, ListDef> {
    let mut abstract_nums: HashMap<String, BTreeMap<u8, ListLevel>> = HashMap::new();
    let mut num_to_abstract: HashMap<String, (String, BTreeMap<u8, u32>)> = HashMap::new();

    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();

    let mut cur_abstract_id: Option<String> = None;
    let mut cur_lvl_idx: Option<u8> = None;
    let mut cur_lvl: Option<ListLevel> = None;

    let mut cur_num_id: Option<String> = None;
    let mut cur_num_abstract: Option<String> = None;
    let mut cur_num_overrides: BTreeMap<u8, u32> = BTreeMap::new();
    let mut cur_override_ilvl: Option<u8> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner());
                match lname {
                    b"abstractNum" => {
                        cur_abstract_id = attr_val(e, b"abstractNumId");
                        if let Some(ref aid) = cur_abstract_id {
                            abstract_nums.entry(aid.clone()).or_default();
                        }
                    }
                    b"lvl" if cur_abstract_id.is_some() => {
                        cur_lvl_idx = attr_val(e, b"ilvl").and_then(|v| v.parse::<u8>().ok());
                        cur_lvl = Some(ListLevel {
                            format: ListFormat::Decimal,
                            bullet_char: None,
                            start: 1,
                        });
                    }
                    b"num" => {
                        cur_num_id = attr_val(e, b"numId");
                        cur_num_abstract = None;
                        cur_num_overrides.clear();
                    }
                    b"lvlOverride" if cur_num_id.is_some() => {
                        cur_override_ilvl = attr_val(e, b"ilvl").and_then(|v| v.parse::<u8>().ok());
                    }
                    _ => handle_numbering_leaf(
                        lname,
                        e,
                        cur_lvl.as_mut(),
                        &mut cur_num_abstract,
                        cur_override_ilvl,
                        &mut cur_num_overrides,
                    ),
                }
            }
            Ok(Event::Empty(ref e)) => {
                let lname = local_name(e.name().into_inner());
                handle_numbering_leaf(
                    lname,
                    e,
                    cur_lvl.as_mut(),
                    &mut cur_num_abstract,
                    cur_override_ilvl,
                    &mut cur_num_overrides,
                );
            }
            Ok(Event::End(ref e)) => {
                let lname = local_name(e.name().into_inner());
                match lname {
                    b"lvl" => {
                        if let (Some(aid), Some(idx), Some(lvl)) =
                            (&cur_abstract_id, cur_lvl_idx.take(), cur_lvl.take())
                            && let Some(levels) = abstract_nums.get_mut(aid)
                        {
                            levels.insert(idx, lvl);
                        }
                    }
                    b"abstractNum" => {
                        cur_abstract_id = None;
                    }
                    b"lvlOverride" => {
                        cur_override_ilvl = None;
                    }
                    b"num" => {
                        if let (Some(nid), Some(aid)) = (cur_num_id.take(), cur_num_abstract.take())
                        {
                            num_to_abstract
                                .insert(nid, (aid, std::mem::take(&mut cur_num_overrides)));
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    let mut result = HashMap::new();
    for (num_id, (abstract_id, overrides)) in num_to_abstract {
        if let Some(level_map) = abstract_nums.get(&abstract_id) {
            let max_lvl = level_map.keys().copied().max().unwrap_or(0).min(8);
            let mut levels = Vec::with_capacity((max_lvl as usize) + 1);
            for idx in 0..=max_lvl {
                let mut lvl = level_map.get(&idx).cloned().unwrap_or(ListLevel {
                    format: ListFormat::Decimal,
                    bullet_char: None,
                    start: 1,
                });
                if let Some(&start_override) = overrides.get(&idx) {
                    lvl.start = start_override;
                }
                levels.push(lvl);
            }
            let list_id: ListId = format!("{id_prefix}L{num_id}");
            result.insert(
                num_id,
                ListDef {
                    id: list_id,
                    levels,
                },
            );
        }
    }

    result
}

fn handle_numbering_leaf(
    lname: &[u8],
    e: &quick_xml::events::BytesStart<'_>,
    cur_lvl: Option<&mut ListLevel>,
    cur_num_abstract: &mut Option<String>,
    cur_override_ilvl: Option<u8>,
    cur_num_overrides: &mut BTreeMap<u8, u32>,
) {
    match lname {
        b"numFmt" => {
            if let (Some(lvl), Some(val)) = (cur_lvl, attr_val(e, b"val")) {
                lvl.format = map_num_fmt(&val);
                if lvl.format == ListFormat::Bullet && lvl.bullet_char.is_none() {
                    lvl.bullet_char = Some('•');
                }
            }
        }
        b"start" => {
            if let (Some(lvl), Some(val)) = (cur_lvl, attr_val(e, b"val"))
                && let Ok(n) = val.parse::<u32>()
            {
                lvl.start = n;
            }
        }
        b"lvlText" => {
            if let (Some(lvl), Some(val)) = (cur_lvl, attr_val(e, b"val"))
                && lvl.format == ListFormat::Bullet
            {
                lvl.bullet_char = val.chars().next().or(Some('•'));
            }
        }
        b"abstractNumId" => {
            if let Some(val) = attr_val(e, b"val") {
                *cur_num_abstract = Some(val);
            }
        }
        b"startOverride" => {
            if let (Some(ilvl), Some(val)) = (cur_override_ilvl, attr_val(e, b"val"))
                && let Ok(n) = val.parse::<u32>()
            {
                cur_num_overrides.insert(ilvl, n);
            }
        }
        _ => {}
    }
}

fn attr_val(e: &quick_xml::events::BytesStart<'_>, key_local: &[u8]) -> Option<String> {
    for attr in e.attributes().flatten() {
        if local_name(attr.key.as_ref()) == key_local {
            return Some(attr.unescape_value().unwrap_or_default().into_owned());
        }
    }
    None
}

fn map_num_fmt(val: &str) -> ListFormat {
    match val {
        "bullet" => ListFormat::Bullet,
        "lowerLetter" => ListFormat::LowerLetter,
        "upperLetter" => ListFormat::UpperLetter,
        "lowerRoman" => ListFormat::LowerRoman,
        "upperRoman" => ListFormat::UpperRoman,
        _ => ListFormat::Decimal,
    }
}
