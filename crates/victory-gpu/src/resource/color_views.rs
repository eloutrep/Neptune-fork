//! Preserve the typed interpretation of sampled colour textures. A typed
//! host allocation otherwise makes `descriptor::host::fits` replace an sRGB
//! view with UNORM (or the reverse), changing the values the title samples.
//! `VICTORY_TEXTURE_COLOR_VIEWS=trace` observes that fallback without changing
//! allocations; `=1` makes eligible resources typeless. Off by default until
//! the cloth/metal artifact comparison has been measured.

use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Off,
    Trace,
    Preserve,
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        match std::env::var("VICTORY_TEXTURE_COLOR_VIEWS").ok().as_deref() {
            Some("1") => {
                tracing::info!("sampled colour textures preserve linear/sRGB views (VICTORY_TEXTURE_COLOR_VIEWS=1)");
                Mode::Preserve
            }
            Some("trace") => {
                tracing::info!("sampled colour view coercions traced; allocations unchanged (VICTORY_TEXTURE_COLOR_VIEWS=trace)");
                Mode::Trace
            }
            _ => Mode::Off,
        }
    })
}

pub(crate) fn preserves() -> bool {
    mode() == Mode::Preserve
}

// The typeless, linear and sRGB formats of each colour family. Other
// interpretations (integer, signed, depth, etc.) are deliberately excluded.
const FORMATS: [(u32, u32, u32); 7] = [
    (27, 28, 29), // RGBA8
    (70, 71, 72), // BC1
    (73, 74, 75), // BC2
    (76, 77, 78), // BC3
    (90, 87, 91), // BGRA8
    (92, 88, 93), // BGRX8
    (97, 98, 99), // BC7
];

fn candidate(format: u32, flags: u32, dimension: u32, samples: u32) -> Option<usize> {
    // D3D12_RESOURCE_DIMENSION_TEXTURE2D, no RT/depth/UAV/deny-SRV flags.
    if dimension != 3 || samples != 1 || flags & 0xf != 0 {
        return None;
    }
    FORMATS.iter().position(|&(_, linear, srgb)| format == linear || format == srgb)
}

/// The allocation format, checked against this host's resource support.
pub(super) fn format(device: &ID3D12Device, format: u32, flags: u32, dimension: u32, samples: u32) -> u32 {
    if mode() != Mode::Preserve {
        return format;
    }
    let Some(index) = candidate(format, flags, dimension, samples) else { return format };
    static SUPPORTED: OnceLock<[bool; FORMATS.len()]> = OnceLock::new();
    let supported = SUPPORTED.get_or_init(|| {
        FORMATS.map(|(typeless, _, _)| {
            let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
                Format: DXGI_FORMAT(typeless as i32),
                ..Default::default()
            };
            // SAFETY: the feature query writes a correctly sized structure.
            unsafe {
                device.CheckFeatureSupport(
                    D3D12_FEATURE_FORMAT_SUPPORT,
                    (&raw mut support).cast(),
                    size_of::<D3D12_FEATURE_DATA_FORMAT_SUPPORT>() as u32,
                ).is_ok() && support.Support1.contains(D3D12_FORMAT_SUPPORT1_TEXTURE2D)
            }
        })
    });
    if supported[index] {
        FORMATS[index].0
    } else {
        tracing::warn!(format, "typeless sampled colour format unavailable; keeping typed texture");
        format
    }
}

/// A formerly typed texture's default view must retain the title's format;
/// a null/UNKNOWN descriptor cannot inherit the new typeless allocation.
pub(crate) fn inherited_format(original: Option<u32>, allocation: &D3D12_RESOURCE_DESC) -> Option<DXGI_FORMAT> {
    if mode() != Mode::Preserve {
        return None;
    }
    let original = original?;
    let index = candidate(original, allocation.Flags.0 as u32, allocation.Dimension.0 as u32, allocation.SampleDesc.Count)?;
    (allocation.Format.0 as u32 == FORMATS[index].0).then_some(DXGI_FORMAT(original as i32))
}

/// Observe actual view requests rather than inferring colour-space trouble
/// from a screenshot. Bounded to one line per resource/view format pair.
pub(crate) fn note_view(own: u32, requested: u32, unordered: bool) {
    if unordered || own == requested || mode() == Mode::Off {
        return;
    }
    let Some(&(typeless, _, _)) = FORMATS.iter().find(|&&(family, linear, srgb)| {
        (own == family || own == linear || own == srgb) && (requested == linear || requested == srgb)
    }) else { return };
    static SEEN: Mutex<BTreeSet<(u32, u32)>> = Mutex::new(BTreeSet::new());
    if SEEN.lock().unwrap_or_else(|e| e.into_inner()).insert((own, requested)) {
        tracing::info!(resource_format = own, requested_format = requested, preserved = own == typeless,
            "sampled colour view interpretation (VICTORY_TEXTURE_COLOR_VIEWS)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampled_color_casts_exclude_targets_and_non_color_data() {
        for &(typeless, linear, srgb) in &FORMATS {
            for format in [linear, srgb] {
                let index = candidate(format, 0, 3, 1).unwrap();
                assert_eq!(FORMATS[index].0, typeless);
                for flags in [1, 2, 4, 8, 15] {
                    assert_eq!(candidate(format, flags, 3, 1), None);
                }
                assert_eq!(candidate(format, 0, 4, 1), None);
                assert_eq!(candidate(format, 0, 3, 4), None);
            }
        }
        for format in [0, 10, 26, 27, 30, 31, 32, 40, 67, 80, 95] {
            assert_eq!(candidate(format, 0, 3, 1), None, "format {format}");
        }
    }
}
