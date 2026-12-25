//! Pixel conversions shared by camera capture and file playback.
//! A decoder's allocation, coded surface and visible rectangle can all differ.
use windows::{Win32::Media::MediaFoundation::*, core::Interface};
use yuv::{YuvRange as Range, YuvStandardMatrix as Matrix};

pub const MAX_PIXELS: u64 = 67_108_864;

pub fn pixel_bytes([w, h]: [u32; 2]) -> Result<usize, String> {
    if w == 0 || h == 0 || w > 16384 || h > 16384 || w as u64 * h as u64 > MAX_PIXELS {
        return Err("Invalid video dimensions.".into());
    }
    Ok((w * h * 4) as usize)
}

pub fn i420(data: &[u8], [w, h]: [u32; 2], out: &mut Vec<u8>) -> Result<(), String> {
    out.resize(pixel_bytes([w, h])?, 0);
    planar(data, [w, h], [w, h], Range::Limited, Matrix::Bt601, out)
}

fn planar(
    data: &[u8],
    [stride, rows]: [u32; 2],
    [width, height]: [u32; 2],
    range: Range,
    matrix: Matrix,
    out: &mut [u8],
) -> Result<(), String> {
    let uv_stride = stride.div_ceil(2);
    let (y, uv) = data
        .split_at_checked((stride * rows) as usize)
        .ok_or("Incomplete luma plane.")?;
    let (u, v) = uv
        .split_at_checked((uv_stride * rows.div_ceil(2)) as usize)
        .ok_or("Incomplete chroma plane.")?;
    yuv::yuv420_to_rgba(
        &yuv::YuvPlanarImage {
            y_plane: y,
            y_stride: stride,
            u_plane: u,
            u_stride: uv_stride,
            v_plane: v,
            v_stride: uv_stride,
            width,
            height,
        },
        out,
        width * 4,
        range,
        matrix,
    )
    .map_err(|e| e.to_string())
}

#[derive(Default)]
pub struct Converter {
    packed: Vec<u8>,
    contiguous: bool,
}

impl Converter {
    /// Copy on the callback thread. No COM pointer or borrowed device
    /// memory is sent to the consumer.
    pub fn copy_sample(&mut self, sample: &IMFSample) -> Result<(), String> {
        let bytes = &mut self.packed;
        let error = |e: windows::core::Error| e.to_string();
        // SAFETY: the sample stays alive for the copy. Some VPx decoders
        // report zero current length even with a valid full 2D surface.
        unsafe {
            if sample.GetBufferCount().map_err(error)? == 1
                && let Ok(buf) = sample
                    .GetBufferByIndex(0)
                    .map_err(error)?
                    .cast::<IMF2DBuffer>()
            {
                let n = buf.GetContiguousLength().map_err(error)? as usize;
                if n == 0 || n as u64 > MAX_PIXELS * 4 {
                    return Err("Invalid video surface.".into());
                }
                bytes.resize(n, 0);
                buf.ContiguousCopyTo(bytes).map_err(error)?;
                self.contiguous = true;
            } else {
                if u64::from(sample.GetTotalLength().map_err(error)?) > MAX_PIXELS * 4 {
                    return Err("Oversized camera sample.".into());
                }
                *bytes = super::bytes(sample).map_err(error)?;
                self.contiguous = false;
            }
        }
        Ok(())
    }

    pub fn rgba(
        &mut self,
        format: &IMFMediaType,
        sample: &IMFSample,
        visible: Option<[u32; 2]>,
        out: &mut Vec<u8>,
    ) -> Result<[u32; 2], String> {
        self.copy_sample(sample)?;
        self.render(format, visible, out)
    }

    pub fn render(
        &self,
        format: &IMFMediaType,
        visible: Option<[u32; 2]>,
        out: &mut Vec<u8>,
    ) -> Result<[u32; 2], String> {
        let bytes = &self.packed;
        let error = |e: windows::core::Error| e.to_string();
        // SAFETY: read scalar attributes of the output type for this sample.
        let (size, kind, pitch, range, matrix) = unsafe {
            let size = format.GetUINT64(&MF_MT_FRAME_SIZE).map_err(error)?;
            let coded = [(size >> 32) as u32, size as u32];
            pixel_bytes(coded)?;
            let kind = format.GetGUID(&MF_MT_SUBTYPE).map_err(error)?;
            let mut pitch = format.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(0) as i32;
            if self.contiguous {
                pitch = 0
            }
            let range = if format.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).ok()
                == Some(MFNominalRange_0_255.0 as u32)
            {
                Range::Full
            } else {
                Range::Limited
            };
            let m = format.GetUINT32(&MF_MT_YUV_MATRIX).unwrap_or(0) as i32;
            #[allow(non_upper_case_globals)]
            let matrix = match MFVideoTransferMatrix(m) {
                MFVideoTransferMatrix_BT709 => Matrix::Bt709,
                MFVideoTransferMatrix_BT2020_10 | MFVideoTransferMatrix_BT2020_12 => Matrix::Bt2020,
                MFVideoTransferMatrix_BT601 => Matrix::Bt601,
                _ if coded[1] >= 720 => Matrix::Bt709,
                _ => Matrix::Bt601,
            };
            (coded, kind, pitch, range, matrix)
        };
        let [w, rows] = size;
        // Only trim codec padding. A genuine resolution change is handled by
        // rescaling the new picture, never cropping to a stale track size.
        let [width, height] = visible
            .filter(|[x, y]| *x <= w && *y <= rows && w - *x < 128 && rows - *y < 128)
            .unwrap_or(size);
        out.resize(pixel_bytes([width, height])?, 0);
        let stride = pitch.unsigned_abs();
        if stride > 131072 {
            return Err("Invalid frame stride.".into());
        }
        if kind == MFVideoFormat_NV12 {
            let stride = stride.max(w);
            let (y, uv) = bytes
                .split_at_checked((stride * rows) as usize)
                .ok_or("Incomplete NV12 frame.")?;
            yuv::yuv_nv12_to_rgba(
                &yuv::YuvBiPlanarImage {
                    y_plane: y,
                    y_stride: stride,
                    uv_plane: uv,
                    uv_stride: stride,
                    width,
                    height,
                },
                out,
                width * 4,
                range,
                matrix,
                yuv::YuvConversionMode::Balanced,
            )
            .map_err(|e| e.to_string())?;
        } else if kind == MFVideoFormat_P010 {
            // MF strides are in bytes, yuv uses samples. P010 is little
            // endian with the ten significant bits in the high positions.
            let stride = stride.max(w * 2) / 2;
            let words = bytemuck::try_cast_slice::<u8, u16>(bytes)
                .map_err(|_| "Incomplete P010 surface.")?;
            let (y, uv) = words
                .split_at_checked((stride * rows) as usize)
                .ok_or("Incomplete P010 frame.")?;
            yuv::p010_to_rgba(
                &yuv::YuvBiPlanarImage {
                    y_plane: y,
                    y_stride: stride,
                    uv_plane: uv,
                    uv_stride: stride,
                    width,
                    height,
                },
                out,
                width * 4,
                range,
                matrix,
                yuv::YuvConversionMode::Balanced,
            )
            .map_err(|e| e.to_string())?;
        } else if kind == MFVideoFormat_I420 || kind == MFVideoFormat_IYUV {
            planar(
                bytes,
                [stride.max(w), rows],
                [width, height],
                range,
                matrix,
                out,
            )?;
        } else if kind == MFVideoFormat_YUY2 {
            yuv::yuyv422_to_rgba(
                &yuv::YuvPackedImage {
                    yuy: bytes,
                    yuy_stride: stride.max(w * 2),
                    width,
                    height,
                },
                out,
                width * 4,
                range,
                matrix,
            )
            .map_err(|e| e.to_string())?;
        } else if kind == MFVideoFormat_RGB32 || kind == MFVideoFormat_ARGB32 {
            let stride = stride.max(w * 4) as usize;
            for (row, dst) in out.chunks_exact_mut(width as usize * 4).enumerate() {
                let row = if pitch < 0 {
                    rows as usize - 1 - row
                } else {
                    row
                };
                let src = bytes
                    .get(row * stride..row * stride + dst.len())
                    .ok_or("Incomplete RGB frame.")?;
                for (d, &[b, g, r, a]) in
                    dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks().0)
                {
                    *d = [r, g, b, if kind == MFVideoFormat_ARGB32 { a } else { 255 }];
                }
            }
        } else {
            return Err("Unsupported video surface format.".into());
        }
        Ok([width, height])
    }
}
