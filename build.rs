use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=ui");
    println!("cargo:rerun-if-changed=assets/app.ico");

    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("编译 Slint UI 失败");

    embed_windows_icon();
}

fn embed_windows_icon() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ico_path = manifest_dir.join("assets").join("app.ico");
    let ico_bytes = fs::read(&ico_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", ico_path.display()));

    let res_bytes = build_win32_icon_res(&ico_bytes);
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let res_path = out_dir.join("app_icon.res");
    fs::write(&res_path, res_bytes)
        .unwrap_or_else(|e| panic!("failed to write {}: {e}", res_path.display()));

    let res_arg = res_path.display().to_string();
    println!("cargo:rustc-link-arg-bin=aram-desktop={res_arg}");
    println!("cargo:rustc-link-arg-bin=aram-probe={res_arg}");
}

/// Converts a standard Windows `.ico` binary into a 32-bit `.res` resource file
/// containing `RT_ICON` (type 3) frames and a `RT_GROUP_ICON` (type 14, ID 1) directory.
/// MSVC `link.exe` natively consumes `.res` inputs with zero external tool dependencies.
fn build_win32_icon_res(ico: &[u8]) -> Vec<u8> {
    assert!(ico.len() >= 6, "app.ico too short");
    let reserved = u16::from_le_bytes([ico[0], ico[1]]);
    let ico_type = u16::from_le_bytes([ico[2], ico[3]]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    assert_eq!(reserved, 0, "invalid ICO reserved header");
    assert_eq!(ico_type, 1, "invalid ICO type");
    assert!(count >= 1, "app.ico contains no icon frames");
    assert!(ico.len() >= 6 + count * 16, "app.ico directory truncated");

    let mut out = Vec::with_capacity(ico.len() + 512);

    // 32-byte empty RES32 signature header
    write_res_entry(&mut out, 0, 0, 0, 0, &[]);

    let mut grp_dir = Vec::with_capacity(6 + count * 14);
    grp_dir.extend_from_slice(&0u16.to_le_bytes());
    grp_dir.extend_from_slice(&1u16.to_le_bytes());
    grp_dir.extend_from_slice(&(count as u16).to_le_bytes());

    for i in 0..count {
        let base = 6 + i * 16;
        let width = ico[base];
        let height = ico[base + 1];
        let color_count = ico[base + 2];
        let entry_reserved = ico[base + 3];
        let planes = u16::from_le_bytes([ico[base + 4], ico[base + 5]]).max(1);
        let bit_count = {
            let b = u16::from_le_bytes([ico[base + 6], ico[base + 7]]);
            if b == 0 { 32 } else { b }
        };
        let bytes_in_res =
            u32::from_le_bytes([ico[base + 8], ico[base + 9], ico[base + 10], ico[base + 11]])
                as usize;
        let image_offset = u32::from_le_bytes([
            ico[base + 12],
            ico[base + 13],
            ico[base + 14],
            ico[base + 15],
        ]) as usize;
        assert!(
            image_offset + bytes_in_res <= ico.len(),
            "app.ico frame {i} out of bounds"
        );

        let icon_id = (i + 1) as u16;
        let frame_data = &ico[image_offset..image_offset + bytes_in_res];

        // RT_ICON = 3, MOVEABLE | DISCARDABLE = 0x1010, en-US = 0x0409
        write_res_entry(&mut out, 3, icon_id, 0x1010, 0x0409, frame_data);

        // GRPICONDIRENTRY (14 bytes)
        grp_dir.push(width);
        grp_dir.push(height);
        grp_dir.push(color_count);
        grp_dir.push(entry_reserved);
        grp_dir.extend_from_slice(&planes.to_le_bytes());
        grp_dir.extend_from_slice(&bit_count.to_le_bytes());
        grp_dir.extend_from_slice(&(bytes_in_res as u32).to_le_bytes());
        grp_dir.extend_from_slice(&icon_id.to_le_bytes());
    }

    // RT_GROUP_ICON = 14, ID = 1, MOVEABLE | PURE | DISCARDABLE = 0x1030, en-US = 0x0409
    write_res_entry(&mut out, 14, 1, 0x1030, 0x0409, &grp_dir);
    out
}

fn write_res_entry(
    out: &mut Vec<u8>,
    type_id: u16,
    name_id: u16,
    mem_flags: u16,
    lang_id: u16,
    data: &[u8],
) {
    let data_size = data.len() as u32;
    let header_size: u32 = 32;
    out.extend_from_slice(&data_size.to_le_bytes());
    out.extend_from_slice(&header_size.to_le_bytes());
    // Ordinal TYPE: 0xFFFF, type_id
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&type_id.to_le_bytes());
    // Ordinal NAME: 0xFFFF, name_id
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&name_id.to_le_bytes());
    // DataVersion, MemoryFlags, LanguageId, Version, Characteristics
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&mem_flags.to_le_bytes());
    out.extend_from_slice(&lang_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(data);
    let pad = (4 - (out.len() & 3)) & 3;
    out.resize(out.len() + pad, 0);
}
