//! A minimal device-tree writer, so tests can describe awkward boards exactly.
#[derive(Default)]
pub struct Dtb {
    st: Vec<u8>,
    strs: Vec<u8>,
    rsv: Vec<(u64, u64)>,
}

fn pad(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

impl Dtb {
    pub fn reserve(&mut self, base: u64, size: u64) {
        self.rsv.push((base, size));
    }
    pub fn begin(&mut self, name: &str) {
        self.st.extend(1u32.to_be_bytes());
        self.st.extend(name.bytes().chain([0]));
        pad(&mut self.st);
    }
    pub fn end(&mut self) {
        self.st.extend(2u32.to_be_bytes());
    }
    pub fn prop(&mut self, name: &str, data: &[u8]) {
        let off = self.strs.len() as u32;
        self.strs.extend(name.bytes().chain([0]));
        self.st.extend(3u32.to_be_bytes());
        self.st.extend((data.len() as u32).to_be_bytes());
        self.st.extend(off.to_be_bytes());
        self.st.extend(data);
        pad(&mut self.st);
    }
    pub fn cells(&mut self, name: &str, v: &[u32]) {
        let data: Vec<u8> = v.iter().flat_map(|c| c.to_be_bytes()).collect();
        self.prop(name, &data);
    }
    pub fn text(&mut self, name: &str, v: &str) {
        let data: Vec<u8> = v.bytes().chain([0]).collect();
        self.prop(name, &data);
    }
    pub fn finish(mut self) -> Vec<u8> {
        self.st.extend(9u32.to_be_bytes());
        let rsv: Vec<u8> = self
            .rsv
            .iter()
            .chain([&(0, 0)])
            .flat_map(|(a, s)| [a.to_be_bytes(), s.to_be_bytes()].concat())
            .collect();
        let off_rsv = 40;
        let off_st = off_rsv + rsv.len();
        let off_str = off_st + self.st.len();
        let total = off_str + self.strs.len();
        let header = [
            0xd00d_feed,
            total,
            off_st,
            off_str,
            off_rsv,
            17,
            16,
            0,
            self.strs.len(),
            self.st.len(),
        ];
        let mut out: Vec<u8> = header
            .iter()
            .flat_map(|&w| (w as u32).to_be_bytes())
            .collect();
        out.extend(rsv);
        out.extend(self.st);
        out.extend(self.strs);
        out
    }
}
