use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use chrono::Utc;
use ir::{
    Align, Block, Cell, HighlightColor, ImageBlock, Inline, IrDocument, ListDef, ListFormat, Marks,
    ParaRole, Paragraph, Row, Table, VAlign, VMerge,
};
use quick_xml::Writer;
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};

use crate::error::DocxWriteError;
use crate::profile::WriteProfile;

/// Thông tin ảnh đã đăng ký để ghi vào ZIP (`word/media/imageN.ext` + `rId`).
#[derive(Debug, Clone)]
pub struct MediaEntry {
    pub asset_id: String,
    pub rid: String,
    pub zip_path: String,
    pub rel_target: String,
    pub ext: String,
    pub mime: String,
    pub bytes_path: String,
}

#[derive(Debug, Clone)]
pub struct LinkRel {
    pub rid: String,
    pub url: String,
}

pub struct PreparedResources {
    pub media_by_asset: BTreeMap<String, MediaEntry>,
    pub link_by_url: BTreeMap<String, LinkRel>,
    pub list_num_ids: BTreeMap<String, u32>,
    pub extra_extensions: BTreeMap<String, String>,
}

pub fn prepare_resources(doc: &IrDocument) -> PreparedResources {
    let mut media_by_asset = BTreeMap::new();
    let mut extra_extensions = BTreeMap::new();
    let mut next_rid: usize = 3; // rId1 = styles.xml, rId2 = numbering.xml
    let mut img_idx: usize = 0;

    for (asset_id, asset) in &doc.assets {
        img_idx += 1;
        let (ext, mime) = ext_and_mime_for_asset(&asset.mime, &asset.bytes_path);
        let rid = format!("rId{next_rid}");
        next_rid += 1;
        let rel_target = format!("media/image{img_idx}.{ext}");
        let zip_path = format!("word/{rel_target}");
        extra_extensions.insert(ext.to_string(), mime.to_string());
        media_by_asset.insert(
            asset_id.clone(),
            MediaEntry {
                asset_id: asset_id.clone(),
                rid,
                zip_path,
                rel_target,
                ext: ext.to_string(),
                mime: mime.to_string(),
                bytes_path: asset.bytes_path.clone(),
            },
        );
    }

    // Thu thập mọi URL hyperlink trong tài liệu
    let mut urls = BTreeSet::new();
    collect_urls(&doc.blocks, &mut urls);
    let mut link_by_url = BTreeMap::new();
    for url in urls {
        let rid = format!("rId{next_rid}");
        next_rid += 1;
        link_by_url.insert(url.clone(), LinkRel { rid, url });
    }

    // Ánh xạ ListId → numId số nguyên dương (1..=N)
    let mut list_num_ids = BTreeMap::new();
    for (idx, list_id) in doc.lists.keys().enumerate() {
        list_num_ids.insert(list_id.clone(), (idx + 1) as u32);
    }

    PreparedResources {
        media_by_asset,
        link_by_url,
        list_num_ids,
        extra_extensions,
    }
}

fn collect_urls(blocks: &[Block], out: &mut BTreeSet<String>) {
    for block in blocks {
        match block {
            Block::Paragraph(p) => collect_inline_urls(&p.inlines, out),
            Block::Table(t) => {
                for row in &t.rows {
                    for cell in &row.cells {
                        collect_urls(&cell.blocks, out);
                    }
                }
            }
            _ => {}
        }
    }
}

fn collect_inline_urls(inlines: &[Inline], out: &mut BTreeSet<String>) {
    for inline in inlines {
        if let Inline::Link { url, children } = inline {
            out.insert(url.clone());
            collect_inline_urls(children, out);
        }
    }
}

fn ext_and_mime_for_asset(mime: &str, bytes_path: &str) -> (&'static str, &'static str) {
    match mime {
        "image/png" => ("png", "image/png"),
        "image/jpeg" => ("jpg", "image/jpeg"),
        "image/gif" => ("gif", "image/gif"),
        "image/bmp" => ("bmp", "image/bmp"),
        "image/webp" => ("webp", "image/webp"),
        "image/x-emf" => ("emf", "image/x-emf"),
        "image/x-wmf" => ("wmf", "image/x-wmf"),
        "image/tiff" => ("tiff", "image/tiff"),
        "image/svg+xml" => ("svg", "image/svg+xml"),
        _ => {
            let lower = bytes_path.to_ascii_lowercase();
            if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
                ("jpg", "image/jpeg")
            } else if lower.ends_with(".gif") {
                ("gif", "image/gif")
            } else if lower.ends_with(".emf") {
                ("emf", "image/x-emf")
            } else if lower.ends_with(".wmf") {
                ("wmf", "image/x-wmf")
            } else {
                ("png", "image/png")
            }
        }
    }
}

pub fn build_content_types_xml(res: &PreparedResources) -> Result<Vec<u8>, DocxWriteError> {
    let mut w = Writer::new(Cursor::new(Vec::new()));
    write_xml_decl(&mut w)?;

    let mut types = BytesStart::new("Types");
    types.push_attribute((
        "xmlns",
        "http://schemas.openxmlformats.org/package/2006/content-types",
    ));
    w.write_event(Event::Start(types)).map_err(xml_err)?;

    write_empty_attrs(
        &mut w,
        "Default",
        &[
            ("Extension", "rels"),
            (
                "ContentType",
                "application/vnd.openxmlformats-package.relationships+xml",
            ),
        ],
    )?;
    write_empty_attrs(
        &mut w,
        "Default",
        &[("Extension", "xml"), ("ContentType", "application/xml")],
    )?;

    for (ext, mime) in &res.extra_extensions {
        write_empty_attrs(
            &mut w,
            "Default",
            &[("Extension", ext.as_str()), ("ContentType", mime.as_str())],
        )?;
    }

    write_empty_attrs(
        &mut w,
        "Override",
        &[
            ("PartName", "/word/document.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
            ),
        ],
    )?;
    write_empty_attrs(
        &mut w,
        "Override",
        &[
            ("PartName", "/word/styles.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml",
            ),
        ],
    )?;
    write_empty_attrs(
        &mut w,
        "Override",
        &[
            ("PartName", "/word/numbering.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml",
            ),
        ],
    )?;
    write_empty_attrs(
        &mut w,
        "Override",
        &[
            ("PartName", "/docProps/core.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-package.core-properties+xml",
            ),
        ],
    )?;

    w.write_event(Event::End(BytesEnd::new("Types")))
        .map_err(xml_err)?;
    Ok(w.into_inner().into_inner())
}

pub fn build_root_rels_xml() -> Result<Vec<u8>, DocxWriteError> {
    let mut w = Writer::new(Cursor::new(Vec::new()));
    write_xml_decl(&mut w)?;

    let mut rels = BytesStart::new("Relationships");
    rels.push_attribute((
        "xmlns",
        "http://schemas.openxmlformats.org/package/2006/relationships",
    ));
    w.write_event(Event::Start(rels)).map_err(xml_err)?;

    write_empty_attrs(
        &mut w,
        "Relationship",
        &[
            ("Id", "rId1"),
            (
                "Type",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument",
            ),
            ("Target", "word/document.xml"),
        ],
    )?;
    write_empty_attrs(
        &mut w,
        "Relationship",
        &[
            ("Id", "rId2"),
            (
                "Type",
                "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
            ),
            ("Target", "docProps/core.xml"),
        ],
    )?;

    w.write_event(Event::End(BytesEnd::new("Relationships")))
        .map_err(xml_err)?;
    Ok(w.into_inner().into_inner())
}

pub fn build_core_props_xml(profile: &WriteProfile) -> Result<Vec<u8>, DocxWriteError> {
    let mut w = Writer::new(Cursor::new(Vec::new()));
    write_xml_decl(&mut w)?;

    let mut root = BytesStart::new("cp:coreProperties");
    root.push_attribute((
        "xmlns:cp",
        "http://schemas.openxmlformats.org/package/2006/metadata/core-properties",
    ));
    root.push_attribute(("xmlns:dc", "http://purl.org/dc/elements/1.1/"));
    root.push_attribute(("xmlns:dcterms", "http://purl.org/dc/terms/"));
    root.push_attribute(("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance"));
    w.write_event(Event::Start(root)).map_err(xml_err)?;

    write_text_elem(&mut w, "dc:title", &profile.title)?;
    write_text_elem(&mut w, "dc:creator", &profile.author)?;

    let now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let mut created = BytesStart::new("dcterms:created");
    created.push_attribute(("xsi:type", "dcterms:W3CDTF"));
    w.write_event(Event::Start(created)).map_err(xml_err)?;
    w.write_event(Event::Text(BytesText::new(&now)))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("dcterms:created")))
        .map_err(xml_err)?;

    let mut modified = BytesStart::new("dcterms:modified");
    modified.push_attribute(("xsi:type", "dcterms:W3CDTF"));
    w.write_event(Event::Start(modified)).map_err(xml_err)?;
    w.write_event(Event::Text(BytesText::new(&now)))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("dcterms:modified")))
        .map_err(xml_err)?;

    w.write_event(Event::End(BytesEnd::new("cp:coreProperties")))
        .map_err(xml_err)?;
    Ok(w.into_inner().into_inner())
}

pub fn build_document_rels_xml(res: &PreparedResources) -> Result<Vec<u8>, DocxWriteError> {
    let mut w = Writer::new(Cursor::new(Vec::new()));
    write_xml_decl(&mut w)?;

    let mut rels = BytesStart::new("Relationships");
    rels.push_attribute((
        "xmlns",
        "http://schemas.openxmlformats.org/package/2006/relationships",
    ));
    w.write_event(Event::Start(rels)).map_err(xml_err)?;

    write_empty_attrs(
        &mut w,
        "Relationship",
        &[
            ("Id", "rId1"),
            (
                "Type",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles",
            ),
            ("Target", "styles.xml"),
        ],
    )?;
    write_empty_attrs(
        &mut w,
        "Relationship",
        &[
            ("Id", "rId2"),
            (
                "Type",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering",
            ),
            ("Target", "numbering.xml"),
        ],
    )?;

    for entry in res.media_by_asset.values() {
        write_empty_attrs(
            &mut w,
            "Relationship",
            &[
                ("Id", entry.rid.as_str()),
                (
                    "Type",
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
                ),
                ("Target", entry.rel_target.as_str()),
            ],
        )?;
    }

    for link in res.link_by_url.values() {
        write_empty_attrs(
            &mut w,
            "Relationship",
            &[
                ("Id", link.rid.as_str()),
                (
                    "Type",
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink",
                ),
                ("Target", link.url.as_str()),
                ("TargetMode", "External"),
            ],
        )?;
    }

    w.write_event(Event::End(BytesEnd::new("Relationships")))
        .map_err(xml_err)?;
    Ok(w.into_inner().into_inner())
}

pub fn build_styles_xml(profile: &WriteProfile) -> Result<Vec<u8>, DocxWriteError> {
    let mut w = Writer::new(Cursor::new(Vec::new()));
    write_xml_decl(&mut w)?;

    let mut root = BytesStart::new("w:styles");
    root.push_attribute((
        "xmlns:w",
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
    ));
    w.write_event(Event::Start(root)).map_err(xml_err)?;

    let body_sz = WriteProfile::pt_to_half_points(profile.body_font_size_pt).to_string();
    let title_sz = WriteProfile::pt_to_half_points(profile.body_font_size_pt + 2.0).to_string();
    let line_240 = ((profile.line_spacing * 240.0).round() as u32).to_string();
    let space_after = WriteProfile::pt_to_twips(profile.space_after_pt).to_string();

    // w:docDefaults
    w.write_event(Event::Start(BytesStart::new("w:docDefaults")))
        .map_err(xml_err)?;
    w.write_event(Event::Start(BytesStart::new("w:rPrDefault")))
        .map_err(xml_err)?;
    w.write_event(Event::Start(BytesStart::new("w:rPr")))
        .map_err(xml_err)?;
    write_empty_attrs(
        &mut w,
        "w:rFonts",
        &[
            ("w:ascii", profile.body_font.as_str()),
            ("w:hAnsi", profile.body_font.as_str()),
            ("w:cs", profile.body_font.as_str()),
        ],
    )?;
    write_empty_attrs(&mut w, "w:sz", &[("w:val", body_sz.as_str())])?;
    write_empty_attrs(&mut w, "w:szCs", &[("w:val", body_sz.as_str())])?;
    write_empty_attrs(&mut w, "w:lang", &[("w:val", "vi-VN")])?;
    w.write_event(Event::End(BytesEnd::new("w:rPr")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("w:rPrDefault")))
        .map_err(xml_err)?;

    w.write_event(Event::Start(BytesStart::new("w:pPrDefault")))
        .map_err(xml_err)?;
    w.write_event(Event::Start(BytesStart::new("w:pPr")))
        .map_err(xml_err)?;
    write_empty_attrs(
        &mut w,
        "w:spacing",
        &[
            ("w:before", "0"),
            ("w:after", space_after.as_str()),
            ("w:line", line_240.as_str()),
            ("w:lineRule", "auto"),
        ],
    )?;
    w.write_event(Event::End(BytesEnd::new("w:pPr")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("w:pPrDefault")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("w:docDefaults")))
        .map_err(xml_err)?;

    // Normal
    write_para_style(
        &mut w,
        "Normal",
        "Normal",
        true,
        None,
        &profile.body_font,
        &body_sz,
        false,
        false,
        None,
    )?;
    // Title (16pt bold center)
    write_para_style(
        &mut w,
        "Title",
        "Title",
        false,
        Some("Normal"),
        &profile.body_font,
        &title_sz,
        true,
        false,
        Some("center"),
    )?;
    // Heading1 (14pt bold)
    write_para_style(
        &mut w,
        "Heading1",
        "heading 1",
        false,
        Some("Normal"),
        &profile.body_font,
        &body_sz,
        true,
        false,
        None,
    )?;
    // Heading2 (14pt bold italic)
    write_para_style(
        &mut w,
        "Heading2",
        "heading 2",
        false,
        Some("Normal"),
        &profile.body_font,
        &body_sz,
        true,
        true,
        None,
    )?;
    // Heading3 (14pt italic)
    write_para_style(
        &mut w,
        "Heading3",
        "heading 3",
        false,
        Some("Normal"),
        &profile.body_font,
        &body_sz,
        false,
        true,
        None,
    )?;

    // TableNormal
    let mut tbl_st = BytesStart::new("w:style");
    tbl_st.push_attribute(("w:type", "table"));
    tbl_st.push_attribute(("w:default", "1"));
    tbl_st.push_attribute(("w:styleId", "TableNormal"));
    w.write_event(Event::Start(tbl_st)).map_err(xml_err)?;
    write_empty_attrs(&mut w, "w:name", &[("w:val", "Normal Table")])?;
    w.write_event(Event::End(BytesEnd::new("w:style")))
        .map_err(xml_err)?;

    w.write_event(Event::End(BytesEnd::new("w:styles")))
        .map_err(xml_err)?;
    Ok(w.into_inner().into_inner())
}

#[allow(clippy::too_many_arguments)]
fn write_para_style(
    w: &mut Writer<Cursor<Vec<u8>>>,
    style_id: &str,
    name: &str,
    is_default: bool,
    based_on: Option<&str>,
    font: &str,
    sz: &str,
    bold: bool,
    italic: bool,
    jc: Option<&str>,
) -> Result<(), DocxWriteError> {
    let mut st = BytesStart::new("w:style");
    st.push_attribute(("w:type", "paragraph"));
    if is_default {
        st.push_attribute(("w:default", "1"));
    }
    st.push_attribute(("w:styleId", style_id));
    w.write_event(Event::Start(st)).map_err(xml_err)?;
    write_empty_attrs(w, "w:name", &[("w:val", name)])?;
    if let Some(base) = based_on {
        write_empty_attrs(w, "w:basedOn", &[("w:val", base)])?;
    }
    if let Some(align) = jc {
        w.write_event(Event::Start(BytesStart::new("w:pPr")))
            .map_err(xml_err)?;
        write_empty_attrs(w, "w:jc", &[("w:val", align)])?;
        w.write_event(Event::End(BytesEnd::new("w:pPr")))
            .map_err(xml_err)?;
    }
    w.write_event(Event::Start(BytesStart::new("w:rPr")))
        .map_err(xml_err)?;
    write_empty_attrs(
        w,
        "w:rFonts",
        &[("w:ascii", font), ("w:hAnsi", font), ("w:cs", font)],
    )?;
    if bold {
        w.write_event(Event::Empty(BytesStart::new("w:b")))
            .map_err(xml_err)?;
    }
    if italic {
        w.write_event(Event::Empty(BytesStart::new("w:i")))
            .map_err(xml_err)?;
    }
    write_empty_attrs(w, "w:sz", &[("w:val", sz)])?;
    write_empty_attrs(w, "w:szCs", &[("w:val", sz)])?;
    w.write_event(Event::End(BytesEnd::new("w:rPr")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("w:style")))
        .map_err(xml_err)?;
    Ok(())
}

pub fn build_numbering_xml(
    lists: &BTreeMap<String, ListDef>,
    res: &PreparedResources,
) -> Result<Vec<u8>, DocxWriteError> {
    let mut w = Writer::new(Cursor::new(Vec::new()));
    write_xml_decl(&mut w)?;

    let mut root = BytesStart::new("w:numbering");
    root.push_attribute((
        "xmlns:w",
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
    ));
    w.write_event(Event::Start(root)).map_err(xml_err)?;

    for (list_id, def) in lists {
        let Some(&num_id) = res.list_num_ids.get(list_id) else {
            continue;
        };
        let num_str = num_id.to_string();
        let mut abs = BytesStart::new("w:abstractNum");
        abs.push_attribute(("w:abstractNumId", num_str.as_str()));
        w.write_event(Event::Start(abs)).map_err(xml_err)?;

        write_empty_attrs(&mut w, "w:multiLevelType", &[("w:val", "hybridMultilevel")])?;

        for (lvl_idx, lvl) in def.levels.iter().enumerate() {
            let ilvl_str = lvl_idx.to_string();
            let mut lvl_el = BytesStart::new("w:lvl");
            lvl_el.push_attribute(("w:ilvl", ilvl_str.as_str()));
            w.write_event(Event::Start(lvl_el)).map_err(xml_err)?;

            let start_str = lvl.start.to_string();
            write_empty_attrs(&mut w, "w:start", &[("w:val", start_str.as_str())])?;
            write_empty_attrs(&mut w, "w:numFmt", &[("w:val", list_fmt_ooxml(lvl.format))])?;

            let lvl_text = match lvl.format {
                ListFormat::Bullet => lvl.bullet_char.unwrap_or('•').to_string(),
                _ => format!("%{}.", lvl_idx + 1),
            };
            write_empty_attrs(&mut w, "w:lvlText", &[("w:val", lvl_text.as_str())])?;
            write_empty_attrs(&mut w, "w:lvlJc", &[("w:val", "left")])?;

            // Thụt đầu dòng 0.63 cm (~360 twip) mỗi cấp
            let left_twips = ((lvl_idx as u32) + 1) * 360 + 360;
            let left_str = left_twips.to_string();
            w.write_event(Event::Start(BytesStart::new("w:pPr")))
                .map_err(xml_err)?;
            write_empty_attrs(
                &mut w,
                "w:ind",
                &[("w:left", left_str.as_str()), ("w:hanging", "360")],
            )?;
            w.write_event(Event::End(BytesEnd::new("w:pPr")))
                .map_err(xml_err)?;

            w.write_event(Event::End(BytesEnd::new("w:lvl")))
                .map_err(xml_err)?;
        }

        w.write_event(Event::End(BytesEnd::new("w:abstractNum")))
            .map_err(xml_err)?;
    }

    for list_id in lists.keys() {
        let Some(&num_id) = res.list_num_ids.get(list_id) else {
            continue;
        };
        let num_str = num_id.to_string();
        let mut num_el = BytesStart::new("w:num");
        num_el.push_attribute(("w:numId", num_str.as_str()));
        w.write_event(Event::Start(num_el)).map_err(xml_err)?;
        write_empty_attrs(&mut w, "w:abstractNumId", &[("w:val", num_str.as_str())])?;
        w.write_event(Event::End(BytesEnd::new("w:num")))
            .map_err(xml_err)?;
    }

    w.write_event(Event::End(BytesEnd::new("w:numbering")))
        .map_err(xml_err)?;
    Ok(w.into_inner().into_inner())
}

pub fn build_document_xml(
    doc: &IrDocument,
    profile: &WriteProfile,
    res: &PreparedResources,
) -> Result<Vec<u8>, DocxWriteError> {
    let mut w = Writer::new(Cursor::new(Vec::new()));
    write_xml_decl(&mut w)?;

    let mut root = BytesStart::new("w:document");
    root.push_attribute((
        "xmlns:w",
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
    ));
    root.push_attribute((
        "xmlns:r",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    ));
    root.push_attribute((
        "xmlns:wp",
        "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
    ));
    root.push_attribute((
        "xmlns:a",
        "http://schemas.openxmlformats.org/drawingml/2006/main",
    ));
    root.push_attribute((
        "xmlns:pic",
        "http://schemas.openxmlformats.org/drawingml/2006/picture",
    ));
    root.push_attribute((
        "xmlns:m",
        "http://schemas.openxmlformats.org/officeDocument/2006/math",
    ));
    w.write_event(Event::Start(root)).map_err(xml_err)?;
    w.write_event(Event::Start(BytesStart::new("w:body")))
        .map_err(xml_err)?;

    let mut ctx = WriteCtx {
        doc,
        profile,
        res,
        next_doc_pr_id: 1,
    };

    for block in &doc.blocks {
        write_block(&mut w, block, &mut ctx, None)?;
    }

    // <w:sectPr> ở cuối w:body
    write_sect_pr(&mut w, profile)?;

    w.write_event(Event::End(BytesEnd::new("w:body")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("w:document")))
        .map_err(xml_err)?;
    Ok(w.into_inner().into_inner())
}

struct WriteCtx<'a> {
    doc: &'a IrDocument,
    profile: &'a WriteProfile,
    res: &'a PreparedResources,
    next_doc_pr_id: u32,
}

#[derive(Clone, Copy)]
struct TableCellContext {
    font_size_pt: f32,
    is_header: bool,
}

fn write_block(
    w: &mut Writer<Cursor<Vec<u8>>>,
    block: &Block,
    ctx: &mut WriteCtx<'_>,
    cell_ctx: Option<TableCellContext>,
) -> Result<(), DocxWriteError> {
    match block {
        Block::Paragraph(p) => write_paragraph(w, p, ctx, cell_ctx),
        Block::Table(t) => write_table(w, t, ctx),
        Block::Image(img) => write_image_block(w, img, ctx, cell_ctx),
        Block::Equation(eq) => write_equation_block(w, &eq.omml),
        Block::PageBreak { .. } => {
            w.write_event(Event::Start(BytesStart::new("w:p")))
                .map_err(xml_err)?;
            w.write_event(Event::Start(BytesStart::new("w:r")))
                .map_err(xml_err)?;
            write_empty_attrs(w, "w:br", &[("w:type", "page")])?;
            w.write_event(Event::End(BytesEnd::new("w:r")))
                .map_err(xml_err)?;
            w.write_event(Event::End(BytesEnd::new("w:p")))
                .map_err(xml_err)?;
            Ok(())
        }
        Block::Placeholder(ph) => {
            // Ghi Placeholder như đoạn văn có khung chú thích rõ ràng để không mất thông tin
            let para = Paragraph {
                id: ph.id.clone(),
                role: ParaRole::Normal,
                align: Align::Left,
                list: None,
                inlines: vec![Inline::Text {
                    text: ph.text_extract.clone(),
                    marks: Marks {
                        italic: true,
                        ..Marks::default()
                    },
                }],
                origin: None,
            };
            write_paragraph(w, &para, ctx, cell_ctx)
        }
    }
}

fn write_paragraph(
    w: &mut Writer<Cursor<Vec<u8>>>,
    p: &Paragraph,
    ctx: &mut WriteCtx<'_>,
    cell_ctx: Option<TableCellContext>,
) -> Result<(), DocxWriteError> {
    w.write_event(Event::Start(BytesStart::new("w:p")))
        .map_err(xml_err)?;

    // Thứ tự thẻ con chuẩn ECMA-376 trong w:pPr: pStyle → numPr → spacing → ind → jc
    w.write_event(Event::Start(BytesStart::new("w:pPr")))
        .map_err(xml_err)?;

    let style_name = match p.role {
        ParaRole::Normal => "Normal",
        ParaRole::Title => "Title",
        ParaRole::Heading1 => "Heading1",
        ParaRole::Heading2 => "Heading2",
        ParaRole::Heading3 => "Heading3",
    };
    write_empty_attrs(w, "w:pStyle", &[("w:val", style_name)])?;

    if let Some(list_ref) = &p.list
        && let Some(&num_id) = ctx.res.list_num_ids.get(&list_ref.list_id)
    {
        let ilvl_str = list_ref.level.to_string();
        let num_str = num_id.to_string();
        w.write_event(Event::Start(BytesStart::new("w:numPr")))
            .map_err(xml_err)?;
        write_empty_attrs(w, "w:ilvl", &[("w:val", ilvl_str.as_str())])?;
        write_empty_attrs(w, "w:numId", &[("w:val", num_str.as_str())])?;
        w.write_event(Event::End(BytesEnd::new("w:numPr")))
            .map_err(xml_err)?;
    }

    let after_pt = if cell_ctx.is_some() {
        ctx.profile.table_space_after_pt
    } else {
        ctx.profile.space_after_pt
    };
    let after_str = WriteProfile::pt_to_twips(after_pt).to_string();
    let line_str = ((ctx.profile.line_spacing * 240.0).round() as u32).to_string();
    write_empty_attrs(
        w,
        "w:spacing",
        &[
            ("w:before", "0"),
            ("w:after", after_str.as_str()),
            ("w:line", line_str.as_str()),
            ("w:lineRule", "auto"),
        ],
    )?;

    let jc = match p.align {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
        Align::Justify => "both",
    };
    write_empty_attrs(w, "w:jc", &[("w:val", jc)])?;

    w.write_event(Event::End(BytesEnd::new("w:pPr")))
        .map_err(xml_err)?;

    for inline in &p.inlines {
        write_inline(w, inline, ctx, cell_ctx)?;
    }

    w.write_event(Event::End(BytesEnd::new("w:p")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_inline(
    w: &mut Writer<Cursor<Vec<u8>>>,
    inline: &Inline,
    ctx: &mut WriteCtx<'_>,
    cell_ctx: Option<TableCellContext>,
) -> Result<(), DocxWriteError> {
    match inline {
        Inline::Text { text, marks } => {
            // Tách đoạn có ký tự IPA để gán font dự phòng IPA (FR-4-N-08)
            for (segment, is_ipa) in split_ipa_segments(text) {
                let font = if is_ipa {
                    ctx.profile.ipa_fallback_font.as_str()
                } else {
                    ctx.profile.body_font.as_str()
                };
                write_text_run(w, segment, marks, font, ctx.profile, cell_ctx)?;
            }
            Ok(())
        }
        Inline::LineBreak => {
            w.write_event(Event::Start(BytesStart::new("w:r")))
                .map_err(xml_err)?;
            w.write_event(Event::Empty(BytesStart::new("w:br")))
                .map_err(xml_err)?;
            w.write_event(Event::End(BytesEnd::new("w:r")))
                .map_err(xml_err)?;
            Ok(())
        }
        Inline::Tab => {
            w.write_event(Event::Start(BytesStart::new("w:r")))
                .map_err(xml_err)?;
            w.write_event(Event::Empty(BytesStart::new("w:tab")))
                .map_err(xml_err)?;
            w.write_event(Event::End(BytesEnd::new("w:r")))
                .map_err(xml_err)?;
            Ok(())
        }
        Inline::InlineImage {
            asset_id,
            width_emu,
            height_emu,
            alt,
        } => {
            if let Some(media) = ctx.res.media_by_asset.get(asset_id).cloned() {
                let doc_pr_id = ctx.next_doc_pr_id;
                ctx.next_doc_pr_id += 1;
                w.write_event(Event::Start(BytesStart::new("w:r")))
                    .map_err(xml_err)?;
                write_inline_drawing(
                    w,
                    &media.rid,
                    doc_pr_id,
                    *width_emu,
                    *height_emu,
                    alt.as_deref(),
                )?;
                w.write_event(Event::End(BytesEnd::new("w:r")))
                    .map_err(xml_err)?;
            }
            Ok(())
        }
        Inline::InlineEquation { eq_id } => {
            if let Some(eq_data) = ctx.doc.equations.get(eq_id) {
                write_raw_xml(w, &eq_data.omml)?;
            }
            Ok(())
        }
        Inline::Link { url, children } => {
            if let Some(link_rel) = ctx.res.link_by_url.get(url).cloned() {
                let mut hl = BytesStart::new("w:hyperlink");
                hl.push_attribute(("r:id", link_rel.rid.as_str()));
                w.write_event(Event::Start(hl)).map_err(xml_err)?;
                for child in children {
                    write_inline(w, child, ctx, cell_ctx)?;
                }
                w.write_event(Event::End(BytesEnd::new("w:hyperlink")))
                    .map_err(xml_err)?;
            } else {
                for child in children {
                    write_inline(w, child, ctx, cell_ctx)?;
                }
            }
            Ok(())
        }
        Inline::Symbol { font, char_code } => {
            w.write_event(Event::Start(BytesStart::new("w:r")))
                .map_err(xml_err)?;
            let hex_code = format!("{char_code:04X}");
            write_empty_attrs(
                w,
                "w:sym",
                &[("w:font", font.as_str()), ("w:char", hex_code.as_str())],
            )?;
            w.write_event(Event::End(BytesEnd::new("w:r")))
                .map_err(xml_err)?;
            Ok(())
        }
    }
}

fn write_text_run(
    w: &mut Writer<Cursor<Vec<u8>>>,
    text: &str,
    marks: &Marks,
    font: &str,
    profile: &WriteProfile,
    cell_ctx: Option<TableCellContext>,
) -> Result<(), DocxWriteError> {
    w.write_event(Event::Start(BytesStart::new("w:r")))
        .map_err(xml_err)?;

    // Thứ tự thẻ con chuẩn ECMA-376 trong w:rPr:
    // rFonts → b → i → strike → sz → szCs → highlight → u → vertAlign
    w.write_event(Event::Start(BytesStart::new("w:rPr")))
        .map_err(xml_err)?;

    write_empty_attrs(
        w,
        "w:rFonts",
        &[("w:ascii", font), ("w:hAnsi", font), ("w:cs", font)],
    )?;

    let effective_bold = marks.bold || cell_ctx.is_some_and(|c| c.is_header);
    if effective_bold {
        w.write_event(Event::Empty(BytesStart::new("w:b")))
            .map_err(xml_err)?;
    }
    if marks.italic {
        w.write_event(Event::Empty(BytesStart::new("w:i")))
            .map_err(xml_err)?;
    }
    if marks.strike {
        w.write_event(Event::Empty(BytesStart::new("w:strike")))
            .map_err(xml_err)?;
    }

    let font_pt = cell_ctx
        .map(|c| c.font_size_pt)
        .unwrap_or(profile.body_font_size_pt);
    let sz_str = WriteProfile::pt_to_half_points(font_pt).to_string();
    write_empty_attrs(w, "w:sz", &[("w:val", sz_str.as_str())])?;
    write_empty_attrs(w, "w:szCs", &[("w:val", sz_str.as_str())])?;

    if let Some(hl) = marks.highlight {
        write_empty_attrs(w, "w:highlight", &[("w:val", highlight_ooxml(hl))])?;
    }
    if marks.underline {
        write_empty_attrs(w, "w:u", &[("w:val", "single")])?;
    }
    if marks.superscript {
        write_empty_attrs(w, "w:vertAlign", &[("w:val", "superscript")])?;
    } else if marks.subscript {
        write_empty_attrs(w, "w:vertAlign", &[("w:val", "subscript")])?;
    }

    w.write_event(Event::End(BytesEnd::new("w:rPr")))
        .map_err(xml_err)?;

    let mut t_start = BytesStart::new("w:t");
    if text.starts_with(char::is_whitespace) || text.ends_with(char::is_whitespace) {
        t_start.push_attribute(("xml:space", "preserve"));
    }
    w.write_event(Event::Start(t_start)).map_err(xml_err)?;
    w.write_event(Event::Text(BytesText::new(text)))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("w:t")))
        .map_err(xml_err)?;

    w.write_event(Event::End(BytesEnd::new("w:r")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_image_block(
    w: &mut Writer<Cursor<Vec<u8>>>,
    img: &ImageBlock,
    ctx: &mut WriteCtx<'_>,
    cell_ctx: Option<TableCellContext>,
) -> Result<(), DocxWriteError> {
    let Some(media) = ctx.res.media_by_asset.get(&img.asset_id).cloned() else {
        return Ok(());
    };
    let doc_pr_id = ctx.next_doc_pr_id;
    ctx.next_doc_pr_id += 1;

    w.write_event(Event::Start(BytesStart::new("w:p")))
        .map_err(xml_err)?;
    w.write_event(Event::Start(BytesStart::new("w:pPr")))
        .map_err(xml_err)?;
    let after_pt = if cell_ctx.is_some() {
        ctx.profile.table_space_after_pt
    } else {
        ctx.profile.space_after_pt
    };
    let after_str = WriteProfile::pt_to_twips(after_pt).to_string();
    write_empty_attrs(
        w,
        "w:spacing",
        &[("w:before", "0"), ("w:after", after_str.as_str())],
    )?;
    // Hình đứng riêng căn giữa theo SRS Mục 4.5
    write_empty_attrs(w, "w:jc", &[("w:val", "center")])?;
    w.write_event(Event::End(BytesEnd::new("w:pPr")))
        .map_err(xml_err)?;

    w.write_event(Event::Start(BytesStart::new("w:r")))
        .map_err(xml_err)?;
    write_inline_drawing(
        w,
        &media.rid,
        doc_pr_id,
        img.width_emu,
        img.height_emu,
        img.alt.as_deref(),
    )?;
    w.write_event(Event::End(BytesEnd::new("w:r")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("w:p")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_inline_drawing(
    w: &mut Writer<Cursor<Vec<u8>>>,
    rid: &str,
    doc_pr_id: u32,
    width_emu: u64,
    height_emu: u64,
    alt: Option<&str>,
) -> Result<(), DocxWriteError> {
    let cx = width_emu.max(9_525).to_string();
    let cy = height_emu.max(9_525).to_string();
    let id_str = doc_pr_id.to_string();
    let name = format!("Picture {doc_pr_id}");
    let descr = alt.unwrap_or(&name);

    w.write_event(Event::Start(BytesStart::new("w:drawing")))
        .map_err(xml_err)?;

    let mut inline = BytesStart::new("wp:inline");
    inline.push_attribute(("distT", "0"));
    inline.push_attribute(("distB", "0"));
    inline.push_attribute(("distL", "0"));
    inline.push_attribute(("distR", "0"));
    w.write_event(Event::Start(inline)).map_err(xml_err)?;

    write_empty_attrs(w, "wp:extent", &[("cx", cx.as_str()), ("cy", cy.as_str())])?;
    write_empty_attrs(
        w,
        "wp:effectExtent",
        &[("l", "0"), ("t", "0"), ("r", "0"), ("b", "0")],
    )?;
    write_empty_attrs(
        w,
        "wp:docPr",
        &[
            ("id", id_str.as_str()),
            ("name", name.as_str()),
            ("descr", descr),
        ],
    )?;

    w.write_event(Event::Start(BytesStart::new("wp:cNvGraphicFramePr")))
        .map_err(xml_err)?;
    write_empty_attrs(w, "a:graphicFrameLocks", &[("noChangeAspect", "1")])?;
    w.write_event(Event::End(BytesEnd::new("wp:cNvGraphicFramePr")))
        .map_err(xml_err)?;

    w.write_event(Event::Start(BytesStart::new("a:graphic")))
        .map_err(xml_err)?;
    let mut gd = BytesStart::new("a:graphicData");
    gd.push_attribute((
        "uri",
        "http://schemas.openxmlformats.org/drawingml/2006/picture",
    ));
    w.write_event(Event::Start(gd)).map_err(xml_err)?;

    w.write_event(Event::Start(BytesStart::new("pic:pic")))
        .map_err(xml_err)?;
    w.write_event(Event::Start(BytesStart::new("pic:nvPicPr")))
        .map_err(xml_err)?;
    write_empty_attrs(
        w,
        "pic:cNvPr",
        &[("id", id_str.as_str()), ("name", name.as_str())],
    )?;
    w.write_event(Event::Empty(BytesStart::new("pic:cNvPicPr")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("pic:nvPicPr")))
        .map_err(xml_err)?;

    w.write_event(Event::Start(BytesStart::new("pic:blipFill")))
        .map_err(xml_err)?;
    write_empty_attrs(w, "a:blip", &[("r:embed", rid)])?;
    w.write_event(Event::Start(BytesStart::new("a:stretch")))
        .map_err(xml_err)?;
    w.write_event(Event::Empty(BytesStart::new("a:fillRect")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("a:stretch")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("pic:blipFill")))
        .map_err(xml_err)?;

    w.write_event(Event::Start(BytesStart::new("pic:spPr")))
        .map_err(xml_err)?;
    w.write_event(Event::Start(BytesStart::new("a:xfrm")))
        .map_err(xml_err)?;
    write_empty_attrs(w, "a:off", &[("x", "0"), ("y", "0")])?;
    write_empty_attrs(w, "a:ext", &[("cx", cx.as_str()), ("cy", cy.as_str())])?;
    w.write_event(Event::End(BytesEnd::new("a:xfrm")))
        .map_err(xml_err)?;
    let mut prst = BytesStart::new("a:prstGeom");
    prst.push_attribute(("prst", "rect"));
    w.write_event(Event::Start(prst)).map_err(xml_err)?;
    w.write_event(Event::Empty(BytesStart::new("a:avLst")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("a:prstGeom")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("pic:spPr")))
        .map_err(xml_err)?;

    w.write_event(Event::End(BytesEnd::new("pic:pic")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("a:graphicData")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("a:graphic")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("wp:inline")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("w:drawing")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_equation_block(w: &mut Writer<Cursor<Vec<u8>>>, omml: &str) -> Result<(), DocxWriteError> {
    w.write_event(Event::Start(BytesStart::new("w:p")))
        .map_err(xml_err)?;
    write_raw_xml(w, omml)?;
    w.write_event(Event::End(BytesEnd::new("w:p")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_table(
    w: &mut Writer<Cursor<Vec<u8>>>,
    table: &Table,
    ctx: &mut WriteCtx<'_>,
) -> Result<(), DocxWriteError> {
    w.write_event(Event::Start(BytesStart::new("w:tbl")))
        .map_err(xml_err)?;

    // w:tblPr (rộng 100% = 5000 pct, viền đơn 0.5pt, bố cục fixed, lề ô 0.1 cm)
    w.write_event(Event::Start(BytesStart::new("w:tblPr")))
        .map_err(xml_err)?;
    write_empty_attrs(w, "w:tblW", &[("w:w", "5000"), ("w:type", "pct")])?;

    w.write_event(Event::Start(BytesStart::new("w:tblBorders")))
        .map_err(xml_err)?;
    for side in [
        "w:top",
        "w:left",
        "w:bottom",
        "w:right",
        "w:insideH",
        "w:insideV",
    ] {
        write_empty_attrs(
            w,
            side,
            &[
                ("w:val", "single"),
                ("w:sz", "4"),
                ("w:space", "0"),
                ("w:color", "000000"),
            ],
        )?;
    }
    w.write_event(Event::End(BytesEnd::new("w:tblBorders")))
        .map_err(xml_err)?;

    write_empty_attrs(w, "w:tblLayout", &[("w:type", "fixed")])?;

    w.write_event(Event::Start(BytesStart::new("w:tblCellMar")))
        .map_err(xml_err)?;
    for side in ["w:top", "w:left", "w:bottom", "w:right"] {
        write_empty_attrs(w, side, &[("w:w", "57"), ("w:type", "dxa")])?;
    }
    w.write_event(Event::End(BytesEnd::new("w:tblCellMar")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("w:tblPr")))
        .map_err(xml_err)?;

    // w:tblGrid: quy độ rộng cột theo tỉ lệ về content_width_twips
    let content_twips = ctx.profile.content_width_twips();
    let grid_sum: u64 = table
        .grid_cols
        .iter()
        .map(|&c| u64::from(c.max(1)))
        .sum::<u64>()
        .max(1);
    let col_twips: Vec<u32> = table
        .grid_cols
        .iter()
        .map(|&c| ((u64::from(c.max(1)) * u64::from(content_twips)) / grid_sum).max(120) as u32)
        .collect();
    let col_pcts: Vec<u32> = table
        .grid_cols
        .iter()
        .map(|&c| ((u64::from(c.max(1)) * 5000) / grid_sum).max(1) as u32)
        .collect();

    w.write_event(Event::Start(BytesStart::new("w:tblGrid")))
        .map_err(xml_err)?;
    for &tw in &col_twips {
        let tw_str = tw.to_string();
        write_empty_attrs(w, "w:gridCol", &[("w:w", tw_str.as_str())])?;
    }
    w.write_event(Event::End(BytesEnd::new("w:tblGrid")))
        .map_err(xml_err)?;

    // EX-18: Bảng > 8 cột → giảm cỡ chữ trong bảng tối đa 2 pt
    let cell_font_pt = if table.grid_cols.len() > 8 {
        (ctx.profile.table_font_size_pt - 2.0).max(9.0)
    } else {
        ctx.profile.table_font_size_pt
    };

    for (row_idx, row) in table.rows.iter().enumerate() {
        let is_header = (row_idx as u32) < table.header_rows;
        write_row(w, row, &col_pcts, is_header, cell_font_pt, ctx)?;
    }

    w.write_event(Event::End(BytesEnd::new("w:tbl")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_row(
    w: &mut Writer<Cursor<Vec<u8>>>,
    row: &Row,
    col_pcts: &[u32],
    is_header: bool,
    cell_font_pt: f32,
    ctx: &mut WriteCtx<'_>,
) -> Result<(), DocxWriteError> {
    w.write_event(Event::Start(BytesStart::new("w:tr")))
        .map_err(xml_err)?;

    if row.cant_split || is_header {
        w.write_event(Event::Start(BytesStart::new("w:trPr")))
            .map_err(xml_err)?;
        if row.cant_split {
            w.write_event(Event::Empty(BytesStart::new("w:cantSplit")))
                .map_err(xml_err)?;
        }
        if is_header {
            w.write_event(Event::Empty(BytesStart::new("w:tblHeader")))
                .map_err(xml_err)?;
        }
        w.write_event(Event::End(BytesEnd::new("w:trPr")))
            .map_err(xml_err)?;
    }

    let mut col_idx = 0usize;
    for cell in &row.cells {
        let span = cell.grid_span.max(1) as usize;
        let end = (col_idx + span).min(col_pcts.len());
        let width_pct: u32 = col_pcts[col_idx.min(end)..end].iter().sum::<u32>().max(1);
        write_cell(
            w,
            cell,
            width_pct,
            TableCellContext {
                font_size_pt: cell_font_pt,
                is_header,
            },
            ctx,
        )?;
        col_idx += span;
    }

    w.write_event(Event::End(BytesEnd::new("w:tr")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_cell(
    w: &mut Writer<Cursor<Vec<u8>>>,
    cell: &Cell,
    width_pct: u32,
    cell_ctx: TableCellContext,
    ctx: &mut WriteCtx<'_>,
) -> Result<(), DocxWriteError> {
    w.write_event(Event::Start(BytesStart::new("w:tc")))
        .map_err(xml_err)?;

    // Thứ tự thẻ con chuẩn ECMA-376 trong w:tcPr: tcW → gridSpan → vMerge → shd → vAlign
    w.write_event(Event::Start(BytesStart::new("w:tcPr")))
        .map_err(xml_err)?;
    let pct_str = width_pct.to_string();
    write_empty_attrs(w, "w:tcW", &[("w:w", pct_str.as_str()), ("w:type", "pct")])?;

    if cell.grid_span > 1 {
        let span_str = cell.grid_span.to_string();
        write_empty_attrs(w, "w:gridSpan", &[("w:val", span_str.as_str())])?;
    }

    match cell.v_merge {
        VMerge::None => {}
        VMerge::Restart => {
            write_empty_attrs(w, "w:vMerge", &[("w:val", "restart")])?;
        }
        VMerge::Continue => {
            w.write_event(Event::Empty(BytesStart::new("w:vMerge")))
                .map_err(xml_err)?;
        }
    }

    if let Some(rgb) = cell.shading {
        let fill = format!("{:02X}{:02X}{:02X}", rgb.r, rgb.g, rgb.b);
        write_empty_attrs(
            w,
            "w:shd",
            &[
                ("w:val", "clear"),
                ("w:color", "auto"),
                ("w:fill", fill.as_str()),
            ],
        )?;
    }

    let valign = match cell.v_align {
        VAlign::Top => "top",
        VAlign::Center => "center",
        VAlign::Bottom => "bottom",
    };
    write_empty_attrs(w, "w:vAlign", &[("w:val", valign)])?;
    w.write_event(Event::End(BytesEnd::new("w:tcPr")))
        .map_err(xml_err)?;

    for block in &cell.blocks {
        write_block(w, block, ctx, Some(cell_ctx))?;
    }

    // Luật bắt buộc OOXML: mọi <w:tc> phải kết thúc bằng một <w:p> (kể cả khi cuối ô là bảng lồng!)
    let ends_with_paragraph = matches!(
        cell.blocks.last(),
        Some(
            Block::Paragraph(_)
                | Block::Image(_)
                | Block::Equation(_)
                | Block::PageBreak { .. }
                | Block::Placeholder(_)
        )
    );
    if !ends_with_paragraph {
        w.write_event(Event::Empty(BytesStart::new("w:p")))
            .map_err(xml_err)?;
    }

    w.write_event(Event::End(BytesEnd::new("w:tc")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_sect_pr(
    w: &mut Writer<Cursor<Vec<u8>>>,
    profile: &WriteProfile,
) -> Result<(), DocxWriteError> {
    let pg_w = WriteProfile::cm_to_twips(profile.page_width_cm).to_string();
    let pg_h = WriteProfile::cm_to_twips(profile.page_height_cm).to_string();
    let m_top = WriteProfile::cm_to_twips(profile.margin_top_cm).to_string();
    let m_bottom = WriteProfile::cm_to_twips(profile.margin_bottom_cm).to_string();
    let m_left = WriteProfile::cm_to_twips(profile.margin_left_cm).to_string();
    let m_right = WriteProfile::cm_to_twips(profile.margin_right_cm).to_string();

    w.write_event(Event::Start(BytesStart::new("w:sectPr")))
        .map_err(xml_err)?;
    write_empty_attrs(
        w,
        "w:pgSz",
        &[("w:w", pg_w.as_str()), ("w:h", pg_h.as_str())],
    )?;
    write_empty_attrs(
        w,
        "w:pgMar",
        &[
            ("w:top", m_top.as_str()),
            ("w:right", m_right.as_str()),
            ("w:bottom", m_bottom.as_str()),
            ("w:left", m_left.as_str()),
            ("w:header", "720"),
            ("w:footer", "720"),
            ("w:gutter", "0"),
        ],
    )?;
    w.write_event(Event::End(BytesEnd::new("w:sectPr")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_xml_decl(w: &mut Writer<Cursor<Vec<u8>>>) -> Result<(), DocxWriteError> {
    w.write_event(Event::Decl(BytesDecl::new(
        "1.0",
        Some("UTF-8"),
        Some("yes"),
    )))
    .map_err(xml_err)
}

fn write_empty_attrs(
    w: &mut Writer<Cursor<Vec<u8>>>,
    name: &str,
    attrs: &[(&str, &str)],
) -> Result<(), DocxWriteError> {
    let mut el = BytesStart::new(name);
    for &(k, v) in attrs {
        el.push_attribute((k, v));
    }
    w.write_event(Event::Empty(el)).map_err(xml_err)
}

fn write_text_elem(
    w: &mut Writer<Cursor<Vec<u8>>>,
    name: &str,
    text: &str,
) -> Result<(), DocxWriteError> {
    w.write_event(Event::Start(BytesStart::new(name)))
        .map_err(xml_err)?;
    w.write_event(Event::Text(BytesText::new(text)))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new(name)))
        .map_err(xml_err)
}

fn write_raw_xml(w: &mut Writer<Cursor<Vec<u8>>>, raw: &str) -> Result<(), DocxWriteError> {
    use std::io::Write;
    w.get_mut()
        .write_all(raw.as_bytes())
        .map_err(|e| DocxWriteError::Xml(e.to_string()))
}

fn xml_err(e: impl std::fmt::Display) -> DocxWriteError {
    DocxWriteError::Xml(e.to_string())
}

fn list_fmt_ooxml(fmt: ListFormat) -> &'static str {
    match fmt {
        ListFormat::Decimal => "decimal",
        ListFormat::LowerLetter => "lowerLetter",
        ListFormat::UpperLetter => "upperLetter",
        ListFormat::LowerRoman => "lowerRoman",
        ListFormat::UpperRoman => "upperRoman",
        ListFormat::Bullet => "bullet",
    }
}

fn highlight_ooxml(hl: HighlightColor) -> &'static str {
    match hl {
        HighlightColor::Yellow => "yellow",
        HighlightColor::Green => "green",
        HighlightColor::Cyan => "cyan",
        HighlightColor::Magenta => "magenta",
        HighlightColor::Blue => "blue",
        HighlightColor::Red => "red",
        HighlightColor::DarkBlue => "darkBlue",
        HighlightColor::DarkCyan => "darkCyan",
        HighlightColor::DarkGreen => "darkGreen",
        HighlightColor::DarkMagenta => "darkMagenta",
        HighlightColor::DarkRed => "darkRed",
        HighlightColor::DarkYellow => "darkYellow",
        HighlightColor::DarkGray => "darkGray",
        HighlightColor::LightGray => "lightGray",
        HighlightColor::Black => "black",
    }
}

/// Kiểm tra ký tự thuộc bảng phiên âm IPA cần font dự phòng (FR-4-N-08).
fn is_ipa_char(c: char) -> bool {
    let cp = c as u32;
    matches!(
        cp,
        0x0250..=0x02AF // IPA Extensions
        | 0x02B0..=0x02FF // Spacing Modifier Letters (ˈ, ˌ, ː, ʰ...)
        | 0x1D00..=0x1DBF // Phonetic Extensions
        | 0x00E6 // æ
        | 0x00F0 // ð
        | 0x014B // ŋ
        | 0x03B8 // θ
    )
}

fn split_ipa_segments(text: &str) -> Vec<(&str, bool)> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut segments = Vec::new();
    let mut start = 0usize;
    let mut cur_ipa = text.chars().next().is_some_and(is_ipa_char);

    for (idx, ch) in text.char_indices() {
        let ipa = is_ipa_char(ch);
        if ipa != cur_ipa {
            segments.push((&text[start..idx], cur_ipa));
            start = idx;
            cur_ipa = ipa;
        }
    }
    if start < text.len() {
        segments.push((&text[start..], cur_ipa));
    }
    segments
}
