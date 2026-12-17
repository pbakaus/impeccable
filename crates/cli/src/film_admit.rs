//! The Loop server's admission check for walkthrough films, run on every film
//! `impeccable walkthrough` makes before it calls the film ready.
//!
//! This is a line-for-line port of the server's ISO BMFF check (the server
//! reads only the first `HEADER_BYTES` of an upload, so this does too): one
//! H.264 video track and nothing else, `ftyp` then `moov` before `mdat`
//! (faststart), no metadata beyond one encoder name, a bounded sample table
//! whose chunks all sit inside `mdat`, and the duration and size caps. A film
//! the server would refuse is never handed to an agent as ready, because the
//! refusal costs the agent its upload. Keep the two in step: a rule changed on
//! the server is changed here in the same way, and the reason strings match.

pub(crate) const MAX_BYTES: u64 = 50_000_000;
pub(crate) const MAX_DURATION_MS: f64 = 120_000.0;
pub(crate) const MAX_WIDTH: u32 = 2560;
pub(crate) const MAX_HEIGHT: u32 = 1600;
pub(crate) const HEADER_BYTES: usize = 2_097_152;

/// What the server records for an admitted film.
#[derive(Debug, PartialEq)]
pub(crate) struct Admitted {
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    pub samples: u32,
}

type R<T> = Result<T, String>;

fn fail<T>(reason: &str) -> R<T> {
    Err(reason.to_string())
}

/// Largest integer a JavaScript number holds exactly (`Number.isSafeInteger`).
const SAFE: u64 = (1 << 53) - 1;

#[derive(Clone, Copy, Debug)]
struct Bx {
    ty: [u8; 4],
    payload: u64,
    end: u64,
    size: u64,
}

/// Bounds-checked big-endian reads. A read past the end is the server's
/// `RangeError`, which it reports as `invalid`.
struct H<'a>(&'a [u8]);

impl H<'_> {
    fn bytes<const N: usize>(&self, at: u64) -> R<[u8; N]> {
        let at = usize::try_from(at).map_err(|_| "invalid".to_string())?;
        self.0
            .get(at..at.checked_add(N).ok_or("invalid")?)
            .map(|s| s.try_into().unwrap())
            .ok_or_else(|| "invalid".to_string())
    }
    fn u8(&self, at: u64) -> R<u8> {
        Ok(self.bytes::<1>(at)?[0])
    }
    fn u16(&self, at: u64) -> R<u16> {
        Ok(u16::from_be_bytes(self.bytes(at)?))
    }
    fn i16(&self, at: u64) -> R<i16> {
        Ok(i16::from_be_bytes(self.bytes(at)?))
    }
    fn u32(&self, at: u64) -> R<u32> {
        Ok(u32::from_be_bytes(self.bytes(at)?))
    }
    fn i32(&self, at: u64) -> R<i32> {
        Ok(i32::from_be_bytes(self.bytes(at)?))
    }
    fn u64(&self, at: u64) -> R<u64> {
        Ok(u64::from_be_bytes(self.bytes(at)?))
    }
    fn i64(&self, at: u64) -> R<i64> {
        Ok(i64::from_be_bytes(self.bytes(at)?))
    }
    /// A four-character code; bytes past the end read as zero, as they do on the server.
    fn text(&self, at: u64) -> [u8; 4] {
        let mut t = [0u8; 4];
        for (i, b) in t.iter_mut().enumerate() {
            *b = usize::try_from(at + i as u64)
                .ok()
                .and_then(|n| self.0.get(n))
                .copied()
                .unwrap_or(0);
        }
        t
    }
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
}

/// The boxes between `from` and `to`, each inside it, optionally only of the allowed types.
fn parse(h: &H, from: u64, to: u64, allowed: Option<&[&[u8; 4]]>) -> R<Vec<Bx>> {
    let mut out = Vec::new();
    let mut at = from;
    let mut boxes = 0u32;
    while at < to {
        boxes += 1;
        if boxes > 10_000 || to - at < 8 {
            return fail("box_bounds");
        }
        let n = h.u32(at)? as u64;
        let header = 8;
        let ty = h.text(at + 4);
        // Large and to-the-end sizes are allowed only for the top-level mdat.
        if n == 1 || n == 0 {
            return fail("box_size");
        }
        if n < header || at + n > to {
            return fail("box_size");
        }
        if let Some(allowed) = allowed {
            if !allowed.iter().any(|a| **a == ty) {
                return fail("unknown_box");
            }
        }
        out.push(Bx {
            ty,
            payload: at + header,
            end: at + n,
            size: n,
        });
        at += n;
    }
    if at != to {
        return fail("box_bounds");
    }
    Ok(out)
}

fn top_boxes(h: &H, size: u64) -> R<Vec<Bx>> {
    let len = h.len();
    let mut out = Vec::new();
    let mut at = 0u64;
    while at < len {
        if out.len() > 8 || len - at < 8 {
            return fail("box_bounds");
        }
        let mut n = h.u32(at)? as u64;
        let mut header = 8;
        let ty = h.text(at + 4);
        if n == 1 {
            if &ty != b"mdat" || len - at < 16 {
                return fail("box_size");
            }
            let (hi, lo) = (h.u32(at + 8)? as u64, h.u32(at + 12)? as u64);
            if hi > 0x1fffff {
                return fail("box_size");
            }
            n = (hi << 32) | lo;
            header = 16;
        }
        if n == 0 {
            if &ty != b"mdat" {
                return fail("box_size");
            }
            n = size - at;
        }
        if n < header || n > SAFE || at + n > size {
            return fail("box_size");
        }
        if at + n > len {
            if matches!(&ty, b"moov" | b"free" | b"skip") {
                return fail("moov_too_large");
            }
            if &ty != b"mdat" || at + n != size {
                return fail("box_bounds");
            }
            out.push(Bx {
                ty,
                payload: at + header,
                end: size,
                size: n,
            });
            break;
        }
        out.push(Bx {
            ty,
            payload: at + header,
            end: at + n,
            size: n,
        });
        at += n;
        if &ty == b"mdat" {
            break;
        }
    }
    Ok(out)
}

/// A colour description: nclx or nclc of their exact sizes, or an embedded ICC
/// profile of at most 64 KiB that looks like one (`colr_profile` when it doesn't).
fn colour_box(h: &H, b: &Bx) -> R<bool> {
    if b.size < 12 {
        return Ok(false);
    }
    match &h.text(b.payload) {
        b"nclx" => return Ok(b.size == 19),
        b"nclc" => return Ok(b.size == 18),
        b"prof" | b"rICC" => {}
        _ => return Ok(false),
    }
    let at = b.payload + 4;
    let length = b.end - at;
    if b.size > 65_548 || length < 128 || h.u32(at)? as u64 != length || &h.text(at + 36) != b"acsp"
    {
        return fail("colr_profile");
    }
    Ok(true)
}

fn one(a: &[Bx], t: &[u8; 4]) -> R<Bx> {
    let xs: Vec<&Bx> = a.iter().filter(|x| &x.ty == t).collect();
    if xs.len() != 1 {
        return fail("box_count");
    }
    Ok(*xs[0])
}

fn maybe(a: &[Bx], t: &[u8; 4]) -> Vec<Bx> {
    a.iter().filter(|x| &x.ty == t).copied().collect()
}

struct Full {
    version: u8,
    flags: u32,
    p: u64,
}

/// A full box's version, flags and body offset, after checking it is at least
/// as large as its fixed layout needs.
fn full(h: &H, b: &Bx) -> R<Full> {
    let min: Option<(u64, u64)> = match &b.ty {
        b"mvhd" => Some((108, 120)),
        b"tkhd" => Some((92, 104)),
        b"mdhd" => Some((32, 44)),
        b"hdlr" => Some((33, 33)),
        b"dref" | b"stsd" | b"elst" => Some((16, 16)),
        _ => None,
    };
    if let Some((v0, v1)) = min {
        // A version byte past the end reads as 0 on the server, so the size check names it.
        let need = if h.u8(b.payload).unwrap_or(0) != 0 {
            v1
        } else {
            v0
        };
        if b.size < need {
            return fail("box_bounds");
        }
    }
    if b.size < 12 {
        return fail("box_bounds");
    }
    Ok(Full {
        version: h.u8(b.payload)?,
        flags: h.u32(b.payload)? & 0xffffff,
        p: b.payload + 4,
    })
}

fn children(h: &H, b: &Bx, allowed: &[&[u8; 4]]) -> R<Vec<Bx>> {
    parse(h, b.payload, b.end, Some(allowed))
}

/// A version-0 table: its entry count and where the entries start.
fn table(h: &H, b: &Bx, entry: u64) -> R<(u64, u64)> {
    let f = full(h, b)?;
    if f.version != 0 {
        return fail("version");
    }
    let n = h.u32(f.p)? as u64;
    if n > 100_000 || f.p + 4 + n * entry != b.end {
        return fail("table_bounds");
    }
    Ok((f.p + 4, n))
}

/// The SPS's RBSP: emulation-prevention bytes (00 00 03) removed.
fn rbsp(nal: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(nal.len());
    for i in 1..nal.len() {
        if i >= 3 && nal[i] == 3 && nal[i - 1] == 0 && nal[i - 2] == 0 {
            continue;
        }
        out.push(nal[i]);
    }
    out
}

/// The coded picture size an H.264 SPS describes, read with bounded
/// Exp-Golomb steps. Only progressive profiles without custom scaling matrices
/// are accepted: what screen recorders and ffmpeg emit by default.
fn sps_size(nal: &[u8]) -> R<(u8, i64, i64)> {
    let b = rbsp(nal);
    let mut bit = 0usize;
    let mut u = |n: u32| -> R<u64> {
        let mut x = 0u64;
        for _ in 0..n {
            if bit >= b.len() * 8 {
                return fail("sps");
            }
            x = x * 2 + ((b[bit >> 3] >> (7 - (bit & 7))) & 1) as u64;
            bit += 1;
        }
        Ok(x)
    };
    fn ue(u: &mut impl FnMut(u32) -> R<u64>, max: u64) -> R<u64> {
        let mut zeros = 0u32;
        while u(1)? == 0 {
            zeros += 1;
            if zeros > 31 {
                return fail("sps");
            }
        }
        let x = (1u64 << zeros) - 1 + u(zeros)?;
        if x > max {
            return fail("sps");
        }
        Ok(x)
    }
    fn se(u: &mut impl FnMut(u32) -> R<u64>) -> R<i64> {
        let x = ue(u, 1 << 32)? as i64;
        Ok(if x % 2 == 1 { (x + 1) / 2 } else { -x / 2 })
    }
    let profile = u(8)? as u8;
    u(16)?;
    ue(&mut u, 31)?;
    let mut chroma = 1;
    if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile) {
        chroma = ue(&mut u, 3)?;
        if chroma == 3 && u(1)? != 0 {
            return fail("sps");
        }
        ue(&mut u, 6)?;
        ue(&mut u, 6)?;
        u(1)?;
        if u(1)? != 0 {
            return fail("sps_scaling");
        }
    }
    ue(&mut u, 12)?;
    let poc = ue(&mut u, 2)?;
    if poc == 0 {
        ue(&mut u, 12)?;
    } else if poc == 1 {
        u(1)?;
        se(&mut u)?;
        se(&mut u)?;
        let cycle = ue(&mut u, 255)?;
        for _ in 0..cycle {
            se(&mut u)?;
        }
    }
    ue(&mut u, 16)?;
    u(1)?;
    let w_mbs = ue(&mut u, 1000)? as i64 + 1;
    let h_maps = ue(&mut u, 1000)? as i64 + 1;
    if u(1)? == 0 {
        return fail("interlaced");
    }
    u(1)?;
    let mut crop = [0i64; 4];
    if u(1)? != 0 {
        for c in crop.iter_mut() {
            *c = ue(&mut u, 8192)? as i64;
        }
    }
    let cx = if chroma == 0 || chroma == 3 { 1 } else { 2 };
    let cy = if chroma == 1 { 2 } else { 1 };
    let width = w_mbs * 16 - cx * (crop[0] + crop[1]);
    let height = h_maps * 16 - cy * (crop[2] + crop[3]);
    // Cropping only trims the padding up to whole macroblocks: it can never hide a larger coded frame.
    if width < 16 || height < 16 || w_mbs * 16 - width > 15 || h_maps * 16 - height > 15 {
        return fail("sps");
    }
    Ok((profile, width, height))
}

const BRANDS: [&[u8; 4]; 8] = [
    b"isom", b"mp42", b"avc1", b"iso2", b"iso3", b"iso4", b"iso5", b"iso6",
];

/// Admit a film the way the server does, from the whole file's bytes.
pub(crate) fn admit_film(film: &[u8]) -> R<Admitted> {
    admit(&film[..film.len().min(HEADER_BYTES)], film.len() as u64)
}

/// The server's check: `head` is the start of the upload, `size` its full length.
pub(crate) fn admit(head: &[u8], size: u64) -> R<Admitted> {
    let h = H(head);
    if size > SAFE || size < h.len() {
        return fail("size");
    }
    if size > MAX_BYTES {
        return fail("too_large");
    }
    if head.len() > HEADER_BYTES || head.is_empty() {
        return fail("header");
    }
    let top = top_boxes(&h, size)?;
    if top.len() < 3 || &top[0].ty != b"ftyp" {
        return fail("top_order");
    }
    let padding = |b: Option<&Bx>| b.is_some_and(|b| &b.ty == b"free" || &b.ty == b"skip");
    let mut i = 1;
    while padding(top.get(i)) {
        i += 1;
    }
    let moov = match top.get(i) {
        Some(b) if &b.ty == b"moov" => *b,
        _ => return fail("top_order"),
    };
    i += 1;
    while padding(top.get(i)) {
        i += 1;
    }
    let mdat = match top.get(i) {
        Some(b) if &b.ty == b"mdat" && i == top.len() - 1 && b.end == size => *b,
        _ => return fail("mdat_eof"),
    };
    let ftyp = top[0];
    if ftyp.size < 16
        || (ftyp.size - 16) % 4 != 0
        || (ftyp.size - 16) / 4 > 16
        || !BRANDS.contains(&&h.text(ftyp.payload))
    {
        return fail("brand");
    }
    // ffmpeg's ordinary H.264 muxer emits mp41 as a compatible brand.
    let mut p = ftyp.payload + 8;
    while p < ftyp.end {
        let t = h.text(p);
        if !BRANDS.contains(&&t) && &t != b"mp41" {
            return fail("brand");
        }
        p += 4;
    }
    if moov.end > h.len() {
        return fail("moov_too_large");
    }
    // iods, meta, uuid and mvex are refused. The one udta accepted is the small
    // one every muxer writes: an iTunes-style meta with an mdir handler and an
    // ilst holding nothing, or exactly one encoder name (©too).
    let moov_kids = children(&h, &moov, &[b"mvhd", b"trak", b"udta"])?;
    let udta = maybe(&moov_kids, b"udta");
    if udta.len() > 1 || udta.iter().any(|u| u.size > 512) {
        return fail("metadata");
    }
    for u in &udta {
        let meta_box = one(&children(&h, u, &[b"meta"])?, b"meta")?;
        let meta = full(&h, &meta_box)?;
        if meta.version != 0 || meta.flags != 0 {
            return fail("metadata");
        }
        let items = parse(&h, meta.p, meta_box.end, Some(&[b"hdlr", b"ilst"]))?;
        let hd = full(&h, &one(&items, b"hdlr")?)?;
        let ilsts = maybe(&items, b"ilst");
        if hd.version != 0
            || &h.text(hd.p + 4) != b"mdir"
            || ilsts.len() > 1
            || ilsts.iter().any(|x| x.size > 256)
        {
            return fail("metadata");
        }
        for ilst in &ilsts {
            let tags = parse(&h, ilst.payload, ilst.end, Some(&[b"\xa9too"]))?;
            if tags.len() > 1 {
                return fail("metadata");
            }
            for tag in &tags {
                let data = parse(&h, tag.payload, tag.end, Some(&[b"data"]))?;
                if data.len() != 1 || data[0].size < 17 || data[0].size > 80 {
                    return fail("metadata");
                }
                let d = data[0];
                if h.u32(d.payload)? != 1 || h.u32(d.payload + 4)? != 0 {
                    return fail("metadata");
                }
                for at in d.payload + 8..d.end {
                    if !(0x20..=0x7e).contains(&h.u8(at)?) {
                        return fail("metadata");
                    }
                }
            }
        }
    }
    if maybe(&moov_kids, b"trak").len() != 1 {
        return fail("track_count");
    }
    let mv = full(&h, &one(&moov_kids, b"mvhd")?)?;
    if mv.version > 1 {
        return fail("version");
    }
    let mv_scale = h.u32(mv.p + if mv.version != 0 { 16 } else { 8 })? as f64;
    let mv_dur_raw = if mv.version != 0 {
        h.u64(mv.p + 20)?
    } else {
        h.u32(mv.p + 12)? as u64
    };
    if mv_scale == 0.0 || mv_dur_raw > SAFE {
        return fail("duration");
    }
    let mv_dur = mv_dur_raw as f64;
    let trak = one(&moov_kids, b"trak")?;
    let tk = children(&h, &trak, &[b"tkhd", b"edts", b"mdia"])?;
    let tkhd = full(&h, &one(&tk, b"tkhd")?)?;
    if tkhd.version > 1 {
        return fail("version");
    }
    if tkhd.flags & 1 == 0 {
        return fail("track_disabled");
    }
    let tk_w = h.u32(tkhd.p + if tkhd.version != 0 { 80 } else { 72 })? as f64 / 65536.0;
    let tk_h = h.u32(tkhd.p + if tkhd.version != 0 { 84 } else { 76 })? as f64 / 65536.0;
    let mut edit_offset: Option<f64> = None;
    let edts = maybe(&tk, b"edts");
    if edts.len() > 1 {
        return fail("edit");
    }
    if let Some(e) = edts.first() {
        let elst = full(&h, &one(&children(&h, e, &[b"elst"])?, b"elst")?)?;
        if elst.version != 0 && elst.version != 1 {
            return fail("edit");
        }
        let count = h.u32(elst.p)?;
        let step = if elst.version != 0 { 20 } else { 12 };
        if count != 1 || elst.p + 4 + step != e.end {
            return fail("edit");
        }
        let (segment, media) = if elst.version != 0 {
            (h.u64(elst.p + 4)? as f64, h.i64(elst.p + 12)? as f64)
        } else {
            (h.u32(elst.p + 4)? as f64, h.i32(elst.p + 8)? as f64)
        };
        // The edit spans the movie; a nonzero start is at most two frames (checked below).
        let rate_at = elst.p + if elst.version != 0 { 20 } else { 12 };
        if media < 0.0
            || h.i16(rate_at)? != 1
            || h.i16(rate_at + 2)? != 0
            || (segment - mv_dur).abs() > (mv_scale / 10.0).max(2.0)
            || segment * 1000.0 / mv_scale > MAX_DURATION_MS
        {
            return fail("edit");
        }
        edit_offset = Some(media);
    }
    let mdia = children(&h, &one(&tk, b"mdia")?, &[b"mdhd", b"hdlr", b"minf"])?;
    let hd = full(&h, &one(&mdia, b"hdlr")?)?;
    if hd.version != 0 || &h.text(hd.p + 4) != b"vide" {
        return fail("handler");
    }
    let md = full(&h, &one(&mdia, b"mdhd")?)?;
    if md.version > 1 {
        return fail("version");
    }
    let timescale = h.u32(md.p + if md.version != 0 { 16 } else { 8 })? as f64;
    let md_duration_raw = if md.version != 0 {
        h.u64(md.p + 20)?
    } else {
        h.u32(md.p + 12)? as u64
    };
    if timescale == 0.0 || md_duration_raw > SAFE {
        return fail("duration");
    }
    let md_duration = md_duration_raw as f64;
    let duration_ms = md_duration * 1000.0 / timescale;
    if !duration_ms.is_finite() || duration_ms <= 0.0 || duration_ms > MAX_DURATION_MS {
        return fail("duration");
    }
    let minf = children(&h, &one(&mdia, b"minf")?, &[b"vmhd", b"dinf", b"stbl"])?;
    let dinf = children(&h, &one(&minf, b"dinf")?, &[b"dref"])?;
    let dref_box = one(&dinf, b"dref")?;
    let dr = full(&h, &dref_box)?;
    if dr.version != 0 || dr.flags != 0 || h.u32(dr.p)? != 1 {
        return fail("dref");
    }
    let refs = parse(&h, dr.p + 4, dref_box.end, Some(&[b"url "]))?;
    if refs.len() != 1 || refs[0].size != 12 || h.u32(refs[0].payload)? & 1 != 1 {
        return fail("dref");
    }
    let stbl = children(
        &h,
        &one(&minf, b"stbl")?,
        &[
            b"stsd", b"stts", b"stsc", b"stsz", b"stco", b"co64", b"stss", b"ctts", b"sdtp",
        ],
    )?;
    let stsd_box = one(&stbl, b"stsd")?;
    let sd = full(&h, &stsd_box)?;
    if sd.version != 0 || h.u32(sd.p)? != 1 {
        return fail("codec");
    }
    // Any other sample entry (hvc1, hev1, av01, vp09, ...) is a codec the card doesn't take.
    let entries = parse(&h, sd.p + 4, stsd_box.end, None)?;
    if entries.len() != 1 || &entries[0].ty != b"avc1" {
        return fail("codec");
    }
    let avc = entries[0];
    if avc.size < 86 {
        return fail("codec");
    }
    let width = h.u16(avc.payload + 24)? as u32;
    let height = h.u16(avc.payload + 26)? as u32;
    if width < 16
        || height < 16
        || width > MAX_WIDTH
        || height > MAX_HEIGHT
        || tk_w != width as f64
        || tk_h != height as f64
    {
        return fail("dimensions");
    }
    let avc_kids = parse(&h, avc.payload + 78, avc.end, None)?;
    if let Some(odd) = avc_kids
        .iter()
        .find(|k| ![b"avcC", b"btrt", b"pasp", b"colr"].contains(&&k.ty))
    {
        let name: String = odd
            .ty
            .iter()
            .map(|&c| {
                if c.is_ascii_alphanumeric() {
                    c as char
                } else {
                    '_'
                }
            })
            .collect();
        return Err(format!("sample_entry_box:{name}"));
    }
    let avcc = one(&avc_kids, b"avcC")?;
    for t in [b"btrt", b"pasp", b"colr"] {
        if maybe(&avc_kids, t).len() > 1 {
            return fail("sample_entry");
        }
    }
    let ap = avcc.payload;
    if avcc.size < 13
        || h.u8(ap)? != 1
        || h.u8(ap + 4)? & 0xfc != 0xfc
        || h.u8(ap + 5)? & 0xe0 != 0xe0
    {
        return fail("avcc");
    }
    // Exactly one SPS and one PPS, both small; the SPS's coded size must be the container's.
    let mut cp = ap + 6;
    if h.u8(ap + 5)? & 31 != 1 {
        return fail("avcc");
    }
    {
        if cp + 2 > avcc.end {
            return fail("avcc");
        }
        let len = h.u16(cp)? as u64;
        cp += 2;
        if len == 0 || len > 256 || cp + len > avcc.end || h.u8(cp)? & 31 != 7 {
            return fail("avcc");
        }
        let (profile, cw, ch) = sps_size(&head[cp as usize..(cp + len) as usize])?;
        if profile != h.u8(ap + 1)? || cw != width as i64 || ch != height as i64 {
            return fail("coded_dimensions");
        }
        cp += len;
    }
    if cp >= avcc.end || h.u8(cp)? != 1 {
        return fail("avcc");
    }
    cp += 1;
    {
        if cp + 2 > avcc.end {
            return fail("avcc");
        }
        let len = h.u16(cp)? as u64;
        cp += 2;
        if len == 0 || len > 64 || cp + len > avcc.end || h.u8(cp)? & 31 != 8 {
            return fail("avcc");
        }
        cp += len;
    }
    if cp < avcc.end {
        // High-profile configuration may append chroma and bit-depth fields and SPS extensions.
        if ![100u8, 110, 122, 144].contains(&h.u8(ap + 1)?)
            || avcc.end - cp < 4
            || h.u8(cp)? & 0xfc != 0xfc
            || h.u8(cp + 1)? & 0xf8 != 0xf8
            || h.u8(cp + 2)? & 0xf8 != 0xf8
        {
            return fail("avcc");
        }
        let ext = h.u8(cp + 3)?;
        cp += 4;
        for _ in 0..ext {
            if cp + 2 > avcc.end {
                return fail("avcc");
            }
            let len = h.u16(cp)? as u64;
            cp += 2;
            if len == 0 || cp + len > avcc.end {
                return fail("avcc");
            }
            cp += len;
        }
    }
    if cp != avcc.end {
        return fail("avcc");
    }
    if maybe(&avc_kids, b"btrt").iter().any(|x| x.size != 20)
        || maybe(&avc_kids, b"pasp").iter().any(|x| x.size != 16)
    {
        return fail("sample_entry");
    }
    for c in maybe(&avc_kids, b"colr") {
        if !colour_box(&h, &c)? {
            return fail("sample_entry");
        }
    }
    let stsz = one(&stbl, b"stsz")?;
    let sz = full(&h, &stsz)?;
    let fixed = h.u32(sz.p)? as u64;
    let count = h.u32(sz.p + 4)? as u64;
    if sz.version != 0 {
        return fail("version");
    }
    if !(1..=14_400).contains(&count) {
        return fail("samples");
    }
    let mut sample_sizes = Vec::with_capacity(count as usize);
    if fixed != 0 {
        if stsz.end != sz.p + 8 {
            return fail("table_bounds");
        }
        sample_sizes.resize(count as usize, fixed);
    } else {
        if stsz.end != sz.p + 8 + count * 4 {
            return fail("table_bounds");
        }
        for x in 0..count {
            let s = h.u32(sz.p + 8 + x * 4)? as u64;
            if s == 0 {
                return fail("samples");
            }
            sample_sizes.push(s);
        }
    }
    let (tsp, tsn) = table(&h, &one(&stbl, b"stts")?, 8)?;
    let (mut samples, mut ticks, mut max_delta) = (0u64, 0u64, 0u64);
    for x in 0..tsn {
        let n = h.u32(tsp + x * 8)? as u64;
        let delta = h.u32(tsp + x * 8 + 4)? as u64;
        if n == 0 || delta == 0 {
            return fail("sample_timing");
        }
        samples += n;
        ticks += n * delta;
        max_delta = max_delta.max(delta);
        if samples > SAFE || ticks > SAFE {
            return fail("table_overflow");
        }
    }
    // ffmpeg may give the media one frame more than the sample table: a frame's slack, no more.
    if samples != count || (ticks as f64 - md_duration).abs() > max_delta as f64 {
        return fail("sample_timing");
    }
    if edit_offset.is_some_and(|e| e > 2.0 * max_delta as f64) {
        return fail("edit");
    }
    let (scp, scn) = table(&h, &one(&stbl, b"stsc")?, 12)?;
    if scn == 0 || h.u32(scp)? != 1 {
        return fail("chunk_map");
    }
    let mut prev = 0u64;
    let mut map = Vec::new();
    for x in 0..scn {
        let first = h.u32(scp + x * 12)? as u64;
        let per = h.u32(scp + x * 12 + 4)? as u64;
        let desc = h.u32(scp + x * 12 + 8)?;
        if first <= prev || per == 0 || desc != 1 {
            return fail("chunk_map");
        }
        prev = first;
        map.push((first, per));
    }
    let mut offsets = maybe(&stbl, b"stco");
    offsets.extend(maybe(&stbl, b"co64"));
    if offsets.len() != 1 {
        return fail("chunk_map");
    }
    let ob = offsets[0];
    let wide = &ob.ty == b"co64";
    let (ep, en) = table(&h, &ob, if wide { 8 } else { 4 })?;
    if en == 0 || map.iter().any(|m| m.0 > en) || en > count {
        return fail("chunk_map");
    }
    // One pass over the map: each chunk holds exactly its declared samples, and together they are every sample.
    let mut si = 0u64;
    let mut ranges = Vec::with_capacity(en as usize);
    let mut mi = 0usize;
    for c in 0..en {
        let chunk = c + 1;
        while mi + 1 < map.len() && map[mi + 1].0 <= chunk {
            mi += 1;
        }
        let per = map[mi].1;
        let off = if wide {
            h.u64(ep + c * 8)?
        } else {
            h.u32(ep + c * 4)? as u64
        };
        if si + per > count {
            return fail("chunk_map");
        }
        let mut bytes = 0u64;
        for _ in 0..per {
            bytes += sample_sizes[si as usize];
            si += 1;
        }
        if off > SAFE || off < mdat.payload || off + bytes > mdat.end {
            return fail("chunk_bounds");
        }
        ranges.push((off, off + bytes));
    }
    if si != count {
        return fail("chunk_map");
    }
    ranges.sort();
    if ranges.windows(2).any(|w| w[1].0 < w[0].1) {
        return fail("chunk_overlap");
    }
    for t in [b"stss", b"ctts", b"sdtp"] {
        if maybe(&stbl, t).len() > 1 {
            return fail("table_count");
        }
    }
    if let Some(stss) = maybe(&stbl, b"stss").first() {
        let (sp, sn) = table(&h, stss, 4)?;
        let mut prev_sync = 0u64;
        for x in 0..sn {
            let n = h.u32(sp + x * 4)? as u64;
            if n <= prev_sync || n > count {
                return fail("sync");
            }
            prev_sync = n;
        }
    }
    let edit = edit_offset.unwrap_or(0.0);
    if let Some(ctts) = maybe(&stbl, b"ctts").first() {
        // The presentation timeline must sit inside the measured duration, so no
        // frame is shown past the duration cap or the chapters.
        let ct = full(&h, ctts)?;
        if ct.version > 1 {
            return fail("version");
        }
        let n = h.u32(ct.p)? as u64;
        if n > count || ct.p + 4 + n * 8 != ctts.end {
            return fail("table_bounds");
        }
        let (mut sum, mut dts, mut ti) = (0u64, 0f64, 0u64);
        let mut tleft = if tsn > 0 { h.u32(tsp)? as u64 } else { 0 };
        let (mut min_pts, mut max_end) = (f64::INFINITY, 0f64);
        for x in 0..n {
            let runs = h.u32(ct.p + 4 + x * 8)? as u64;
            let offset = if ct.version != 0 {
                h.i32(ct.p + 8 + x * 8)? as f64
            } else {
                h.u32(ct.p + 8 + x * 8)? as f64
            };
            sum += runs;
            if sum > count {
                return fail("composition");
            }
            for _ in 0..runs {
                while tleft == 0 {
                    ti += 1;
                    if ti >= tsn {
                        return fail("composition");
                    }
                    tleft = h.u32(tsp + ti * 8)? as u64;
                }
                let delta = h.u32(tsp + ti * 8 + 4)? as f64;
                tleft -= 1;
                let pts = dts + offset;
                min_pts = min_pts.min(pts);
                max_end = max_end.max(pts + delta);
                dts += delta;
            }
        }
        if sum != count
            || min_pts < 0.0
            || max_end - edit > md_duration + max_delta as f64
            || (max_end - edit) * 1000.0 / timescale > MAX_DURATION_MS
        {
            return fail("composition");
        }
    }
    if let Some(sdtp) = maybe(&stbl, b"sdtp").first() {
        if full(&h, sdtp)?.version != 0 || sdtp.size != 12 + count {
            return fail("table_bounds");
        }
    }
    // The movie header may differ from the media by the edit's B-frame shift and rounding, never past the cap.
    if mv_dur * 1000.0 / mv_scale > MAX_DURATION_MS {
        return fail("movie_duration");
    }
    if (mv_dur * 1000.0 / mv_scale - duration_ms).abs()
        > (2000.0 * max_delta as f64 / timescale).max(1000.0 / mv_scale) + 1.0
    {
        return fail("timeline");
    }
    Ok(Admitted {
        duration_ms: duration_ms.round() as u64,
        width,
        height,
        samples: count as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn ffmpeg() -> Option<PathBuf> {
        ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"]
            .iter()
            .map(|d| Path::new(d).join("ffmpeg"))
            .find(|p| p.is_file())
    }

    /// An H.264 MP4 made straight by ffmpeg with the given extra arguments.
    fn film(name: &str, extra: &[&str]) -> Option<Vec<u8>> {
        let ffmpeg = ffmpeg()?;
        let dir = std::env::temp_dir().join(format!("impeccable-admit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join(format!("{name}.mp4"));
        let ok = Command::new(ffmpeg)
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=2:size=640x360:rate=30",
            ])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .args(extra)
            .arg(&out)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "ffmpeg couldn't make the {name} fixture");
        let bytes = std::fs::read(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        Some(bytes)
    }

    #[test]
    fn the_server_takes_a_plain_faststart_film() {
        let Some(bytes) = film("plain", &["-movflags", "+faststart"]) else {
            eprintln!("skipped: ffmpeg not installed");
            return;
        };
        let a = admit_film(&bytes).unwrap();
        assert_eq!((a.width, a.height, a.samples), (640, 360, 60));
        assert!((1990..=2010).contains(&a.duration_ms), "{a:?}");
    }

    #[test]
    fn container_metadata_is_refused_as_the_server_refuses_it() {
        // Catches: a Remotion-style render (comment and title tags) passing locally and
        // then being refused on upload, which burns the upload.
        let Some(bytes) = film(
            "tagged",
            &[
                "-metadata",
                "comment=Made with Remotion",
                "-metadata",
                "title=Demo",
                "-movflags",
                "+faststart",
            ],
        ) else {
            eprintln!("skipped: ffmpeg not installed");
            return;
        };
        // The server's ilst parse allows only the encoder name, so a comment is an unknown box there.
        assert_eq!(admit_film(&bytes), Err("unknown_box".to_string()));
    }

    #[test]
    fn moov_after_mdat_is_refused() {
        let Some(bytes) = film("slowstart", &[]) else {
            eprintln!("skipped: ffmpeg not installed");
            return;
        };
        assert_eq!(admit_film(&bytes), Err("top_order".to_string()));
    }

    #[test]
    fn a_film_taller_than_the_card_is_refused() {
        let Some(bytes) = film(
            "tall",
            &["-vf", "scale=400:1700", "-movflags", "+faststart"],
        ) else {
            eprintln!("skipped: ffmpeg not installed");
            return;
        };
        assert_eq!(admit_film(&bytes), Err("dimensions".to_string()));
    }

    #[test]
    fn garbage_and_oversize_are_refused_without_reading_past_the_end() {
        assert_eq!(admit(&[], 0), Err("header".to_string()));
        assert_eq!(admit(&[0, 0, 0, 8], 4), Err("box_bounds".to_string()));
        assert_eq!(
            admit(&[0u8; 16], MAX_BYTES + 1),
            Err("too_large".to_string())
        );
        // A box claiming more than the file holds.
        let mut b = vec![0, 0, 0xff, 0xff];
        b.extend_from_slice(b"ftyp");
        b.extend_from_slice(&[0; 8]);
        assert_eq!(admit(&b, b.len() as u64), Err("box_size".to_string()));
    }

    #[test]
    fn an_empty_full_box_at_the_end_of_the_header_is_too_small_not_unreadable() {
        // The server reads the missing version byte as 0 and refuses on size.
        let h = H(&[0, 0, 0, 8, b's', b't', b's', b'z']);
        let b = Bx {
            ty: *b"stsz",
            payload: 8,
            end: 8,
            size: 8,
        };
        assert_eq!(full(&h, &b).err(), Some("box_bounds".to_string()));
    }
}
