use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico_path = manifest_dir.join("..").join("..").join("assets").join("app-icon.ico");
    println!("cargo:rerun-if-changed={}", ico_path.display());

    let ico = fs::read(&ico_path).expect("failed to read assets/app-icon.ico");
    let res = build_icon_res(&ico).expect("invalid ICO file");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let res_path = out_dir.join("app-icon.res");
    fs::write(&res_path, res).expect("failed to write app-icon.res");

    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}

fn read_u16(b: &[u8], off: usize) -> Option<u16> {
    let s: [u8; 2] = b.get(off..off + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(s))
}

fn read_u32(b: &[u8], off: usize) -> Option<u32> {
    let s: [u8; 4] = b.get(off..off + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(s))
}

fn push_res_entry(out: &mut Vec<u8>, res_type: u16, res_name: u16, mem_flags: u16, data: &[u8]) {
    let header_size: u32 = 32;
    let data_size = data.len() as u32;
    out.extend_from_slice(&data_size.to_le_bytes());
    out.extend_from_slice(&header_size.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_type.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_name.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    out.extend_from_slice(&mem_flags.to_le_bytes()); // MemoryFlags
    out.extend_from_slice(&0x0409u16.to_le_bytes()); // LanguageId (en-US)
    out.extend_from_slice(&0u32.to_le_bytes()); // Version
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

fn build_icon_res(ico: &[u8]) -> Result<Vec<u8>, &'static str> {
    if ico.len() < 6 {
        return Err("ico too short");
    }
    let reserved = read_u16(ico, 0).ok_or("bad reserved")?;
    let ico_type = read_u16(ico, 2).ok_or("bad type")?;
    let count = read_u16(ico, 4).ok_or("bad count")? as usize;
    if reserved != 0 || ico_type != 1 || count == 0 {
        return Err("not a valid icon file");
    }
    let table_end = 6 + count * 16;
    if ico.len() < table_end {
        return Err("ico directory truncated");
    }

    let mut out = Vec::with_capacity(ico.len() + 512);
    // 32-byte null resource header required at the start of every Win32 .res file.
    out.extend_from_slice(&[
        0x00, 0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0x00, 0x00, 0xFF, 0xFF, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ]);

    let mut group_dir = Vec::with_capacity(6 + count * 14);
    group_dir.extend_from_slice(&ico[0..6]);

    for i in 0..count {
        let entry_off = 6 + i * 16;
        let bytes_in_res = read_u32(ico, entry_off + 8).ok_or("bad bytes_in_res")? as usize;
        let image_off = read_u32(ico, entry_off + 12).ok_or("bad image_off")? as usize;
        let end = image_off
            .checked_add(bytes_in_res)
            .ok_or("icon offset overflow")?;
        if end > ico.len() {
            return Err("icon image truncated");
        }
        let icon_id = (i + 1) as u16;
        // RT_ICON = 3, memory flags = MOVEABLE | PURE (0x1010)
        push_res_entry(&mut out, 3, icon_id, 0x1010, &ico[image_off..end]);

        // GRPICONDIRENTRY: first 12 bytes of ICONDIRENTRY + u16 resource id
        group_dir.extend_from_slice(&ico[entry_off..entry_off + 12]);
        group_dir.extend_from_slice(&icon_id.to_le_bytes());
    }

    // RT_GROUP_ICON = 14, name = 1, memory flags = MOVEABLE | PURE | DISCARDABLE (0x1030)
    push_res_entry(&mut out, 14, 1, 0x1030, &group_dir);
    Ok(out)
}
