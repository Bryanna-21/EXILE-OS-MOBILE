//! Bounded flattened-device-tree reader. Produces a self-contained `Platform` description
//! (no borrows of the blob). Every access is range-checked; malformed input is an error,
//! never a panic or an out-of-range read.

pub const MAX_BANKS: usize = 8;
pub const MAX_RESERVED: usize = 64;
pub const MAX_CPU_IDS: usize = 8;
pub const MAX_VIRTIO: usize = 32;
const MAX_DEPTH: usize = 16;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum FdtError {
    TooSmall,
    BadMagic,
    BadHeader,
    Truncated,
    BadToken,
    NoMemory,
    TooDeep,
    TooManyRegions,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum PsciConduit {
    Hvc,
    Smc,
    Absent,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum GicKind {
    None,
    V2 {
        dist: u64,
        cpu: u64,
    },
    V3 {
        dist: u64,
        redist: u64,
        redist_size: u64,
    },
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum UartKind {
    Pl011,
    UartDm,
    Geni,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum PixelFormat {
    Rgb565,
    Rgb888,
    Xrgb8888,
}

impl PixelFormat {
    pub fn bytes(self) -> u32 {
        match self {
            PixelFormat::Rgb565 => 2,
            PixelFormat::Rgb888 => 3,
            PixelFormat::Xrgb8888 => 4,
        }
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Framebuffer {
    pub base: u64,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub format: PixelFormat,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy, Default)]
pub struct Region {
    pub base: u64,
    pub size: u64,
    /// `no-map`: must not be mapped as normal memory at all.
    pub no_map: bool,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Platform {
    banks: [Region; MAX_BANKS],
    nbanks: usize,
    reserved: [Region; MAX_RESERVED],
    nreserved: usize,
    pub cpus: u32,
    pub psci: PsciConduit,
    pub gic: GicKind,
    /// GIC interrupt ID of the non-secure physical timer.
    pub timer_irq: u32,
    /// Counter frequency from the tree, or 0 to use CNTFRQ.
    pub timer_hz: u32,
    pub uart: Option<(UartKind, u64)>,
    pub fb: Option<Framebuffer>,
    pub total_size: u32,
    cpu_ids: [u64; MAX_CPU_IDS],
    ncpu_ids: usize,
    virtio: [u64; MAX_VIRTIO],
    nvirtio: usize,
}

impl Platform {
    pub fn banks(&self) -> &[Region] {
        &self.banks[..self.nbanks]
    }
    pub fn reserved(&self) -> &[Region] {
        &self.reserved[..self.nreserved]
    }
    /// MPIDR affinity values of the cores that PSCI can start (the boot core included).
    pub fn cpu_ids(&self) -> &[u64] {
        &self.cpu_ids[..self.ncpu_ids]
    }
    /// Base addresses of virtio-mmio slots.
    pub fn virtio_mmio(&self) -> &[u64] {
        &self.virtio[..self.nvirtio]
    }
    fn add_bank(&mut self, r: Region) -> Result<(), FdtError> {
        if r.size != 0 {
            *self
                .banks
                .get_mut(self.nbanks)
                .ok_or(FdtError::TooManyRegions)? = r;
            self.nbanks += 1;
        }
        Ok(())
    }
    fn add_reserved(&mut self, r: Region) -> Result<(), FdtError> {
        if r.size != 0 {
            *self
                .reserved
                .get_mut(self.nreserved)
                .ok_or(FdtError::TooManyRegions)? = r;
            self.nreserved += 1;
        }
        Ok(())
    }
}

const MAGIC: u32 = 0xd00d_feed;
const BEGIN_NODE: u32 = 1;
const END_NODE: u32 = 2;
const PROP: u32 = 3;
const NOP: u32 = 4;
const END: u32 = 9;

fn be32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn be64(b: &[u8], off: usize) -> Option<u64> {
    Some((be32(b, off)? as u64) << 32 | be32(b, off.checked_add(4)?)? as u64)
}

/// Read an `n`-cell number (1 or 2 cells) at cell index `at`.
fn cells(b: &[u8], at: usize, n: u32) -> Option<u64> {
    match n {
        1 => be32(b, at * 4).map(u64::from),
        2 => be64(b, at * 4),
        _ => None,
    }
}

fn cstr(b: &[u8], off: usize) -> Option<&[u8]> {
    let tail = b.get(off..)?;
    let n = tail.iter().position(|&c| c == 0)?;
    Some(&tail[..n])
}

fn has_compat(data: &[u8], want: &[u8]) -> bool {
    data.split(|&c| c == 0).any(|s| s == want)
}

#[derive(Clone, Copy)]
struct Node<'a> {
    name: &'a [u8],
    addr_cells: u32,
    size_cells: u32,
    ranges: Option<&'a [u8]>,
    compatible: &'a [u8],
    reg: &'a [u8],
    interrupts: &'a [u8],
    status: &'a [u8],
    device_type: &'a [u8],
    method: &'a [u8],
    enable_method: &'a [u8],
    format: &'a [u8],
    no_map: bool,
    clock: u32,
    width: u32,
    height: u32,
    stride: u32,
    phandle: u32,
    memory_region: u32,
}

impl<'a> Node<'a> {
    const fn new(name: &'a [u8]) -> Self {
        Node {
            name,
            addr_cells: 2,
            size_cells: 1,
            ranges: None,
            compatible: &[],
            reg: &[],
            interrupts: &[],
            status: &[],
            device_type: &[],
            method: &[],
            enable_method: &[],
            format: &[],
            no_map: false,
            clock: 0,
            width: 0,
            height: 0,
            stride: 0,
            phandle: 0,
            memory_region: 0,
        }
    }

    fn set(&mut self, name: &[u8], data: &'a [u8]) {
        let word = be32(data, 0).unwrap_or(0);
        match name {
            b"#address-cells" => self.addr_cells = word,
            b"#size-cells" => self.size_cells = word,
            b"ranges" => self.ranges = Some(data),
            b"compatible" => self.compatible = data,
            b"reg" => self.reg = data,
            b"interrupts" => self.interrupts = data,
            b"status" => self.status = data,
            b"device_type" => self.device_type = data,
            b"method" => self.method = data,
            b"enable-method" => self.enable_method = data,
            b"format" => self.format = data,
            b"no-map" => self.no_map = true,
            b"clock-frequency" => self.clock = word,
            b"width" => self.width = word,
            b"height" => self.height = word,
            b"stride" => self.stride = word,
            b"phandle" => self.phandle = word,
            b"memory-region" => self.memory_region = word,
            _ => {}
        }
    }

    fn enabled(&self) -> bool {
        matches!(cstr(self.status, 0), None | Some(b"okay") | Some(b"ok"))
    }
}

#[derive(Clone, Copy)]
struct Screen {
    width: u32,
    height: u32,
    stride: u32,
    format: PixelFormat,
}

impl Screen {
    /// Only accept a geometry that fits inside its memory.
    fn framebuffer(self, base: u64, size: u64) -> Option<Framebuffer> {
        let Screen {
            width,
            height,
            stride,
            format,
        } = self;
        let row = width.checked_mul(format.bytes())?;
        let need = (stride as u64).checked_mul(height as u64)?;
        (width != 0
            && height != 0
            && row <= stride
            && need <= size
            && base.checked_add(size).is_some())
        .then_some(Framebuffer {
            base,
            size,
            width,
            height,
            stride,
            format,
        })
    }
}

/// A screen node, with its `memory-region` phandle and its own `reg`, if any.
type PendingScreen = (Screen, u32, Option<(u64, u64)>);

struct Blob<'a> {
    st: &'a [u8],
    strs: &'a [u8],
    rsv: &'a [u8],
    total: u32,
}

fn open(blob: &[u8]) -> Result<Blob<'_>, FdtError> {
    if blob.len() < 40 {
        return Err(FdtError::TooSmall);
    }
    if be32(blob, 0) != Some(MAGIC) {
        return Err(FdtError::BadMagic);
    }
    let word = |o| be32(blob, o).map(|v| v as usize).ok_or(FdtError::BadHeader);
    let total = word(4)?;
    if total < 40 || total > blob.len() {
        return Err(FdtError::BadHeader);
    }
    let (off_struct, off_strings, off_rsv) = (word(8)?, word(12)?, word(16)?);
    let (sz_strings, sz_struct) = (word(32)?, word(36)?);
    let st_end = off_struct
        .checked_add(sz_struct)
        .ok_or(FdtError::BadHeader)?;
    let sr_end = off_strings
        .checked_add(sz_strings)
        .ok_or(FdtError::BadHeader)?;
    if st_end > total || sr_end > total || off_rsv > total || !off_struct.is_multiple_of(4) {
        return Err(FdtError::BadHeader);
    }
    Ok(Blob {
        st: &blob[off_struct..st_end],
        strs: &blob[off_strings..sr_end],
        rsv: &blob[off_rsv..total],
        total: total as u32,
    })
}

/// Walk every node. `visit` is called when a node closes, with the node stack from the
/// root (index 0) to the closing node (last). All its properties have been seen by then.
fn walk<'a>(
    b: &Blob<'a>,
    mut visit: impl FnMut(&[Node<'a>]) -> Result<(), FdtError>,
) -> Result<(), FdtError> {
    let mut stack = [Node::new(&[]); MAX_DEPTH];
    let mut depth = 0usize;
    let mut pos = 0usize;
    loop {
        let tok = be32(b.st, pos).ok_or(FdtError::Truncated)?;
        pos += 4;
        match tok {
            BEGIN_NODE => {
                let name = cstr(b.st, pos).ok_or(FdtError::Truncated)?;
                pos = (pos + name.len() + 1 + 3) & !3;
                *stack.get_mut(depth).ok_or(FdtError::TooDeep)? = Node::new(name);
                depth += 1;
            }
            END_NODE => {
                if depth == 0 {
                    return Err(FdtError::BadToken);
                }
                visit(&stack[..depth])?;
                depth -= 1;
            }
            PROP => {
                let len = be32(b.st, pos).ok_or(FdtError::Truncated)? as usize;
                let nameoff = be32(b.st, pos + 4).ok_or(FdtError::Truncated)? as usize;
                pos += 8;
                let end = pos.checked_add(len).ok_or(FdtError::Truncated)?;
                let data = b.st.get(pos..end).ok_or(FdtError::Truncated)?;
                pos = end.checked_add(3).ok_or(FdtError::Truncated)? & !3;
                let name = cstr(b.strs, nameoff).ok_or(FdtError::BadHeader)?;
                if depth == 0 {
                    return Err(FdtError::BadToken);
                }
                stack[depth - 1].set(name, data);
            }
            NOP => {}
            END if depth == 0 => return Ok(()),
            _ => return Err(FdtError::BadToken),
        }
    }
}

fn path_matches(stack: &[Node], path: &[u8]) -> bool {
    let mut names = stack.iter().skip(1).map(|n| n.name);
    let mut parts = path.split(|&c| c == b'/').filter(|p| !p.is_empty());
    loop {
        match (names.next(), parts.next()) {
            (None, None) => return true,
            (Some(a), Some(b)) if a == b => {}
            _ => return false,
        }
    }
}

/// Value of property `prop` on the root's child `node`.
fn child_prop<'a>(b: &Blob<'a>, node: &[u8], prop: &[u8]) -> Option<&'a [u8]> {
    let mut depth = 0usize;
    let mut inside = false;
    let mut pos = 0usize;
    loop {
        let tok = be32(b.st, pos)?;
        pos += 4;
        match tok {
            BEGIN_NODE => {
                let name = cstr(b.st, pos)?;
                pos = (pos + name.len() + 1 + 3) & !3;
                depth += 1;
                if depth == 2 {
                    inside = name == node;
                }
            }
            END_NODE => {
                depth = depth.checked_sub(1)?;
                if depth < 2 {
                    inside = false;
                }
            }
            PROP => {
                let len = be32(b.st, pos)? as usize;
                let nameoff = be32(b.st, pos + 4)? as usize;
                pos += 8;
                let end = pos.checked_add(len)?;
                let data = b.st.get(pos..end)?;
                pos = end.checked_add(3)? & !3;
                if inside && depth == 2 && cstr(b.strs, nameoff)? == prop {
                    return Some(data);
                }
            }
            NOP => {}
            _ => return None,
        }
    }
}

/// Translate an address in the closing node's parent bus to a CPU physical address.
fn translate(stack: &[Node], mut addr: u64) -> Option<u64> {
    // Ancestors from the parent up to, but excluding, the root.
    for i in (1..stack.len().checked_sub(1)?).rev() {
        let bus = &stack[i];
        let ranges = bus.ranges?;
        if ranges.is_empty() {
            continue;
        }
        let (ca, pa, sz) = (bus.addr_cells, stack[i - 1].addr_cells, bus.size_cells);
        let step = (ca as usize)
            .checked_add(pa as usize)?
            .checked_add(sz as usize)?;
        if step == 0 {
            return None;
        }
        let mut at = 0usize;
        addr = loop {
            let child = cells(ranges, at, ca)?;
            let parent = cells(ranges, at + ca as usize, pa)?;
            let size = cells(ranges, at + (ca + pa) as usize, sz)?;
            if addr >= child && addr - child < size {
                break parent.checked_add(addr - child)?;
            }
            at += step;
        };
    }
    Some(addr)
}

/// The `index`th (address, size) pair of the closing node's `reg`, as CPU addresses.
fn reg(stack: &[Node], index: usize) -> Option<(u64, u64)> {
    let (node, parent) = (stack.last()?, stack.get(stack.len().checked_sub(2)?)?);
    let (a, s) = (parent.addr_cells, parent.size_cells);
    if !(1..=2).contains(&a) || s > 2 {
        return None;
    }
    let at = index.checked_mul((a + s) as usize)?;
    let addr = cells(node.reg, at, a)?;
    let size = if s == 0 {
        0
    } else {
        cells(node.reg, at + a as usize, s)?
    };
    Some((translate(stack, addr)?, size))
}

fn timer_irq(interrupts: &[u8]) -> Option<u32> {
    // Entries are (type, number, flags[, affinity]); the second is the non-secure
    // physical timer. With four cells the fourth is 0; with three it is the next type (1).
    let stride = if be32(interrupts, 12)? == 0 { 4 } else { 3 };
    let kind = be32(interrupts, stride * 4)?;
    let num = be32(interrupts, stride * 4 + 4)?;
    (kind == 1 && num < 16).then_some(num + 16)
}

/// Parse `blob` (the bytes at the DTB pointer, at least `totalsize` long).
pub fn parse(blob: &[u8]) -> Result<Platform, FdtError> {
    let b = open(blob)?;
    let mut p = Platform {
        banks: [Region::default(); MAX_BANKS],
        nbanks: 0,
        reserved: [Region::default(); MAX_RESERVED],
        nreserved: 0,
        cpus: 0,
        psci: PsciConduit::Absent,
        gic: GicKind::None,
        timer_irq: 30,
        timer_hz: 0,
        uart: None,
        fb: None,
        total_size: b.total,
        cpu_ids: [0; MAX_CPU_IDS],
        ncpu_ids: 0,
        virtio: [0; MAX_VIRTIO],
        nvirtio: 0,
    };

    // The header's memory reservation block: (address, size) pairs ending in (0, 0).
    let mut at = 0usize;
    loop {
        let base = be64(b.rsv, at).ok_or(FdtError::Truncated)?;
        let size = be64(b.rsv, at + 8).ok_or(FdtError::Truncated)?;
        if base == 0 && size == 0 {
            break;
        }
        p.add_reserved(Region {
            base,
            size,
            no_map: false,
        })?;
        at += 16;
    }

    // Which node is the console? "serial0:115200n8", or a full path.
    let mut stdout: &[u8] = child_prop(&b, b"chosen", b"stdout-path")
        .and_then(|v| cstr(v, 0))
        .and_then(|v| v.split(|&c| c == b':').next())
        .unwrap_or(&[]);
    if !stdout.is_empty() && !stdout.starts_with(b"/") {
        stdout = child_prop(&b, b"aliases", stdout)
            .and_then(|v| cstr(v, 0))
            .unwrap_or(&[]);
    }
    let mut uart_is_stdout = false;
    // A screen may name its memory by `reg` or by pointing at a reserved-memory node,
    // which can come before or after it in the tree.
    let mut named = [(0u32, 0u64, 0u64); MAX_RESERVED];
    let mut nnamed = 0usize;
    let mut screen: Option<PendingScreen> = None;

    walk(&b, |stack| {
        let Some(node) = stack.last() else {
            return Ok(());
        };
        let depth = stack.len();
        let parent_name: &[u8] = if depth >= 2 {
            stack[depth - 2].name
        } else {
            &[]
        };
        let c = node.compatible;

        let is_memory = cstr(node.device_type, 0) == Some(b"memory")
            || node.name == b"memory"
            || node.name.starts_with(b"memory@");
        if depth == 2 && is_memory {
            let mut i = 0;
            while let Some((base, size)) = reg(stack, i) {
                p.add_bank(Region {
                    base,
                    size,
                    no_map: false,
                })?;
                i += 1;
            }
        }
        if depth == 3 && parent_name == b"reserved-memory" && node.enabled() {
            let mut i = 0;
            while let Some((base, size)) = reg(stack, i) {
                p.add_reserved(Region {
                    base,
                    size,
                    no_map: node.no_map,
                })?;
                if i == 0 && node.phandle != 0 && nnamed < named.len() {
                    named[nnamed] = (node.phandle, base, size);
                    nnamed += 1;
                }
                i += 1;
            }
        }
        if depth == 3 && parent_name == b"cpus" && node.name.starts_with(b"cpu@") {
            p.cpus = p.cpus.saturating_add(1);
            let id = cells(node.reg, 0, stack[depth - 2].addr_cells);
            let psci = matches!(cstr(node.enable_method, 0), None | Some(b"psci"));
            if let Some(id) = id
                && psci
                && node.enabled()
                && p.ncpu_ids < MAX_CPU_IDS
            {
                p.cpu_ids[p.ncpu_ids] = id;
                p.ncpu_ids += 1;
            }
        }
        if has_compat(c, b"virtio,mmio")
            && node.enabled()
            && p.nvirtio < MAX_VIRTIO
            && let Some((base, _)) = reg(stack, 0)
        {
            p.virtio[p.nvirtio] = base;
            p.nvirtio += 1;
        }
        if depth == 2 && node.name == b"psci" {
            p.psci = match cstr(node.method, 0) {
                Some(b"hvc") => PsciConduit::Hvc,
                Some(b"smc") => PsciConduit::Smc,
                _ => PsciConduit::Absent,
            };
        }
        let v2 = [
            &b"arm,gic-400"[..],
            b"arm,cortex-a15-gic",
            b"arm,cortex-a7-gic",
            b"qcom,msm-qgic2",
        ];
        if has_compat(c, b"arm,gic-v3") {
            if let (Some((dist, _)), Some((redist, redist_size))) = (reg(stack, 0), reg(stack, 1)) {
                p.gic = GicKind::V3 {
                    dist,
                    redist,
                    redist_size,
                };
            }
        } else if v2.iter().any(|w| has_compat(c, w))
            && let (Some((dist, _)), Some((cpu, _))) = (reg(stack, 0), reg(stack, 1))
        {
            p.gic = GicKind::V2 { dist, cpu };
        }
        if has_compat(c, b"arm,armv8-timer") || has_compat(c, b"arm,armv7-timer") {
            if let Some(irq) = timer_irq(node.interrupts) {
                p.timer_irq = irq;
            }
            p.timer_hz = node.clock;
        }
        let kind = if has_compat(c, b"arm,pl011") {
            Some(UartKind::Pl011)
        } else if has_compat(c, b"qcom,msm-uartdm") {
            Some(UartKind::UartDm)
        } else if has_compat(c, b"qcom,geni-debug-uart") {
            Some(UartKind::Geni)
        } else {
            None
        };
        if let (Some(kind), Some((base, _))) = (kind, reg(stack, 0)) {
            if !stdout.is_empty() && path_matches(stack, stdout) {
                p.uart = Some((kind, base));
                uart_is_stdout = true;
            } else if !uart_is_stdout && p.uart.is_none() && node.enabled() {
                p.uart = Some((kind, base));
            }
        }
        if has_compat(c, b"simple-framebuffer") && node.enabled() {
            let format = match cstr(node.format, 0) {
                Some(b"r5g6b5") => Some(PixelFormat::Rgb565),
                Some(b"r8g8b8") => Some(PixelFormat::Rgb888),
                Some(b"a8r8g8b8" | b"x8r8g8b8") => Some(PixelFormat::Xrgb8888),
                _ => None,
            };
            if let Some(format) = format {
                let s = Screen {
                    width: node.width,
                    height: node.height,
                    stride: node.stride,
                    format,
                };
                screen = Some((s, node.memory_region, reg(stack, 0)));
            }
        }
        Ok(())
    })?;

    if let Some((s, region, direct)) = screen {
        let memory = direct.or_else(|| {
            named[..nnamed]
                .iter()
                .find(|n| region != 0 && n.0 == region)
                .map(|n| (n.1, n.2))
        });
        p.fb = memory.and_then(|(base, size)| s.framebuffer(base, size));
    }
    if p.nbanks == 0 {
        return Err(FdtError::NoMemory);
    }
    Ok(p)
}
