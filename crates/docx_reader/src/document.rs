use std::collections::{BTreeMap, HashMap};

use ir::{
    Align, Asset, Block, Cell, EquationBlock, EquationData, HighlightColor, ImageBlock, Inline,
    IrDocument, ListDef, ListRef, Marks, OriginHint, ParaRole, Paragraph, PlaceholderBlock,
    RgbColor, Row, Table, VAlign, VMerge, sanitize_text_inv08,
};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::error::{DocxReadError, ReadWarning};
use crate::rels::{RelEntry, local_name};
use crate::styles::StyleMap;

const DEFAULT_IMG_WIDTH_EMU: u64 = 2_743_200; // ~3 inches
const DEFAULT_IMG_HEIGHT_EMU: u64 = 1_828_800; // ~2 inches
const PX_TO_EMU: u64 = 9_525; // 96 DPI: 914400 / 96

pub struct DocParseContext<'a> {
    pub id_prefix: &'a str,
    pub rels: &'a HashMap<String, RelEntry>,
    pub styles: &'a StyleMap,
    pub numbering: &'a HashMap<String, ListDef>,
    pub media_by_rel_target: &'a HashMap<String, Asset>,
    pub used_assets: BTreeMap<String, Asset>,
    pub used_lists: BTreeMap<String, ListDef>,
    pub equations: BTreeMap<String, EquationData>,
    pub warnings: Vec<ReadWarning>,
    next_block_seq: usize,
    next_table_seq: usize,
    next_eq_seq: usize,
}

impl<'a> DocParseContext<'a> {
    pub fn new(
        id_prefix: &'a str,
        rels: &'a HashMap<String, RelEntry>,
        styles: &'a StyleMap,
        numbering: &'a HashMap<String, ListDef>,
        media_by_rel_target: &'a HashMap<String, Asset>,
    ) -> Self {
        Self {
            id_prefix,
            rels,
            styles,
            numbering,
            media_by_rel_target,
            used_assets: BTreeMap::new(),
            used_lists: BTreeMap::new(),
            equations: BTreeMap::new(),
            warnings: Vec::new(),
            next_block_seq: 0,
            next_table_seq: 0,
            next_eq_seq: 0,
        }
    }

    fn alloc_block_id(&mut self) -> String {
        self.next_block_seq += 1;
        format!("{}B{:04}", self.id_prefix, self.next_block_seq)
    }

    fn alloc_table_id(&mut self) -> String {
        self.next_table_seq += 1;
        format!("{}T{:04}", self.id_prefix, self.next_table_seq)
    }

    fn alloc_eq_id(&mut self) -> String {
        self.next_eq_seq += 1;
        format!("{}EQ{:04}", self.id_prefix, self.next_eq_seq)
    }

    fn resolve_image_by_rid(&mut self, rid: &str) -> Option<Asset> {
        let rel = self.rels.get(rid)?;
        if rel.is_external {
            return None;
        }
        let target_norm = normalize_rel_target(&rel.target);
        let asset = self.media_by_rel_target.get(&target_norm)?.clone();
        self.used_assets.insert(asset.id.clone(), asset.clone());
        Some(asset)
    }

    fn register_list(&mut self, num_id: &str, ilvl: u8) -> Option<ListRef> {
        let def = self.numbering.get(num_id)?;
        if def.levels.is_empty() {
            return None;
        }
        let clamped_level = ilvl.min((def.levels.len() - 1) as u8);
        self.used_lists.insert(def.id.clone(), def.clone());
        Some(ListRef {
            list_id: def.id.clone(),
            level: clamped_level,
        })
    }

    fn make_empty_paragraph(&mut self) -> Block {
        Block::Paragraph(Paragraph {
            id: self.alloc_block_id(),
            role: ParaRole::Normal,
            align: Align::Left,
            list: None,
            inlines: Vec::new(),
            origin: None,
        })
    }
}

pub fn parse_document_xml(
    xml: &str,
    ctx: &mut DocParseContext<'_>,
) -> Result<IrDocument, DocxReadError> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut blocks = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                if local_name(e.name().into_inner()) == b"body" {
                    parse_block_container(&mut reader, b"body", 0, ctx, &mut blocks)?;
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }

    let mut doc = IrDocument {
        blocks,
        assets: std::mem::take(&mut ctx.used_assets),
        lists: std::mem::take(&mut ctx.used_lists),
        equations: std::mem::take(&mut ctx.equations),
        ..IrDocument::default()
    };
    doc.prune_orphan_resources();
    Ok(doc)
}

/// Parse container chứa danh sách block (`w:body`, `w:tc`, `w:txbxContent`, `w:sdtContent`, `w:ins`...).
fn parse_block_container(
    reader: &mut Reader<&[u8]>,
    end_tag: &[u8],
    table_depth: usize,
    ctx: &mut DocParseContext<'_>,
    out_blocks: &mut Vec<Block>,
) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                match lname.as_slice() {
                    b"p" => {
                        parse_paragraph(reader, ctx, out_blocks, None)?;
                    }
                    b"tbl" => {
                        parse_table(reader, table_depth + 1, ctx, out_blocks)?;
                    }
                    b"sdt" | b"sdtContent" | b"ins" | b"smartTag" | b"customXml" => {
                        parse_block_container(reader, &lname, table_depth, ctx, out_blocks)?;
                    }
                    b"del" | b"sectPr" | b"bookmarkStart" | b"bookmarkEnd" | b"proofErr"
                    | b"permStart" | b"permEnd" => {
                        skip_element(reader, &lname)?;
                    }
                    b"AlternateContent" => {
                        parse_block_alternate_content(reader, table_depth, ctx, out_blocks)?;
                    }
                    _ => {
                        skip_element(reader, &lname)?;
                    }
                }
            }
            Ok(Event::Empty(ref e)) => {
                if local_name(e.name().into_inner()) == b"p" {
                    out_blocks.push(ctx.make_empty_paragraph());
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == end_tag {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

fn parse_block_alternate_content(
    reader: &mut Reader<&[u8]>,
    table_depth: usize,
    ctx: &mut DocParseContext<'_>,
    out_blocks: &mut Vec<Block>,
) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    let mut choice_blocks = Vec::new();
    let mut fallback_blocks = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                match lname.as_slice() {
                    b"Choice" => {
                        parse_block_container(
                            reader,
                            b"Choice",
                            table_depth,
                            ctx,
                            &mut choice_blocks,
                        )?;
                    }
                    b"Fallback" => {
                        parse_block_container(
                            reader,
                            b"Fallback",
                            table_depth,
                            ctx,
                            &mut fallback_blocks,
                        )?;
                    }
                    _ => skip_element(reader, &lname)?,
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == b"AlternateContent" {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }

    if !choice_blocks.is_empty() {
        out_blocks.extend(choice_blocks);
    } else {
        out_blocks.extend(fallback_blocks);
    }
    Ok(())
}

#[derive(Default)]
struct ParaState {
    style_id: Option<String>,
    align: Align,
    num_id: Option<String>,
    ilvl: Option<u8>,
    inlines: Vec<Inline>,
    extra_blocks_after: Vec<Block>,
    legacy_tcvn3: bool,
    legacy_vni: bool,
    field_depth: usize,
    in_field_result: bool,
}

fn parse_paragraph(
    reader: &mut Reader<&[u8]>,
    ctx: &mut DocParseContext<'_>,
    out_blocks: &mut Vec<Block>,
    forced_origin: Option<OriginHint>,
) -> Result<(), DocxReadError> {
    let mut state = ParaState::default();
    parse_paragraph_children(reader, b"p", ctx, &mut state)?;

    // Giải quyết style & list
    let role = state
        .style_id
        .as_deref()
        .map(|sid| ctx.styles.resolve_role(sid))
        .unwrap_or(ParaRole::Normal);

    let list_ref = if let Some(ref nid) = state.num_id {
        if nid == "0" {
            None
        } else {
            ctx.register_list(nid, state.ilvl.unwrap_or(0))
        }
    } else if let Some(ref sid) = state.style_id {
        ctx.styles
            .resolve_num_pr(sid)
            .and_then(|(nid, lvl)| ctx.register_list(&nid, lvl))
    } else {
        None
    };

    // Kiểm tra font cũ kế thừa từ style nếu run không ghi đè
    if !state.legacy_tcvn3
        && !state.legacy_vni
        && let Some(ref sid) = state.style_id
        && let Some(font) = ctx.styles.resolve_font(sid)
    {
        if is_tcvn3_font(font) {
            state.legacy_tcvn3 = true;
        } else if is_vni_font(font) {
            state.legacy_vni = true;
        }
    }

    let origin = forced_origin.or({
        if state.legacy_tcvn3 {
            Some(OriginHint::LegacyTcvn3)
        } else if state.legacy_vni {
            Some(OriginHint::LegacyVni)
        } else {
            None
        }
    });

    // Tối ưu: Nếu đoạn chỉ có duy nhất 1 InlineImage (không có văn bản) → chuyển thành Block::Image (SRS 4.3)
    let is_single_image = state.inlines.len() == 1
        && matches!(state.inlines.first(), Some(Inline::InlineImage { .. }))
        && list_ref.is_none();

    if is_single_image {
        if let Some(Inline::InlineImage {
            asset_id,
            width_emu,
            height_emu,
            alt,
        }) = state.inlines.pop()
        {
            out_blocks.push(Block::Image(ImageBlock {
                id: ctx.alloc_block_id(),
                asset_id,
                width_emu,
                height_emu,
                alt,
            }));
        }
    } else if !(state.inlines.is_empty() && !state.extra_blocks_after.is_empty()) {
        // Nếu đoạn rỗng nhưng đã tách ra block con (ví dụ chỉ chứa PageBreak hoặc Anchor Image hoặc TextBox)
        // thì không cần thêm đoạn rỗng thừa.
        out_blocks.push(Block::Paragraph(Paragraph {
            id: ctx.alloc_block_id(),
            role,
            align: state.align,
            list: list_ref,
            inlines: state.inlines,
            origin,
        }));
    }

    out_blocks.extend(state.extra_blocks_after);
    Ok(())
}

fn parse_paragraph_children(
    reader: &mut Reader<&[u8]>,
    end_tag: &[u8],
    ctx: &mut DocParseContext<'_>,
    state: &mut ParaState,
) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                match lname.as_slice() {
                    b"pPr" => parse_ppr(reader, state)?,
                    b"r" => parse_run(reader, ctx, state)?,
                    b"hyperlink" => parse_hyperlink(reader, e, ctx, state)?,
                    b"ins" | b"sdt" | b"sdtContent" | b"smartTag" | b"customXml" | b"fldSimple" => {
                        parse_paragraph_children(reader, &lname, ctx, state)?;
                    }
                    b"del" | b"commentRangeStart" | b"commentRangeEnd" | b"bookmarkStart"
                    | b"bookmarkEnd" | b"proofErr" => {
                        skip_element(reader, &lname)?;
                    }
                    b"oMathPara" => {
                        let (raw_xml, linear) =
                            capture_raw_xml_and_math_text(reader, e, b"oMathPara")?;
                        let eq_id = ctx.alloc_eq_id();
                        ctx.equations.insert(
                            eq_id.clone(),
                            EquationData {
                                eq_id: eq_id.clone(),
                                omml: raw_xml.clone(),
                                linear_text: linear.clone(),
                            },
                        );
                        state
                            .extra_blocks_after
                            .push(Block::Equation(EquationBlock {
                                id: ctx.alloc_block_id(),
                                eq_id,
                                omml: raw_xml,
                                linear_text: linear,
                            }));
                    }
                    b"oMath" => {
                        let (raw_xml, linear) = capture_raw_xml_and_math_text(reader, e, b"oMath")?;
                        let eq_id = ctx.alloc_eq_id();
                        ctx.equations.insert(
                            eq_id.clone(),
                            EquationData {
                                eq_id: eq_id.clone(),
                                omml: raw_xml,
                                linear_text: linear,
                            },
                        );
                        state.inlines.push(Inline::InlineEquation { eq_id });
                    }
                    b"AlternateContent" => {
                        parse_inline_alternate_content(reader, ctx, state)?;
                    }
                    _ => skip_element(reader, &lname)?,
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == end_tag {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

fn parse_ppr(reader: &mut Reader<&[u8]>, state: &mut ParaState) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    let mut in_numpr = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner());
                match lname {
                    b"numPr" => in_numpr = true,
                    b"pStyle" => state.style_id = attr_val(e, b"val"),
                    b"jc" => {
                        if let Some(val) = attr_val(e, b"val") {
                            state.align = map_align(&val);
                        }
                    }
                    b"numId" if in_numpr => state.num_id = attr_val(e, b"val"),
                    b"ilvl" if in_numpr => {
                        state.ilvl = attr_val(e, b"val").and_then(|v| v.parse::<u8>().ok());
                    }
                    _ => {
                        let tag = lname.to_vec();
                        skip_element(reader, &tag)?;
                    }
                }
            }
            Ok(Event::Empty(ref e)) => {
                let lname = local_name(e.name().into_inner());
                match lname {
                    b"pStyle" => state.style_id = attr_val(e, b"val"),
                    b"jc" => {
                        if let Some(val) = attr_val(e, b"val") {
                            state.align = map_align(&val);
                        }
                    }
                    b"numId" if in_numpr => state.num_id = attr_val(e, b"val"),
                    b"ilvl" if in_numpr => {
                        state.ilvl = attr_val(e, b"val").and_then(|v| v.parse::<u8>().ok());
                    }
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => {
                let lname = local_name(e.name().into_inner());
                if lname == b"numPr" {
                    in_numpr = false;
                } else if lname == b"pPr" {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

fn parse_hyperlink(
    reader: &mut Reader<&[u8]>,
    start: &BytesStart<'_>,
    ctx: &mut DocParseContext<'_>,
    state: &mut ParaState,
) -> Result<(), DocxReadError> {
    let url = attr_val(start, b"id")
        .and_then(|rid| ctx.rels.get(&rid))
        .filter(|rel| rel.is_external)
        .map(|rel| rel.target.clone());

    let prev_len = state.inlines.len();
    parse_paragraph_children(reader, b"hyperlink", ctx, state)?;

    if let Some(url) = url {
        let children: Vec<Inline> = state.inlines.drain(prev_len..).collect();
        if !children.is_empty() {
            state.inlines.push(Inline::Link { url, children });
        }
    }
    Ok(())
}

#[derive(Default)]
struct RunProps {
    marks: Marks,
    vanish: bool,
    font_name: Option<String>,
}

fn parse_run(
    reader: &mut Reader<&[u8]>,
    ctx: &mut DocParseContext<'_>,
    state: &mut ParaState,
) -> Result<(), DocxReadError> {
    let mut props = RunProps::default();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                match lname.as_slice() {
                    b"rPr" => parse_rpr(reader, &mut props)?,
                    b"t" => {
                        let txt = read_text_until_end(reader, b"t")?;
                        if !props.vanish
                            && (state.field_depth == 0 || state.in_field_result)
                            && !txt.is_empty()
                        {
                            push_run_text(&txt, &props, state);
                        }
                    }
                    b"instrText" => {
                        skip_element(reader, b"instrText")?;
                    }
                    b"fldChar" => {
                        handle_fld_char(e, state);
                        skip_element(reader, b"fldChar")?;
                    }
                    b"br" => {
                        handle_br(e, ctx, state);
                        skip_element(reader, b"br")?;
                    }
                    b"cr" => {
                        if !props.vanish {
                            state.inlines.push(Inline::LineBreak);
                        }
                        skip_element(reader, b"cr")?;
                    }
                    b"tab" => {
                        if !props.vanish {
                            state.inlines.push(Inline::Tab);
                        }
                        skip_element(reader, b"tab")?;
                    }
                    b"sym" => {
                        if !props.vanish {
                            handle_sym(e, state);
                        }
                        skip_element(reader, b"sym")?;
                    }
                    b"drawing" => {
                        if !props.vanish {
                            parse_drawing(reader, ctx, state)?;
                        } else {
                            skip_element(reader, b"drawing")?;
                        }
                    }
                    b"pict" => {
                        if !props.vanish {
                            parse_pict(reader, ctx, state)?;
                        } else {
                            skip_element(reader, b"pict")?;
                        }
                    }
                    b"AlternateContent" => {
                        if !props.vanish {
                            parse_inline_alternate_content(reader, ctx, state)?;
                        } else {
                            skip_element(reader, b"AlternateContent")?;
                        }
                    }
                    b"object" => {
                        // OLE object (EX-32): không thực thi, tạo Placeholder
                        skip_element(reader, b"object")?;
                        let bid = ctx.alloc_block_id();
                        state
                            .extra_blocks_after
                            .push(Block::Placeholder(PlaceholderBlock {
                                id: bid,
                                kind: "ole_object".to_string(),
                                text_extract: "[Đối tượng nhúng không hỗ trợ]".to_string(),
                                raw_ref: None,
                            }));
                    }
                    _ => skip_element(reader, &lname)?,
                }
            }
            Ok(Event::Empty(ref e)) => {
                let lname = local_name(e.name().into_inner());
                match lname {
                    b"fldChar" => handle_fld_char(e, state),
                    b"br" => {
                        if !props.vanish {
                            handle_br(e, ctx, state);
                        }
                    }
                    b"cr" => {
                        if !props.vanish {
                            state.inlines.push(Inline::LineBreak);
                        }
                    }
                    b"tab" => {
                        if !props.vanish {
                            state.inlines.push(Inline::Tab);
                        }
                    }
                    b"sym" if !props.vanish => {
                        handle_sym(e, state);
                    }
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == b"r" {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

fn push_run_text(raw: &str, props: &RunProps, state: &mut ParaState) {
    let clean = sanitize_text_inv08(raw);
    if clean.is_empty() {
        return;
    }

    if let Some(ref font) = props.font_name {
        if is_tcvn3_font(font) {
            state.legacy_tcvn3 = true;
        } else if is_vni_font(font) {
            state.legacy_vni = true;
        } else if is_symbol_font(font) {
            for ch in clean.chars() {
                let code = ch as u32;
                if let Ok(code16) = u16::try_from(code) {
                    state.inlines.push(Inline::Symbol {
                        font: font.clone(),
                        char_code: code16,
                    });
                }
            }
            return;
        }
    }

    // Gộp 2 Inline::Text kề nhau nếu có cùng Marks để IR gọn sạch
    if let Some(Inline::Text { text, marks }) = state.inlines.last_mut()
        && *marks == props.marks
    {
        text.push_str(&clean);
        return;
    }

    state.inlines.push(Inline::Text {
        text: clean,
        marks: props.marks.clone(),
    });
}

fn parse_rpr(reader: &mut Reader<&[u8]>, props: &mut RunProps) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                apply_rpr_tag(&lname, e, props);
                skip_element(reader, &lname)?;
            }
            Ok(Event::Empty(ref e)) => {
                let lname = local_name(e.name().into_inner());
                apply_rpr_tag(lname, e, props);
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == b"rPr" {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

fn apply_rpr_tag(lname: &[u8], e: &BytesStart<'_>, props: &mut RunProps) {
    let bool_on = || -> bool {
        match attr_val(e, b"val") {
            None => true,
            Some(v) => !matches!(
                v.to_ascii_lowercase().as_str(),
                "0" | "false" | "off" | "none"
            ),
        }
    };

    match lname {
        b"b" => props.marks.bold = bool_on(),
        b"i" => props.marks.italic = bool_on(),
        b"u" => props.marks.underline = bool_on(),
        b"strike" | b"dstrike" => props.marks.strike = bool_on(),
        b"vanish" | b"webHidden" => props.vanish = bool_on(),
        b"vertAlign" => {
            if let Some(v) = attr_val(e, b"val") {
                match v.as_str() {
                    "superscript" => props.marks.superscript = true,
                    "subscript" => props.marks.subscript = true,
                    _ => {}
                }
            }
        }
        b"highlight" => {
            if let Some(v) = attr_val(e, b"val") {
                props.marks.highlight = map_highlight(&v);
            }
        }
        b"rFonts" => {
            for attr in e.attributes().flatten() {
                let k = local_name(attr.key.as_ref());
                if matches!(k, b"ascii" | b"hAnsi" | b"cs") {
                    let v = attr.unescape_value().unwrap_or_default().into_owned();
                    if !v.is_empty() {
                        props.font_name = Some(v);
                        break;
                    }
                }
            }
        }
        _ => {}
    }
}

fn handle_fld_char(e: &BytesStart<'_>, state: &mut ParaState) {
    if let Some(t) = attr_val(e, b"fldCharType") {
        match t.as_str() {
            "begin" => {
                state.field_depth += 1;
                state.in_field_result = false;
            }
            "separate" => {
                state.in_field_result = true;
            }
            "end" => {
                state.field_depth = state.field_depth.saturating_sub(1);
                if state.field_depth == 0 {
                    state.in_field_result = false;
                }
            }
            _ => {}
        }
    }
}

fn handle_br(e: &BytesStart<'_>, ctx: &mut DocParseContext<'_>, state: &mut ParaState) {
    if attr_val(e, b"type").as_deref() == Some("page") {
        state.extra_blocks_after.push(Block::PageBreak {
            id: ctx.alloc_block_id(),
        });
    } else {
        state.inlines.push(Inline::LineBreak);
    }
}

fn handle_sym(e: &BytesStart<'_>, state: &mut ParaState) {
    let font = attr_val(e, b"font").unwrap_or_else(|| "Symbol".to_string());
    if let Some(hex_code) = attr_val(e, b"char")
        && let Ok(code) = u16::from_str_radix(hex_code.trim(), 16)
    {
        state.inlines.push(Inline::Symbol {
            font,
            char_code: code,
        });
    }
}

/// Phân tích `w:drawing` (hỗ trợ cả `wp:inline`, `wp:anchor`, `wps:txbx`, `a:blip`, Chart/SmartArt).
fn parse_drawing(
    reader: &mut Reader<&[u8]>,
    ctx: &mut DocParseContext<'_>,
    state: &mut ParaState,
) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    let mut is_anchor = false;
    let mut width_emu: Option<u64> = None;
    let mut height_emu: Option<u64> = None;
    let mut alt: Option<String> = None;
    let mut embed_rid: Option<String> = None;
    let mut link_rid: Option<String> = None;
    let mut has_chart_or_smartart = false;
    let mut txbx_blocks: Vec<Block> = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner());
                match lname {
                    b"anchor" => is_anchor = true,
                    b"extent" => {
                        width_emu = attr_val(e, b"cx").and_then(|v| v.parse::<u64>().ok());
                        height_emu = attr_val(e, b"cy").and_then(|v| v.parse::<u64>().ok());
                    }
                    b"docPr" => {
                        alt = attr_val(e, b"descr")
                            .filter(|s| !s.is_empty())
                            .or_else(|| attr_val(e, b"name").filter(|s| !s.is_empty()));
                    }
                    b"blip" => {
                        embed_rid = attr_val(e, b"embed").or(embed_rid);
                        link_rid = attr_val(e, b"link").or(link_rid);
                    }
                    b"chart" | b"relIds" => {
                        has_chart_or_smartart = true;
                    }
                    b"txbxContent" => {
                        parse_block_container(reader, b"txbxContent", 1, ctx, &mut txbx_blocks)?;
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(ref e)) => {
                let lname = local_name(e.name().into_inner());
                match lname {
                    b"extent" => {
                        width_emu = attr_val(e, b"cx").and_then(|v| v.parse::<u64>().ok());
                        height_emu = attr_val(e, b"cy").and_then(|v| v.parse::<u64>().ok());
                    }
                    b"docPr" => {
                        alt = attr_val(e, b"descr")
                            .filter(|s| !s.is_empty())
                            .or_else(|| attr_val(e, b"name").filter(|s| !s.is_empty()));
                    }
                    b"blip" => {
                        embed_rid = attr_val(e, b"embed").or(embed_rid);
                        link_rid = attr_val(e, b"link").or(link_rid);
                    }
                    b"chart" | b"relIds" => {
                        has_chart_or_smartart = true;
                    }
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == b"drawing" {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }

    // Ưu tiên TextBox nếu có nội dung chữ bên trong (FR-4-N-06)
    if !txbx_blocks.is_empty() {
        mark_blocks_textbox_origin(&mut txbx_blocks);
        let first_id = txbx_blocks.first().map(|b| b.id().to_string());
        ctx.warnings.push(ReadWarning {
            code: "FR-4-N-06".to_string(),
            block_id: first_id,
            message_vi: "Đã chuyển khung chữ (TextBox) thành đoạn văn thường.".to_string(),
        });
        state.extra_blocks_after.extend(txbx_blocks);
        return Ok(());
    }

    if let Some(rid) = embed_rid
        && let Some(asset) = ctx.resolve_image_by_rid(&rid)
    {
        let w = width_emu.filter(|&v| v > 0).unwrap_or_else(|| {
            if asset.px_w > 0 {
                u64::from(asset.px_w) * PX_TO_EMU
            } else {
                DEFAULT_IMG_WIDTH_EMU
            }
        });
        let h = height_emu.filter(|&v| v > 0).unwrap_or_else(|| {
            if asset.px_h > 0 {
                u64::from(asset.px_h) * PX_TO_EMU
            } else {
                DEFAULT_IMG_HEIGHT_EMU
            }
        });

        if asset.mime == "image/x-emf" || asset.mime == "image/x-wmf" || asset.mime == "image/tiff"
        {
            ctx.warnings.push(ReadWarning {
                code: "EX-14".to_string(),
                block_id: None,
                message_vi: "[Hình – vẫn có trong file Word]".to_string(),
            });
        }

        if is_anchor {
            // Hình nổi → chuyển thành Block::Image tại vị trí neo (FR-4-N-05)
            state.extra_blocks_after.push(Block::Image(ImageBlock {
                id: ctx.alloc_block_id(),
                asset_id: asset.id,
                width_emu: w,
                height_emu: h,
                alt,
            }));
        } else {
            state.inlines.push(Inline::InlineImage {
                asset_id: asset.id,
                width_emu: w,
                height_emu: h,
                alt,
            });
        }
        return Ok(());
    }

    if link_rid.is_some() {
        // EX-15: Hình liên kết ngoài → chặn tải, tạo Placeholder
        let bid = ctx.alloc_block_id();
        ctx.warnings.push(ReadWarning {
            code: "EX-15".to_string(),
            block_id: Some(bid.clone()),
            message_vi: "[Hình liên kết ngoài – không có trong file gốc]".to_string(),
        });
        state
            .extra_blocks_after
            .push(Block::Placeholder(PlaceholderBlock {
                id: bid,
                kind: "external_image".to_string(),
                text_extract: "[Hình liên kết ngoài – không có trong file gốc]".to_string(),
                raw_ref: link_rid,
            }));
    } else if has_chart_or_smartart {
        let bid = ctx.alloc_block_id();
        ctx.warnings.push(ReadWarning {
            code: "EX-12".to_string(),
            block_id: Some(bid.clone()),
            message_vi: "Có đối tượng biểu đồ/SmartArt chưa hiển thị trực tiếp được, đã giữ chỗ."
                .to_string(),
        });
        state
            .extra_blocks_after
            .push(Block::Placeholder(PlaceholderBlock {
                id: bid,
                kind: "smartart_or_chart".to_string(),
                text_extract: "[Hình vẽ/đối tượng đặc biệt — sẽ được xử lý khi ghép]".to_string(),
                raw_ref: None,
            }));
    }

    Ok(())
}

/// Phân tích `w:pict` (VML TextBox `v:textbox` hoặc `v:imagedata`).
fn parse_pict(
    reader: &mut Reader<&[u8]>,
    ctx: &mut DocParseContext<'_>,
    state: &mut ParaState,
) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    let mut txbx_blocks = Vec::new();
    let mut image_rid: Option<String> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner());
                match lname {
                    b"txbxContent" => {
                        parse_block_container(reader, b"txbxContent", 1, ctx, &mut txbx_blocks)?;
                    }
                    b"imagedata" => {
                        image_rid = attr_val(e, b"id").or_else(|| attr_val(e, b"relid"));
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(ref e)) => {
                if local_name(e.name().into_inner()) == b"imagedata" {
                    image_rid = attr_val(e, b"id").or_else(|| attr_val(e, b"relid"));
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == b"pict" {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }

    if !txbx_blocks.is_empty() {
        mark_blocks_textbox_origin(&mut txbx_blocks);
        let first_id = txbx_blocks.first().map(|b| b.id().to_string());
        ctx.warnings.push(ReadWarning {
            code: "FR-4-N-06".to_string(),
            block_id: first_id,
            message_vi: "Đã chuyển khung chữ VML thành đoạn văn thường.".to_string(),
        });
        state.extra_blocks_after.extend(txbx_blocks);
    } else if let Some(rid) = image_rid
        && let Some(asset) = ctx.resolve_image_by_rid(&rid)
    {
        let w = if asset.px_w > 0 {
            u64::from(asset.px_w) * PX_TO_EMU
        } else {
            DEFAULT_IMG_WIDTH_EMU
        };
        let h = if asset.px_h > 0 {
            u64::from(asset.px_h) * PX_TO_EMU
        } else {
            DEFAULT_IMG_HEIGHT_EMU
        };
        state.inlines.push(Inline::InlineImage {
            asset_id: asset.id,
            width_emu: w,
            height_emu: h,
            alt: None,
        });
    }

    Ok(())
}

/// Phân tích `mc:AlternateContent` bên trong đoạn/run: ưu tiên Choice (nếu có nội dung thực, không phải chỉ Placeholder), nếu không thì lấy Fallback.
fn parse_inline_alternate_content(
    reader: &mut Reader<&[u8]>,
    ctx: &mut DocParseContext<'_>,
    state: &mut ParaState,
) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    let mut choice_state = ParaState::default();
    let mut fallback_state = ParaState::default();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                match lname.as_slice() {
                    b"Choice" => {
                        parse_alternate_branch(reader, b"Choice", ctx, &mut choice_state)?;
                    }
                    b"Fallback" => {
                        parse_alternate_branch(reader, b"Fallback", ctx, &mut fallback_state)?;
                    }
                    _ => skip_element(reader, &lname)?,
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == b"AlternateContent" {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }

    let choice_has_real_content = !choice_state.inlines.is_empty()
        || choice_state
            .extra_blocks_after
            .iter()
            .any(|b| !matches!(b, Block::Placeholder(_)));
    let fallback_has_real_content = !fallback_state.inlines.is_empty()
        || fallback_state
            .extra_blocks_after
            .iter()
            .any(|b| !matches!(b, Block::Placeholder(_)));

    let chosen = if choice_has_real_content || !fallback_has_real_content {
        choice_state
    } else {
        fallback_state
    };

    state.inlines.extend(chosen.inlines);
    state.extra_blocks_after.extend(chosen.extra_blocks_after);
    Ok(())
}

fn parse_alternate_branch(
    reader: &mut Reader<&[u8]>,
    end_tag: &[u8],
    ctx: &mut DocParseContext<'_>,
    branch_state: &mut ParaState,
) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                match lname.as_slice() {
                    b"drawing" => parse_drawing(reader, ctx, branch_state)?,
                    b"pict" => parse_pict(reader, ctx, branch_state)?,
                    b"r" => parse_run(reader, ctx, branch_state)?,
                    b"txbxContent" => {
                        let mut blocks = Vec::new();
                        parse_block_container(reader, b"txbxContent", 1, ctx, &mut blocks)?;
                        mark_blocks_textbox_origin(&mut blocks);
                        branch_state.extra_blocks_after.extend(blocks);
                    }
                    _ => skip_element(reader, &lname)?,
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == end_tag {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

fn mark_blocks_textbox_origin(blocks: &mut [Block]) {
    for block in blocks {
        if let Block::Paragraph(p) = block {
            p.origin = Some(OriginHint::TextboxConverted);
        }
    }
}

/// Phân tích `w:tbl`, sau đó chạy `repair_table` để bảo đảm INV-02, INV-03, INV-06, INV-07.
fn parse_table(
    reader: &mut Reader<&[u8]>,
    depth: usize,
    ctx: &mut DocParseContext<'_>,
    out_blocks: &mut Vec<Block>,
) -> Result<(), DocxReadError> {
    let table_id = ctx.alloc_table_id();
    let mut grid_cols: Vec<u32> = Vec::new();
    let mut rows: Vec<Row> = Vec::new();
    let mut header_rows: u32 = 0;
    let mut still_in_header_prefix = true;

    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                match lname.as_slice() {
                    b"tblGrid" => parse_tbl_grid(reader, &mut grid_cols)?,
                    b"tr" => {
                        let row_idx = rows.len();
                        let (row, is_header) = parse_row(reader, &table_id, row_idx, depth, ctx)?;
                        if is_header && still_in_header_prefix {
                            header_rows += 1;
                        } else {
                            still_in_header_prefix = false;
                        }
                        rows.push(row);
                    }
                    b"sdt" | b"sdtContent" => {
                        // Gỡ vỏ SDT bọc hàng bảng nếu có
                        parse_table_sdt_rows(
                            reader,
                            &lname,
                            &table_id,
                            depth,
                            ctx,
                            &mut rows,
                            &mut header_rows,
                            &mut still_in_header_prefix,
                        )?;
                    }
                    _ => skip_element(reader, &lname)?,
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == b"tbl" {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }

    // INV-07: Nếu bảng lồng sâu > 2, phẳng hóa nội dung thành các đoạn văn để bảo đảm bất biến
    if depth > 2 {
        ctx.warnings.push(ReadWarning {
            code: "INV-07".to_string(),
            block_id: Some(table_id),
            message_vi: "Bảng lồng quá sâu (> 2 cấp) đã được chuyển thành các đoạn văn."
                .to_string(),
        });
        for row in rows {
            for cell in row.cells {
                out_blocks.extend(cell.blocks);
            }
        }
        return Ok(());
    }

    if rows.is_empty() {
        return Ok(());
    }

    let mut table = Table {
        id: table_id,
        grid_cols,
        header_rows,
        rows,
    };

    repair_table(&mut table, ctx);
    out_blocks.push(Block::Table(table));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn parse_table_sdt_rows(
    reader: &mut Reader<&[u8]>,
    end_tag: &[u8],
    table_id: &str,
    depth: usize,
    ctx: &mut DocParseContext<'_>,
    rows: &mut Vec<Row>,
    header_rows: &mut u32,
    still_in_header_prefix: &mut bool,
) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                match lname.as_slice() {
                    b"tr" => {
                        let row_idx = rows.len();
                        let (row, is_header) = parse_row(reader, table_id, row_idx, depth, ctx)?;
                        if is_header && *still_in_header_prefix {
                            *header_rows += 1;
                        } else {
                            *still_in_header_prefix = false;
                        }
                        rows.push(row);
                    }
                    b"sdt" | b"sdtContent" => {
                        parse_table_sdt_rows(
                            reader,
                            &lname,
                            table_id,
                            depth,
                            ctx,
                            rows,
                            header_rows,
                            still_in_header_prefix,
                        )?;
                    }
                    _ => skip_element(reader, &lname)?,
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == end_tag {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

fn parse_tbl_grid(
    reader: &mut Reader<&[u8]>,
    grid_cols: &mut Vec<u32>,
) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                if lname == b"gridCol" {
                    let w = attr_val(e, b"w")
                        .and_then(|v| v.parse::<u32>().ok())
                        .filter(|&w| w > 0)
                        .unwrap_or(1000);
                    grid_cols.push(w);
                }
                skip_element(reader, &lname)?;
            }
            Ok(Event::Empty(ref e)) => {
                if local_name(e.name().into_inner()) == b"gridCol" {
                    let w = attr_val(e, b"w")
                        .and_then(|v| v.parse::<u32>().ok())
                        .filter(|&w| w > 0)
                        .unwrap_or(1000);
                    grid_cols.push(w);
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == b"tblGrid" {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HMerge {
    None,
    Restart,
    Continue,
}

fn parse_row(
    reader: &mut Reader<&[u8]>,
    table_id: &str,
    row_idx: usize,
    depth: usize,
    ctx: &mut DocParseContext<'_>,
) -> Result<(Row, bool), DocxReadError> {
    let row_id = format!("{table_id}-R{row_idx}");
    let mut is_header = false;
    let mut cant_split = false;
    let mut cells: Vec<Cell> = Vec::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                match lname.as_slice() {
                    b"trPr" => parse_trpr(reader, &mut is_header, &mut cant_split)?,
                    b"tc" => {
                        let cell_idx = cells.len();
                        let (cell, h_merge) = parse_cell(reader, &row_id, cell_idx, depth, ctx)?;
                        if h_merge == HMerge::Continue {
                            // Quy đổi w:hMerge cũ sang grid_span của ô liền trước (SRS 4.3)
                            if let Some(prev) = cells.last_mut() {
                                prev.grid_span = prev.grid_span.saturating_add(cell.grid_span);
                            } else {
                                cells.push(cell);
                            }
                        } else {
                            cells.push(cell);
                        }
                    }
                    b"sdt" | b"sdtContent" => {
                        // Gỡ vỏ SDT trong hàng
                        parse_row_sdt_cells(reader, &lname, &row_id, depth, ctx, &mut cells)?;
                    }
                    _ => skip_element(reader, &lname)?,
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == b"tr" {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }

    Ok((
        Row {
            id: row_id,
            cells,
            cant_split,
        },
        is_header,
    ))
}

fn parse_row_sdt_cells(
    reader: &mut Reader<&[u8]>,
    end_tag: &[u8],
    row_id: &str,
    depth: usize,
    ctx: &mut DocParseContext<'_>,
    cells: &mut Vec<Cell>,
) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                match lname.as_slice() {
                    b"tc" => {
                        let cell_idx = cells.len();
                        let (cell, h_merge) = parse_cell(reader, row_id, cell_idx, depth, ctx)?;
                        if h_merge == HMerge::Continue {
                            if let Some(prev) = cells.last_mut() {
                                prev.grid_span = prev.grid_span.saturating_add(cell.grid_span);
                            } else {
                                cells.push(cell);
                            }
                        } else {
                            cells.push(cell);
                        }
                    }
                    b"sdt" | b"sdtContent" => {
                        parse_row_sdt_cells(reader, &lname, row_id, depth, ctx, cells)?;
                    }
                    _ => skip_element(reader, &lname)?,
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == end_tag {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

fn parse_trpr(
    reader: &mut Reader<&[u8]>,
    is_header: &mut bool,
    cant_split: &mut bool,
) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                apply_trpr_tag(&lname, e, is_header, cant_split);
                skip_element(reader, &lname)?;
            }
            Ok(Event::Empty(ref e)) => {
                let lname = local_name(e.name().into_inner());
                apply_trpr_tag(lname, e, is_header, cant_split);
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == b"trPr" {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

fn apply_trpr_tag(lname: &[u8], e: &BytesStart<'_>, is_header: &mut bool, cant_split: &mut bool) {
    let bool_on = || -> bool {
        match attr_val(e, b"val") {
            None => true,
            Some(v) => !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "off"),
        }
    };
    match lname {
        b"tblHeader" => *is_header = bool_on(),
        b"cantSplit" => *cant_split = bool_on(),
        _ => {}
    }
}

fn parse_cell(
    reader: &mut Reader<&[u8]>,
    row_id: &str,
    cell_idx: usize,
    depth: usize,
    ctx: &mut DocParseContext<'_>,
) -> Result<(Cell, HMerge), DocxReadError> {
    let cell_id = format!("{row_id}-C{cell_idx}");
    let mut grid_span: u32 = 1;
    let mut v_merge = VMerge::None;
    let mut h_merge = HMerge::None;
    let mut v_align = VAlign::Top;
    let mut shading: Option<RgbColor> = None;
    let mut blocks: Vec<Block> = Vec::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                match lname.as_slice() {
                    b"tcPr" => parse_tcpr(
                        reader,
                        &mut grid_span,
                        &mut v_merge,
                        &mut h_merge,
                        &mut v_align,
                        &mut shading,
                    )?,
                    b"p" => parse_paragraph(reader, ctx, &mut blocks, None)?,
                    b"tbl" => parse_table(reader, depth + 1, ctx, &mut blocks)?,
                    b"sdt" | b"sdtContent" | b"ins" | b"smartTag" | b"customXml" => {
                        parse_block_container(reader, &lname, depth, ctx, &mut blocks)?;
                    }
                    _ => skip_element(reader, &lname)?,
                }
            }
            Ok(Event::Empty(ref e)) => {
                if local_name(e.name().into_inner()) == b"p" {
                    blocks.push(ctx.make_empty_paragraph());
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == b"tc" {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }

    // INV-06: Mọi ô phải có ít nhất 1 khối
    if blocks.is_empty() {
        blocks.push(ctx.make_empty_paragraph());
    }

    Ok((
        Cell {
            id: cell_id,
            grid_span: grid_span.max(1),
            v_merge,
            v_align,
            shading,
            blocks,
        },
        h_merge,
    ))
}

fn parse_tcpr(
    reader: &mut Reader<&[u8]>,
    grid_span: &mut u32,
    v_merge: &mut VMerge,
    h_merge: &mut HMerge,
    v_align: &mut VAlign,
    shading: &mut Option<RgbColor>,
) -> Result<(), DocxReadError> {
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner()).to_vec();
                apply_tcpr_tag(&lname, e, grid_span, v_merge, h_merge, v_align, shading);
                skip_element(reader, &lname)?;
            }
            Ok(Event::Empty(ref e)) => {
                let lname = local_name(e.name().into_inner());
                apply_tcpr_tag(lname, e, grid_span, v_merge, h_merge, v_align, shading);
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == b"tcPr" {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

fn apply_tcpr_tag(
    lname: &[u8],
    e: &BytesStart<'_>,
    grid_span: &mut u32,
    v_merge: &mut VMerge,
    h_merge: &mut HMerge,
    v_align: &mut VAlign,
    shading: &mut Option<RgbColor>,
) {
    match lname {
        b"gridSpan" => {
            if let Some(v) = attr_val(e, b"val").and_then(|s| s.parse::<u32>().ok()) {
                *grid_span = v.max(1);
            }
        }
        b"vMerge" => {
            *v_merge = match attr_val(e, b"val").as_deref() {
                Some("restart") => VMerge::Restart,
                _ => VMerge::Continue, // Trong OOXML, <w:vMerge/> không có val nghĩa là continue!
            };
        }
        b"hMerge" => {
            *h_merge = match attr_val(e, b"val").as_deref() {
                Some("restart") => HMerge::Restart,
                _ => HMerge::Continue,
            };
        }
        b"vAlign" => {
            if let Some(v) = attr_val(e, b"val") {
                *v_align = match v.as_str() {
                    "center" => VAlign::Center,
                    "bottom" => VAlign::Bottom,
                    _ => VAlign::Top,
                };
            }
        }
        b"shd" => {
            if let Some(fill) = attr_val(e, b"fill")
                && let Some(rgb) = parse_hex_rgb(&fill)
            {
                *shading = Some(rgb);
            }
        }
        _ => {}
    }
}

/// Tự vá bảng lỗi ở file gốc (EX-13) để bảo đảm 100% INV-02, INV-03, INV-06.
fn repair_table(table: &mut Table, ctx: &mut DocParseContext<'_>) {
    let mut repaired = false;

    let max_row_span: usize = table
        .rows
        .iter()
        .map(|r| {
            r.cells
                .iter()
                .map(|c| c.grid_span.max(1) as usize)
                .sum::<usize>()
        })
        .max()
        .unwrap_or(1)
        .max(1);

    if table.grid_cols.is_empty() {
        table.grid_cols = vec![1000; max_row_span];
    } else if table.grid_cols.len() < max_row_span {
        repaired = true;
        let avg = (table.grid_cols.iter().sum::<u32>() / table.grid_cols.len() as u32).max(1000);
        while table.grid_cols.len() < max_row_span {
            table.grid_cols.push(avg);
        }
    }

    let num_cols = table.grid_cols.len();

    // Bảo đảm mọi hàng có tổng grid_span == num_cols
    for row in &mut table.rows {
        let mut span_sum: usize = 0;
        for cell in &mut row.cells {
            if cell.grid_span == 0 {
                cell.grid_span = 1;
                repaired = true;
            }
            if cell.blocks.is_empty() {
                cell.blocks.push(ctx.make_empty_paragraph());
                repaired = true;
            }
            span_sum += cell.grid_span as usize;
        }
        while span_sum < num_cols {
            repaired = true;
            let idx = row.cells.len();
            row.cells.push(Cell {
                id: format!("{}-C{idx}-pad", row.id),
                grid_span: 1,
                v_merge: VMerge::None,
                v_align: VAlign::Top,
                shading: None,
                blocks: vec![ctx.make_empty_paragraph()],
            });
            span_sum += 1;
        }
    }

    // Sửa mọi VMerge::Continue mồ côi hoặc lệch grid_span thành VMerge::Restart
    let mut prev_active: Vec<Option<u32>> = vec![None; num_cols];
    for row in &mut table.rows {
        let mut curr_active: Vec<Option<u32>> = vec![None; num_cols];
        let mut col_idx = 0usize;
        for cell in &mut row.cells {
            match cell.v_merge {
                VMerge::None => {}
                VMerge::Restart => {
                    if col_idx < num_cols {
                        curr_active[col_idx] = Some(cell.grid_span);
                    }
                }
                VMerge::Continue => {
                    let valid = col_idx < num_cols && prev_active[col_idx] == Some(cell.grid_span);
                    if valid {
                        curr_active[col_idx] = Some(cell.grid_span);
                    } else {
                        cell.v_merge = VMerge::Restart;
                        repaired = true;
                        if col_idx < num_cols {
                            curr_active[col_idx] = Some(cell.grid_span);
                        }
                    }
                }
            }
            col_idx += cell.grid_span as usize;
        }
        prev_active = curr_active;
    }

    if table.header_rows as usize > table.rows.len() {
        table.header_rows = table.rows.len() as u32;
    }

    if repaired {
        ctx.warnings.push(ReadWarning {
            code: "EX-13".to_string(),
            block_id: Some(table.id.clone()),
            message_vi:
                "Bảng này hơi lộn xộn ở file gốc, máy đã chỉnh tạm. Cô xem lại ở bước cuối nhé."
                    .to_string(),
        });
    }
}

/// Gom nguyên XML thô của một phần tử (ví dụ `m:oMath` / `m:oMathPara`) và trích các chuỗi `<m:t>`.
fn capture_raw_xml_and_math_text(
    reader: &mut Reader<&[u8]>,
    start: &BytesStart<'_>,
    end_tag: &[u8],
) -> Result<(String, String), DocxReadError> {
    let mut raw = String::new();
    let mut linear = String::new();

    raw.push('<');
    raw.push_str(&String::from_utf8_lossy(start.as_ref()));
    raw.push('>');

    let mut depth: usize = 1;
    let mut in_math_t = false;
    let mut buf = Vec::new();

    while depth > 0 {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().into_inner());
                if lname == end_tag {
                    depth += 1;
                }
                if lname == b"t" {
                    in_math_t = true;
                }
                raw.push('<');
                raw.push_str(&String::from_utf8_lossy(e.as_ref()));
                raw.push('>');
            }
            Ok(Event::Empty(ref e)) => {
                raw.push('<');
                raw.push_str(&String::from_utf8_lossy(e.as_ref()));
                raw.push_str("/>");
            }
            Ok(Event::Text(ref e)) => {
                let raw_text = String::from_utf8_lossy(e.as_ref());
                raw.push_str(&raw_text);
                if in_math_t && let Ok(unescaped) = e.unescape() {
                    linear.push_str(&sanitize_text_inv08(&unescaped));
                }
            }
            Ok(Event::End(ref e)) => {
                let lname = local_name(e.name().into_inner());
                if lname == b"t" {
                    in_math_t = false;
                }
                raw.push_str("</");
                raw.push_str(&String::from_utf8_lossy(e.as_ref()));
                raw.push('>');
                if lname == end_tag {
                    depth -= 1;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }

    Ok((raw, linear))
}

fn read_text_until_end(
    reader: &mut Reader<&[u8]>,
    end_tag: &[u8],
) -> Result<String, DocxReadError> {
    let mut out = String::new();
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Text(ref e)) => {
                if let Ok(t) = e.unescape() {
                    out.push_str(&t);
                }
            }
            Ok(Event::CData(ref e)) => {
                out.push_str(&String::from_utf8_lossy(e.as_ref()));
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == end_tag {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

fn skip_element(reader: &mut Reader<&[u8]>, target_local: &[u8]) -> Result<(), DocxReadError> {
    let mut depth: usize = 1;
    let mut buf = Vec::new();
    while depth > 0 {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                if local_name(e.name().into_inner()) == target_local {
                    depth += 1;
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().into_inner()) == target_local {
                    depth -= 1;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DocxReadError::XmlParse {
                    part: "word/document.xml".to_string(),
                    detail: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

fn attr_val(e: &BytesStart<'_>, key_local: &[u8]) -> Option<String> {
    for attr in e.attributes().flatten() {
        if local_name(attr.key.as_ref()) == key_local {
            return Some(attr.unescape_value().unwrap_or_default().into_owned());
        }
    }
    None
}

fn normalize_rel_target(target: &str) -> String {
    let s = target.replace('\\', "/");
    let trimmed = s
        .trim_start_matches('/')
        .trim_start_matches("./")
        .trim_start_matches("word/");
    trimmed.to_ascii_lowercase()
}

fn map_align(val: &str) -> Align {
    match val {
        "center" => Align::Center,
        "right" | "end" => Align::Right,
        "both" | "distribute" => Align::Justify,
        _ => Align::Left,
    }
}

fn map_highlight(val: &str) -> Option<HighlightColor> {
    match val {
        "yellow" => Some(HighlightColor::Yellow),
        "green" => Some(HighlightColor::Green),
        "cyan" => Some(HighlightColor::Cyan),
        "magenta" => Some(HighlightColor::Magenta),
        "blue" => Some(HighlightColor::Blue),
        "red" => Some(HighlightColor::Red),
        "darkBlue" => Some(HighlightColor::DarkBlue),
        "darkCyan" => Some(HighlightColor::DarkCyan),
        "darkGreen" => Some(HighlightColor::DarkGreen),
        "darkMagenta" => Some(HighlightColor::DarkMagenta),
        "darkRed" => Some(HighlightColor::DarkRed),
        "darkYellow" => Some(HighlightColor::DarkYellow),
        "darkGray" => Some(HighlightColor::DarkGray),
        "lightGray" => Some(HighlightColor::LightGray),
        "black" => Some(HighlightColor::Black),
        _ => None,
    }
}

fn parse_hex_rgb(raw: &str) -> Option<RgbColor> {
    let s = raw.trim().trim_start_matches('#');
    if s.eq_ignore_ascii_case("auto") || s.eq_ignore_ascii_case("none") || s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    // Bỏ qua màu trắng thuần để không tô nền vô ích
    if r == 255 && g == 255 && b == 255 {
        return None;
    }
    Some(RgbColor { r, g, b })
}

fn is_tcvn3_font(font: &str) -> bool {
    let lower = font.trim().to_ascii_lowercase();
    lower.starts_with(".vn")
}

fn is_vni_font(font: &str) -> bool {
    let lower = font.trim().to_ascii_lowercase();
    lower.starts_with("vni-") || lower.starts_with("vni ")
}

fn is_symbol_font(font: &str) -> bool {
    let lower = font.trim().to_ascii_lowercase();
    lower == "symbol" || lower.starts_with("wingdings") || lower == "webdings"
}
