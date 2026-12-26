//! A folder as one .zip file, because a browser cannot take a folder. Nothing is compressed: most homebrew is already,
//! and it stays in this network.
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// The sizes a plain zip can say end here; from here on they go into an extra field (Zip64).
const BIG: u64 = 0xffff_ffff;

const CRC: [u32; 256] = {
    let mut t = [0; 256];
    let mut i = 0;
    while i < 256 {
        let (mut c, mut bit) = (i as u32, 0);
        while bit < 8 {
            c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            bit += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
};

struct Entry {
    name: String,
    crc: u32,
    size: u64,
    at: u64,
}
/// The fields a file's own header and the list at the end share.
fn fields(e: &Entry) -> Vec<u8> {
    let size = e.size.min(BIG) as u32;
    let mut b = vec![];
    // UTF-8 names, not compressed, 1 January 1980: the console's dates are not those of the files.
    for n in [0x0800u16, 0, 0, 0x21] {
        b.extend(n.to_le_bytes());
    }
    for n in [e.crc, size, size] {
        b.extend(n.to_le_bytes());
    }
    b.extend((e.name.len() as u16).to_le_bytes());
    b
}
fn extra(numbers: &[u64]) -> Vec<u8> {
    let mut b = vec![];
    if !numbers.is_empty() {
        b.extend(1u16.to_le_bytes());
        b.extend((numbers.len() as u16 * 8).to_le_bytes());
        numbers.iter().for_each(|n| b.extend(n.to_le_bytes()));
    }
    b
}
fn header(e: &Entry) -> Vec<u8> {
    let x = extra(&[e.size, e.size][if e.size >= BIG { 0 } else { 2 }..]);
    let mut b = b"PK\x03\x04\x2d\x00".to_vec();
    b.extend(fields(e));
    b.extend((x.len() as u16).to_le_bytes());
    b.extend(e.name.as_bytes());
    b.extend(x);
    b
}
fn listed(e: &Entry) -> Vec<u8> {
    let mut big = vec![];
    if e.size >= BIG {
        big.extend([e.size, e.size]);
    }
    if e.at >= BIG {
        big.push(e.at);
    }
    let x = extra(&big);
    let mut b = b"PK\x01\x02\x2d\x00\x2d\x00".to_vec();
    b.extend(fields(e));
    b.extend((x.len() as u16).to_le_bytes());
    b.extend([0; 6]); // no comment, the first disk, no text
    b.extend(if e.name.ends_with('/') { 0x10u32 } else { 0 }.to_le_bytes());
    b.extend((e.at.min(BIG) as u32).to_le_bytes());
    b.extend(e.name.as_bytes());
    b.extend(x);
    b
}

/// Puts everything in `folder` into `to`, under the folder's name.
pub fn pack(folder: &Path, to: &Path) -> io::Result<()> {
    let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut out = BufWriter::with_capacity(1 << 20, File::create(to)?);
    let mut all = vec![];
    let mut left = vec![(folder.to_path_buf(), format!("{name}/"))];
    while let Some((at, name)) = left.pop() {
        if name.len() > usize::from(u16::MAX) {
            return Err(io::Error::new(io::ErrorKind::InvalidFilename, format!("the path is too long: {name}")));
        }
        let mut e = Entry { name, crc: 0, size: 0, at: out.stream_position()? };
        if e.name.ends_with('/') {
            out.write_all(&header(&e))?;
            for f in std::fs::read_dir(&at)? {
                let f = f?;
                let slash = if f.file_type()?.is_dir() { "/" } else { "" };
                left.push((f.path(), format!("{}{}{slash}", e.name, f.file_name().to_string_lossy())));
            }
        } else {
            let mut f = File::open(&at)?;
            e.size = f.metadata()?.len();
            out.write_all(&header(&e))?;
            let (mut crc, mut size, mut b) = (u32::MAX, 0, vec![0; 256 << 10]);
            loop {
                let n = f.read(&mut b)?;
                if n == 0 {
                    break;
                }
                crc = b[..n].iter().fold(crc, |c, x| CRC[((c ^ u32::from(*x)) & 0xff) as usize] ^ (c >> 8));
                size += n as u64;
                out.write_all(&b[..n])?;
            }
            if size != e.size {
                return Err(io::Error::other(format!("{} changed while it was read", at.display())));
            }
            // Now that the sum is known, the header once more.
            e.crc = !crc;
            let end = out.stream_position()?;
            out.seek(SeekFrom::Start(e.at))?;
            out.write_all(&header(&e))?;
            out.seek(SeekFrom::Start(end))?;
        }
        all.push(e);
    }
    let start = out.stream_position()?;
    for e in &all {
        out.write_all(&listed(e))?;
    }
    let end = out.stream_position()?;
    let (n, size) = (all.len() as u64, end - start);
    if n >= 0xffff || start >= BIG || size >= BIG {
        out.write_all(b"PK\x06\x06")?;
        out.write_all(&44u64.to_le_bytes())?;
        out.write_all(&[0x2d, 0, 0x2d, 0, 0, 0, 0, 0, 0, 0, 0, 0])?;
        for v in [n, n, size, start] {
            out.write_all(&v.to_le_bytes())?;
        }
        out.write_all(b"PK\x06\x07\0\0\0\0")?;
        out.write_all(&end.to_le_bytes())?;
        out.write_all(&1u32.to_le_bytes())?;
    }
    out.write_all(b"PK\x05\x06\0\0\0\0")?;
    for _ in 0..2 {
        out.write_all(&(n.min(0xffff) as u16).to_le_bytes())?;
    }
    out.write_all(&(size.min(BIG) as u32).to_le_bytes())?;
    out.write_all(&(start.min(BIG) as u32).to_le_bytes())?;
    out.write_all(&[0; 2])?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads it back with a program that is not ours, where there is one.
    #[test]
    fn others_can_open_it() {
        let dir = std::env::temp_dir().join(format!("ns2-zip-{}", std::process::id()));
        let app = dir.join("金庸 app");
        std::fs::create_dir_all(app.join("deep/empty")).unwrap();
        std::fs::write(app.join("a.nro"), b"123456789").unwrap();
        std::fs::write(app.join("deep/nothing"), b"").unwrap();
        std::fs::write(app.join("deep/big"), vec![7; 700_000]).unwrap();
        // NS2_ZIP_BIG=1: more than 4 GiB and more than 65535 files, which takes the other format. Slow, so by hand.
        if std::env::var_os("NS2_ZIP_BIG").is_some() {
            File::create(app.join("huge")).unwrap().set_len((4 << 30) + 5).unwrap();
            std::fs::create_dir(app.join("many")).unwrap();
            (0..70_000).for_each(|n| std::fs::write(app.join(format!("many/{n}")), b"x").unwrap());
        }
        let zip = dir.join("app.zip");
        pack(&app, &zip).unwrap();
        assert!(std::fs::read(&zip).unwrap().windows(4).any(|w| w == 0xcbf4_3926u32.to_le_bytes()), "the sum of 123456789");
        let look = "import sys,zipfile as z\nf=z.ZipFile(sys.argv[1])\nassert f.testzip() is None\nn=f.namelist()\nprint(len(n), *sorted(ascii(i) for i in n)[:7])";
        for python in ["python3", "python"] {
            let Ok(r) = std::process::Command::new(python).args(["-c", look]).arg(&zip).output() else { continue };
            if !r.status.success() && r.stderr.windows(9).any(|w| w == b"Microsoft") {
                continue; // Windows has a program of that name that only opens its shop
            }
            let said = String::from_utf8_lossy(&r.stdout).into_owned();
            assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
            assert!(said.contains(r"\u91d1\u5eb8 app/deep/empty/") && said.contains(r"app/deep/nothing"), "{said}");
            break;
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
