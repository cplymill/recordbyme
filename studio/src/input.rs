//! Convert the software compositor surface to encoder-ready limited-range
//! NV12. Both video paths use the same BT.709 matrix and reusable buffers.
use std::io;
use yuv::{
    BufferStoreMut::Borrowed, YuvBiPlanarImageMut, YuvConversionMode, YuvRange, YuvStandardMatrix,
    bgra_to_yuv_nv12, rgba_to_yuv_nv12,
};

pub const RATE: u32 = 48000;

pub fn convert(w: u32, h: u32, rgba: bool, pixels: &[u8], data: &mut Vec<u8>) -> io::Result<()> {
    if w == 0
        || h == 0
        || w > 16384
        || h > 16384
        || !w.is_multiple_of(2)
        || !h.is_multiple_of(2)
        || pixels.len() != w as usize * h as usize * 4
    {
        return Err(io::Error::other("Invalid frame dimensions"));
    }
    let len = w as usize * h as usize;
    data.resize(len * 3 / 2, 0);
    let (y, uv) = data.split_at_mut(len);
    let mut image = YuvBiPlanarImageMut {
        width: w,
        height: h,
        y_plane: Borrowed(y),
        uv_plane: Borrowed(uv),
        y_stride: w,
        uv_stride: w,
    };
    let convert = if rgba {
        rgba_to_yuv_nv12
    } else {
        bgra_to_yuv_nv12
    };
    convert(
        &mut image,
        pixels,
        w * 4,
        YuvRange::Limited,
        YuvStandardMatrix::Bt709,
        YuvConversionMode::Balanced,
    )
    .map_err(|_| io::Error::other("Could not convert frame"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_and_recording_primaries_match() {
        let mut a = vec![];
        let mut b = vec![];
        convert(4, 4, true, &[231, 85, 42, 255].repeat(16), &mut a).unwrap();
        convert(4, 4, false, &[42, 85, 231, 255].repeat(16), &mut b).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), 24);
        assert!(convert(3, 2, false, &[0; 24], &mut a).is_err());
    }
}
