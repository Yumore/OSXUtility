use eframe::egui::IconData;

const ICO_BYTES: &[u8] = include_bytes!("../../../../../assets/AntiDefenderIcon.ico");
const ICO_HEADER_LENGTH: usize = 6;
const ICO_ENTRY_LENGTH: usize = 16;
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

pub(crate) fn load() -> Option<IconData> {
    let png = largest_png_frame(ICO_BYTES)?;
    let image = image::load_from_memory(png).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    Some(IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

fn largest_png_frame(icon: &[u8]) -> Option<&[u8]> {
    if icon.len() < ICO_HEADER_LENGTH
        || icon[0] != 0
        || icon[1] != 0
        || icon[2] != 1
        || icon[3] != 0
    {
        return None;
    }

    let entry_count = usize::from(u16::from_le_bytes([icon[4], icon[5]]));
    (0..entry_count)
        .filter_map(|index| {
            let entry_start =
                ICO_HEADER_LENGTH.checked_add(index.checked_mul(ICO_ENTRY_LENGTH)?)?;
            let entry = icon.get(entry_start..entry_start.checked_add(ICO_ENTRY_LENGTH)?)?;
            let width = if entry[0] == 0 {
                256
            } else {
                u32::from(entry[0])
            };
            let height = if entry[1] == 0 {
                256
            } else {
                u32::from(entry[1])
            };
            let byte_length = usize::try_from(u32::from_le_bytes([
                entry[8], entry[9], entry[10], entry[11],
            ]))
            .ok()?;
            let byte_offset = usize::try_from(u32::from_le_bytes([
                entry[12], entry[13], entry[14], entry[15],
            ]))
            .ok()?;
            let end = byte_offset.checked_add(byte_length)?;
            let frame = icon.get(byte_offset..end)?;
            frame
                .starts_with(PNG_SIGNATURE)
                .then_some((width.saturating_mul(height), frame))
        })
        .max_by_key(|(area, _)| *area)
        .map(|(_, frame)| frame)
}
